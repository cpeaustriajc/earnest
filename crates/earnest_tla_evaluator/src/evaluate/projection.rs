use super::{
    Binding, Environment, Evaluated, EvaluationError, Evaluator, Lazy, LazySet, Node, NodeKind,
    OnceCell, OverrideStatus, Rc, States, Value, bind, shown,
};
use crate::program::{BoundNode, ChangeNode, DefinitionBody};

struct Function<'program> {
    body: &'program Node,
    scope: Environment<'program>,
    domains: Vec<(Value, Option<usize>)>,
}

impl<'program> Function<'program> {
    fn domain(&self) -> Value {
        match self.domains.as_slice() {
            [(set, _)] => set.clone(),
            domains => Value::Lazy(Rc::new(LazySet::Product(
                domains.iter().map(|(set, _)| set.clone()).collect(),
            ))),
        }
    }

    fn at(&self, key: &Value) -> Result<Option<Environment<'program>>, EvaluationError> {
        let mut scope = self.scope.clone();
        if let [(set, parts)] = self.domains.as_slice() {
            if !set.contains(key)? {
                return Ok(None);
            }
            return Evaluator::bind_element(scope, *parts, key).map(Some);
        }
        let Some(items) = key
            .as_tuple()
            .filter(|items| items.len() == self.domains.len())
        else {
            return Ok(None);
        };
        for ((set, parts), item) in self.domains.iter().zip(items.iter()) {
            if !set.contains(item)? {
                return Ok(None);
            }
            scope = Evaluator::bind_element(scope, *parts, item)?;
        }
        Ok(Some(scope))
    }
}

impl<'program> Evaluator<'program, '_> {
    pub(super) fn apply_nested_function(
        &mut self,
        application: &'program Node,
        argument: &Value,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Option<Evaluated> {
        let NodeKind::Apply {
            function,
            arguments,
        } = &application.kind
        else {
            return None;
        };
        let (bounds, body, scope, changes) = self.projection_source(function, environment, 2)?;
        let values = match self.evaluate_all(arguments, environment, states) {
            Ok(values) => values,
            Err(error) => return Some(Err(error)),
        };
        let first = if let [single] = values.as_slice() {
            single.clone()
        } else {
            Value::Tuple(values.into())
        };
        let path = [first, argument.clone()];
        Some(
            self.prepare_function(bounds, body, scope, states)
                .and_then(|base| self.project_path(&base, changes, &path, environment, states)),
        )
    }

    pub(super) fn project(
        &mut self,
        function: &'program Node,
        path: &[Value],
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Option<Evaluated> {
        let (bounds, body, scope, changes) =
            self.projection_source(function, environment, path.len())?;
        Some(
            self.prepare_function(bounds, body, scope, states)
                .and_then(|base| self.project_path(&base, changes, path, environment, states)),
        )
    }

    fn projection_source(
        &self,
        function: &'program Node,
        environment: &Environment<'program>,
        length: usize,
    ) -> Option<(
        &'program [BoundNode],
        &'program Node,
        Environment<'program>,
        &'program [ChangeNode],
    )> {
        let (base, changes) = match &function.kind {
            NodeKind::Except { function, changes }
                if changes
                    .iter()
                    .all(|change| change.path.len() == length.max(1)) =>
            {
                (function.as_ref(), changes.as_slice())
            }
            _ => (function, &[][..]),
        };
        let (bounds, body, scope) = match &base.kind {
            NodeKind::Function { bounds, body } => {
                (bounds.as_slice(), body.as_ref(), environment.clone())
            }
            NodeKind::DefinedFunction(index) => {
                let (resolved, resolution) = self.program.resolve_definition_index(*index);
                let DefinitionBody::Function { bounds, body, .. } =
                    &self.program.definitions[resolved].body
                else {
                    return None;
                };
                let scope = match resolution {
                    OverrideStatus::Original => {
                        Environment::with_substitutions(environment.substitutions.clone())
                    }
                    OverrideStatus::Overridden => Environment::empty(),
                };
                (bounds.as_slice(), body, scope)
            }
            _ => return None,
        };
        if length == 2 && !matches!(body.kind, NodeKind::Function { .. }) {
            return None;
        }
        Some((bounds, body, scope, changes))
    }

    fn prepare_function(
        &mut self,
        bounds: &'program [BoundNode],
        body: &'program Node,
        scope: Environment<'program>,
        states: States<'_>,
    ) -> Result<Function<'program>, EvaluationError> {
        let mut domains = Vec::new();
        for bound in bounds {
            let set = self.evaluate(&bound.set, &scope, states)?;
            if !set.is_enumerable() && !matches!(set, Value::Infinite(_) | Value::Sequences(_)) {
                return Err(EvaluationError::evaluation(format!(
                    "Function domain is not a set: {}",
                    shown(&set)?
                )));
            }
            let count = if bound.tuple { 1 } else { bound.names.len() };
            domains.extend(std::iter::repeat_n(
                (set, bound.tuple.then_some(bound.names.len())),
                count,
            ));
        }
        Ok(Function {
            body,
            scope,
            domains,
        })
    }

    fn original_at(
        &mut self,
        base: &Function<'program>,
        path: &[Value],
        states: States<'_>,
    ) -> Result<Option<Binding<'program>>, EvaluationError> {
        let Some(mut scope) = base.at(&path[0])? else {
            return Ok(None);
        };
        let mut node = base.body;
        if let [_, second] = path {
            let NodeKind::Function { bounds, body } = &node.kind else {
                return Err(EvaluationError::unsupported(
                    "Expected a nested function".to_owned(),
                ));
            };
            let inner = self.prepare_function(bounds, body, scope, states)?;
            let Some(bound) = inner.at(second)? else {
                return Ok(None);
            };
            scope = bound;
            node = body;
        }
        if matches!(node.kind, NodeKind::Function { .. }) {
            Ok(Some(Binding::Lazy(Rc::new(Lazy {
                node,
                environment: scope,
                value: OnceCell::new(),
            }))))
        } else {
            self.evaluate(node, &scope, states)
                .map(Binding::Value)
                .map(Some)
        }
    }

    fn project_path(
        &mut self,
        base: &Function<'program>,
        changes: &'program [ChangeNode],
        path: &[Value],
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let mut replacements = Vec::new();
        for change in changes {
            let keys = change
                .path
                .iter()
                .map(|selector| self.selector_key(selector, environment, states))
                .collect::<Result<Vec<_>, _>>()?;
            let Some(old) = self.lookup_path(base, &replacements, &keys, states)? else {
                continue;
            };
            let replacement = self.evaluate(&change.value, &bind(environment, old), states)?;
            replacements.push((keys, replacement));
        }
        if path.is_empty() {
            return match base.domain() {
                Value::Set(listed) => Ok(Value::Set(listed.normalized()?)),
                other => Ok(other),
            };
        }
        match self.lookup_path(base, &replacements, path, states)? {
            Some(Binding::Value(value)) => Ok(value),
            Some(Binding::Lazy(lazy)) => self.force(&lazy, states),
            _ => Err(EvaluationError::evaluation(
                "Function argument is outside its domain.".to_owned(),
            )),
        }
    }

    fn lookup_path(
        &mut self,
        base: &Function<'program>,
        replacements: &[(Vec<Value>, Value)],
        path: &[Value],
        states: States<'_>,
    ) -> Result<Option<Binding<'program>>, EvaluationError> {
        'candidate: for (keys, value) in replacements.iter().rev() {
            for (key, selected) in keys.iter().zip(path) {
                if !key.equals(selected)? {
                    continue 'candidate;
                }
            }
            return Ok(Some(Binding::Value(value.clone())));
        }
        self.original_at(base, path, states)
    }
}
