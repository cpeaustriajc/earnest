use super::{
    Binding, Environment, EvaluationError, Evaluator, Node, RuntimeState, States, Value, bind,
};
use crate::error::ErrorKind;
use earnest_tla_values::{Deferred, ValueError};

use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Debug)]
enum Captured {
    Value(Value),
    Argument { body: Node, scope: usize },
}

#[derive(Clone, Debug)]
pub(crate) struct DeferredAction {
    body: Node,
    scopes: Vec<Vec<Captured>>,
    transition: bool,
    current: Option<Rc<[Option<Value>]>>,
    next: Option<Rc<[Option<Value>]>>,
}

impl DeferredAction {
    pub(super) fn capture(
        body: &Node,
        environment: &Environment<'_>,
        states: States<'_>,
    ) -> Result<Self, EvaluationError> {
        let mut scopes = Vec::new();
        Self::capture_scope(environment, &mut scopes, &mut HashMap::new(), 0)?;
        Ok(Self {
            body: body.clone(),
            scopes,
            transition: !states.next.is_none(),
            current: None,
            next: None,
        })
    }

    pub(crate) fn bind_current(&mut self, middle: &[Option<Value>]) {
        self.current.get_or_insert_with(|| Rc::from(middle));
    }

    pub(crate) fn bind_next(&mut self, middle: &[Option<Value>]) {
        self.next.get_or_insert_with(|| Rc::from(middle));
    }

    fn capture_scope<'program>(
        environment: &Environment<'program>,
        scopes: &mut Vec<Vec<Captured>>,
        indices: &mut HashMap<Option<*const super::Frame<'program>>, usize>,
        depth: usize,
    ) -> Result<usize, EvaluationError> {
        if environment.substitutions.is_some() || depth >= 64 {
            return Err(EvaluationError::unsupported(
                "Nested or substituted TLCDefer context".to_owned(),
            ));
        }
        let key = environment.locals.as_ref().map(Rc::as_ptr);
        if let Some(index) = indices.get(&key) {
            return Ok(*index);
        }
        let mut locals = Vec::new();
        let mut frame = environment.locals.as_deref();
        while let Some(current) = frame {
            locals.push(match &current.binding {
                Binding::Value(value) => Captured::Value(value.clone()),
                Binding::Lazy(argument) => Captured::Argument {
                    body: argument.node.clone(),
                    scope: Self::capture_scope(&argument.environment, scopes, indices, depth + 1)?,
                },
                _ => {
                    return Err(EvaluationError::unsupported(
                        "TLCDefer with operator bindings".to_owned(),
                    ));
                }
            });
            frame = current.parent.as_deref();
        }
        let index = scopes.len();
        scopes.push(locals);
        indices.insert(key, index);
        Ok(index)
    }

    pub(crate) fn execute<'program>(
        &'program self,
        evaluator: &mut Evaluator<'program, '_>,
        current: &[Value],
        next: &[Value],
    ) -> Result<(), EvaluationError> {
        let mut scopes: Vec<Environment<'_>> = Vec::new();
        for locals in &self.scopes {
            let mut scope = Environment::empty();
            for local in locals.iter().rev() {
                let binding = match local {
                    Captured::Value(value) => Binding::Value(value.clone()),
                    Captured::Argument { body, scope } => Binding::Lazy(Rc::new(super::Lazy {
                        node: body,
                        environment: scopes[*scope].clone(),
                        value: std::cell::OnceCell::new(),
                    })),
                };
                scope = bind(&scope, binding);
            }
            scopes.push(scope);
        }
        let scope = scopes.pop().expect("captured TLCDefer environment");
        let states = if self.transition {
            let mut states = States::full_transition(current, next);
            if let Some(values) = &self.current {
                states.current = super::StateFrame::Partial(values);
            }
            if let Some(values) = &self.next {
                states.next = super::StateFrame::Partial(values);
            }
            states
        } else {
            evaluator.set_level(evaluator.level() + 1);
            self.next
                .as_deref()
                .map_or_else(|| States::full_current(next), States::partial_current)
        };
        evaluator.evaluate(&self.body, &scope, states).map(drop)
    }
}

fn deferred_error(error: &EvaluationError) -> ValueError {
    if error.kind == ErrorKind::Unsupported {
        ValueError::unsupported(error.to_string())
    } else {
        ValueError::evaluation(error.to_string())
    }
}

impl<'program> Evaluator<'program, '_> {
    pub(super) fn defer(
        &self,
        domain: Value,
        bound: &crate::program::BoundNode,
        body: &'program Node,
        environment: &Environment<'program>,
    ) -> Result<Rc<Deferred>, EvaluationError> {
        let unsupported = || {
            EvaluationError::unsupported(
                "A deferred expression needs a closed body with value bindings".to_owned(),
            )
        };
        if environment.substitutions.is_some() || !self.program.is_constant(body) {
            return Err(unsupported());
        }
        let program = self.runtime.program.clone().ok_or_else(unsupported)?;
        let mut locals = Vec::new();
        let mut frame = environment.locals.as_deref();
        while let Some(current) = frame {
            let Binding::Value(value) = &current.binding else {
                return Err(unsupported());
            };
            locals.push(value.clone());
            frame = current.parent.as_deref();
        }
        let parts = bound.tuple.then_some(bound.names.len());
        let binder = if bound.tuple {
            format!("<<{}>>", bound.names.join(", "))
        } else {
            bound.names.join(", ")
        };
        let end = program
            .bound_ends
            .get(&(body.module, body.place))
            .copied()
            .unwrap_or(body.place);
        let location = self.source_span(body, end);
        let body = body.clone();
        let source_table = self.table.clone();
        let timed_out = Rc::clone(&self.runtime.timed_out);
        let deadline = self.runtime.deadline;
        let memory = self.runtime.memory.clone();
        let polynomial = self.runtime.polynomial;
        let depth = Rc::clone(&self.runtime.deferred_depth);
        let deferred = Deferred::new(domain, locals, binder, location, move |argument, locals| {
            let previous = depth.get();
            if previous >= 16 {
                return Err(ValueError::unsupported(
                    "Deferred call nesting exceeds the evaluation limit".to_owned(),
                ));
            }
            let mut table = source_table.clone();
            let mut printed = Vec::new();
            let mut definitions = HashMap::new();
            let mut runtime = Box::new(RuntimeState::new());
            runtime.deferred_depth = Rc::clone(&depth);
            runtime.program = Some(Rc::clone(&program));
            runtime.memory = memory.clone();
            runtime.timed_out = Rc::clone(&timed_out);
            runtime.deadline = deadline;
            runtime.polynomial = polynomial;
            let mut evaluator = Evaluator::new(
                &program,
                &mut table,
                &mut printed,
                &mut definitions,
                &mut runtime,
            );
            let mut scope = Environment::empty();
            for local in locals.iter().rev() {
                scope = bind(&scope, Binding::Value(local.clone()));
            }
            let bound = Evaluator::bind_element(scope, parts, argument)
                .map_err(|error| deferred_error(&error))?;
            depth.set(previous + 1);
            let result = evaluator.evaluate(&body, &bound, States::empty());
            depth.set(previous);
            let value = result.map_err(|error| deferred_error(&error))?;
            if evaluator.observed_runtime
                || !printed.is_empty()
                || table.len() != source_table.len()
            {
                return Err(ValueError::unsupported(
                    "A deferred expression used runtime state or created new interned strings"
                        .to_owned(),
                ));
            }
            Ok(value)
        })?;
        Ok(Rc::new(deferred))
    }
}
