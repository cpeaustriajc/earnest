use super::{
    Binding, Environment, Evaluated, EvaluationError, Evaluator, LazySet, Node, NodeKind,
    OverrideStatus, Rc, States, Value, bind, shown,
};
use crate::program::{BoundNode, ChangeNode, DefinitionBody};

#[derive(Clone)]
enum Snapshot {
    Empty,
    Current(Vec<Value>),
    Partial(Vec<Option<Value>>),
    Successor(Vec<Option<Value>>, Vec<Rc<()>>),
}

impl Snapshot {
    fn capture(frame: super::StateFrame<'_>) -> Self {
        match frame {
            super::StateFrame::None => Self::Empty,
            super::StateFrame::Full(values) => Self::Current(values.to_vec()),
            super::StateFrame::Partial(values) => Self::Partial(values.to_vec()),
            super::StateFrame::Successor(values, scope) => {
                Self::Successor(values.to_vec(), scope.to_vec())
            }
        }
    }

    fn frame(&self) -> super::StateFrame<'_> {
        match self {
            Self::Empty => super::StateFrame::None,
            Self::Current(values) => super::StateFrame::Full(values),
            Self::Partial(values) => super::StateFrame::Partial(values),
            Self::Successor(values, scope) => super::StateFrame::Successor(values, scope),
        }
    }
}

#[derive(Clone)]
pub(crate) struct CapturedFunction<'program> {
    function: Function<'program>,
    current: Snapshot,
    next: Snapshot,
    updates: Vec<(Value, Binding<'program>)>,
}

impl CapturedFunction<'_> {
    fn states(&self) -> States<'_> {
        States {
            current: self.current.frame(),
            next: self.next.frame(),
        }
    }
}

#[derive(Clone)]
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
    pub(super) fn apply_record_function(
        &mut self,
        record: &'program Node,
        field: &super::Text,
        argument: &Value,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Option<Evaluated> {
        let (source, scope) = match record.kind {
            NodeKind::Local(depth) => match &super::frame(environment, depth).ok()?.binding {
                Binding::Operator(closure) => (closure.body, &closure.environment),
                Binding::Lazy(lazy) => (lazy.node, &lazy.environment),
                _ => return None,
            },
            _ => (record, environment),
        };
        let NodeKind::Record(fields) = &source.kind else {
            return None;
        };
        if !fields
            .iter()
            .any(|(name, value)| name == field && matches!(value.kind, NodeKind::Function { .. }))
        {
            return None;
        }
        let mut selected = None;
        for (name, expression) in fields {
            match self.capture_value(expression, scope.clone(), states) {
                Ok(Binding::Projected(function)) if name == field => selected = Some(function),
                Ok(_) => {}
                Err(error) => return Some(Err(error)),
            }
        }
        selected.map(|function| self.apply_projected(&function, argument))
    }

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
                    .all(|change| !change.path.is_empty() && change.path.len() <= 2) =>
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
        if length == 2
            && !matches!(body.kind, NodeKind::Function { .. })
            && !changes
                .iter()
                .any(|change| matches!(change.value.kind, NodeKind::Function { .. }))
        {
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
                let outer = self.evaluate(node, &scope, states)?;
                return Ok(super::select_one(&outer, second)?.map(Binding::Value));
            };
            let inner = self.prepare_function(bounds, body, scope, states)?;
            let Some(bound) = inner.at(second)? else {
                return Ok(None);
            };
            scope = bound;
            node = body;
        }
        self.capture_value(node, scope, states).map(Some)
    }

    fn capture_value(
        &mut self,
        node: &'program Node,
        scope: Environment<'program>,
        states: States<'_>,
    ) -> Result<Binding<'program>, EvaluationError> {
        if let NodeKind::Function { bounds, body } = &node.kind {
            let function = self.prepare_function(bounds, body, scope, states)?;
            return Ok(Binding::Projected(Rc::new(CapturedFunction {
                function,
                current: Snapshot::capture(states.current),
                next: Snapshot::capture(states.next),
                updates: Vec::new(),
            })));
        }
        self.evaluate(node, &scope, states).map(Binding::Value)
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
            let scope = bind(environment, old);
            let replacement = self.capture_value(&change.value, scope, states)?;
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
            Some(Binding::Projected(function)) => self.materialize_projected(&function),
            _ => Err(EvaluationError::evaluation(
                "Function argument is outside its domain.".to_owned(),
            )),
        }
    }

    fn lookup_path(
        &mut self,
        base: &Function<'program>,
        replacements: &[(Vec<Value>, Binding<'program>)],
        path: &[Value],
        states: States<'_>,
    ) -> Result<Option<Binding<'program>>, EvaluationError> {
        let mut descendants = Vec::new();
        for (keys, replacement) in replacements.iter().rev() {
            if !keys[0].equals(&path[0])? {
                continue;
            }
            match (keys.get(1), path.get(1)) {
                (Some(key), Some(selected)) if !key.equals(selected)? => {}
                (Some(key), None) => descendants.push((key, replacement)),
                (None, Some(selected)) => {
                    return self.select_replacement(replacement, selected);
                }
                _ => {
                    return self.rebuild(replacement.clone(), descendants).map(Some);
                }
            }
        }
        let Some(original) = self.original_at(base, path, states)? else {
            return Ok(None);
        };
        self.rebuild(original, descendants).map(Some)
    }

    fn select_replacement(
        &mut self,
        replacement: &Binding<'program>,
        selected: &Value,
    ) -> Result<Option<Binding<'program>>, EvaluationError> {
        match replacement {
            Binding::Value(value) => Ok(super::select_one(value, selected)?.map(Binding::Value)),
            Binding::Projected(captured) => self.select_captured(captured, selected),
            _ => Err(EvaluationError::unsupported(
                "Expected a value in a function update".to_owned(),
            )),
        }
    }

    fn rebuild(
        &mut self,
        original: Binding<'program>,
        descendants: Vec<(&Value, &Binding<'program>)>,
    ) -> Result<Binding<'program>, EvaluationError> {
        if descendants.is_empty() {
            return Ok(original);
        }
        if let Binding::Projected(mut function) = original {
            let updated = Rc::make_mut(&mut function);
            updated.updates.extend(
                descendants
                    .into_iter()
                    .rev()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
            return Ok(Binding::Projected(function));
        }
        let mut result = self.update_value(&original)?;
        for (key, replacement) in descendants.into_iter().rev() {
            result = super::replace_path(
                &result,
                std::slice::from_ref(key),
                self.update_value(replacement)?,
            )?;
        }
        Ok(Binding::Value(result))
    }

    fn update_value(&mut self, binding: &Binding<'program>) -> Evaluated {
        match binding {
            Binding::Value(value) => Ok(value.clone()),
            Binding::Projected(function) => self.materialize_projected(function),
            _ => Err(EvaluationError::unsupported(
                "Expected a value in a function update".to_owned(),
            )),
        }
    }

    fn select_captured(
        &mut self,
        captured: &CapturedFunction<'program>,
        key: &Value,
    ) -> Result<Option<Binding<'program>>, EvaluationError> {
        for (updated, replacement) in captured.updates.iter().rev() {
            if updated.equals(key)? {
                return Ok(Some(replacement.clone()));
            }
        }
        self.original_at(
            &captured.function,
            std::slice::from_ref(key),
            captured.states(),
        )
    }

    pub(super) fn apply_projected(
        &mut self,
        captured: &CapturedFunction<'program>,
        key: &Value,
    ) -> Evaluated {
        let Some(binding) = self.select_captured(captured, key)? else {
            return Err(EvaluationError::evaluation(
                "Function argument is outside its domain.".to_owned(),
            ));
        };
        self.update_value(&binding)
    }

    pub(super) fn materialize_projected(
        &mut self,
        captured: &CapturedFunction<'program>,
    ) -> Evaluated {
        let mut keys = Vec::new();
        let mut values = Vec::new();
        let slots = captured
            .function
            .domains
            .iter()
            .map(|(set, parts)| {
                Ok(super::Slot {
                    elements: crate::sets::Domain::new(set)?,
                    parts: *parts,
                })
            })
            .collect::<Result<Vec<_>, EvaluationError>>()?;
        for choice in Self::choices(&slots) {
            self.check_deadline()?;
            self.runtime.memory.grow(&mut keys)?;
            self.runtime.memory.grow(&mut values)?;
            let key = match choice.as_slice() {
                [single] => single.clone(),
                _ => Value::Tuple(choice.into()),
            };
            values.push(self.apply_projected(captured, &key)?);
            keys.push(key);
        }
        Ok(Value::Function(Rc::new(super::FunctionValue::over_listed(
            keys, values,
        ))))
    }
}
