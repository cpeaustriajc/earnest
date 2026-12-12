use super::{
    Argument, Binding, BoundNode, BuiltIn, Callee, DefinitionBody, Environment, Evaluated,
    EvaluationError, Evaluator, Node, NodeKind, Rc, SetValue, States, Text, Value, built_in, frame,
    sets, shown,
};

enum Membership<'program> {
    Plain(Value),
    Filter {
        domain: Value,
        bound: &'program BoundNode,
        body: &'program Node,
    },
    Sequences(Box<Self>),
    Functions(Value, Box<Self>),
    Records(Vec<(&'program Text, Self)>),
    Product(Vec<Self>),
}

impl<'program> Evaluator<'program, '_> {
    fn sequence_range(&self, node: &'program Node) -> Option<&'program Node> {
        let NodeKind::Call { callee, arguments } = &node.kind else {
            return None;
        };
        let [Argument::Value(range)] = arguments.as_slice() else {
            return None;
        };
        match callee {
            Callee::BuiltIn(BuiltIn::Sequences) => Some(range),
            Callee::Definition(index)
                if matches!(
                    self.program.definitions[self.program.resolve_definition_index(*index).0].body,
                    DefinitionBody::BuiltIn(BuiltIn::Sequences)
                ) =>
            {
                Some(range)
            }
            _ => None,
        }
    }

    fn has_filter(&self, node: &'program Node) -> bool {
        match &node.kind {
            NodeKind::Filter { .. } => true,
            NodeKind::Functions(_, range) => self.has_filter(range),
            NodeKind::Product(items) => items.iter().any(|item| self.has_filter(item)),
            NodeKind::Records(fields) => fields.iter().any(|(_, field)| self.has_filter(field)),
            _ => self
                .sequence_range(node)
                .is_some_and(|range| self.has_filter(range)),
        }
    }

    pub(super) fn filtered_operand(
        &self,
        right: &'program Node,
        environment: &Environment<'program>,
    ) -> Option<(&'program Node, Environment<'program>)> {
        let (body, scope) = match &right.kind {
            NodeKind::Local(depth) => match &frame(environment, *depth).ok()?.binding {
                Binding::Lazy(lazy) => (lazy.node, lazy.environment.clone()),
                Binding::Operator(operator) => (operator.body, operator.environment.clone()),
                _ => return None,
            },
            NodeKind::Call {
                callee: Callee::Definition(index),
                arguments,
            } if arguments.is_empty() => {
                let (target, status) = self.program.resolve_definition_index(*index);
                let DefinitionBody::Expression(body) = &self.program.definitions[target].body
                else {
                    return None;
                };
                let scope = match status {
                    super::OverrideStatus::Original => {
                        Environment::with_substitutions(environment.substitutions.clone())
                    }
                    super::OverrideStatus::Overridden => Environment::empty(),
                };
                (body, scope)
            }
            _ => (right, environment.clone()),
        };
        self.has_filter(body).then_some((body, scope))
    }

    fn membership(
        &mut self,
        node: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Result<Membership<'program>, EvaluationError> {
        if let Some(range) = self.sequence_range(node) {
            return Ok(Membership::Sequences(Box::new(self.membership(
                range,
                environment,
                states,
            )?)));
        }
        Ok(match &node.kind {
            NodeKind::Filter { bound, body } => {
                let domain = self.evaluate(&bound.set, environment, states)?;
                if !domain.is_enumerable()
                    && !matches!(
                        domain,
                        Value::Infinite(_) | Value::Sequences(_) | Value::DeferredFilter(_)
                    )
                {
                    return Err(EvaluationError::evaluation(format!(
                        "The domain of a set filter is not a set: {}",
                        shown(&domain)?
                    )));
                }
                if domain.is_reducible() {
                    Membership::Plain(self.filter_domain(
                        &domain,
                        bound,
                        body,
                        environment,
                        states,
                    )?)
                } else {
                    Membership::Filter {
                        domain,
                        bound,
                        body,
                    }
                }
            }
            NodeKind::Functions(domain, range) => Membership::Functions(
                self.evaluate(domain, environment, states)?,
                Box::new(self.membership(range, environment, states)?),
            ),
            NodeKind::Product(items) => Membership::Product(
                items
                    .iter()
                    .map(|item| self.membership(item, environment, states))
                    .collect::<Result<_, _>>()?,
            ),
            NodeKind::Records(fields) => {
                let mut checks = Vec::with_capacity(fields.len());
                for (name, field) in fields {
                    checks.push((name, self.membership(field, environment, states)?));
                }
                checks.sort_by_key(|(name, _)| name.token());
                Membership::Records(checks)
            }
            _ => Membership::Plain(self.evaluate(node, environment, states)?),
        })
    }

    fn contains_filtered(
        &mut self,
        check: &Membership<'program>,
        element: &Value,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Result<bool, EvaluationError> {
        let invalid = || {
            EvaluationError::unsupported(
                "Incompatible value in a filtered set constructor".to_owned(),
            )
        };
        match check {
            Membership::Plain(set) => return Ok(set.contains(element)?),
            Membership::Filter {
                domain,
                bound,
                body,
            } => {
                return Ok(domain.contains(element)?
                    && self.filter_element(element, bound, body, environment, states)?);
            }
            Membership::Sequences(range) => {
                let items = element.as_tuple().ok_or_else(invalid)?;
                for item in items.iter() {
                    if !self.contains_filtered(range, item, environment, states)? {
                        return Ok(false);
                    }
                }
            }
            Membership::Functions(domain, range) => {
                let function = element.as_function()?.ok_or_else(invalid)?;
                if !sets::domain(element)?.equals(domain)? {
                    return Ok(false);
                }
                for value in function.values() {
                    if !self.contains_filtered(range, value, environment, states)? {
                        return Ok(false);
                    }
                }
            }
            Membership::Records(fields) => {
                let record = element.as_record()?.ok_or_else(invalid)?.normalized()?;
                if record.names().len() != fields.len() {
                    return Ok(false);
                }
                for ((name, field), (key, value)) in fields
                    .iter()
                    .zip(record.names().iter().zip(record.values()))
                {
                    if *name != key || !self.contains_filtered(field, value, environment, states)? {
                        return Ok(false);
                    }
                }
            }
            Membership::Product(components) => {
                let tuple = element.as_tuple().ok_or_else(invalid)?;
                if tuple.len() != components.len() {
                    return Ok(false);
                }
                for (component, value) in components.iter().zip(tuple.iter()) {
                    if !self.contains_filtered(component, value, environment, states)? {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }

    pub(super) fn filtered_operation(
        &mut self,
        operation: BuiltIn,
        operand: Value,
        right: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let check = self.membership(right, environment, states)?;
        if let Membership::Plain(filtered) = check {
            return built_in::apply(operation, &[operand, filtered], self);
        }
        if matches!(operation, BuiltIn::In | BuiltIn::NotIn) {
            return Ok(Value::Boolean(
                self.contains_filtered(&check, &operand, environment, states)?
                    == (operation == BuiltIn::In),
            ));
        }
        let mut kept = Vec::new();
        for element in sets::Domain::new(&operand)?.iter() {
            self.check_deadline()?;
            let member = self.contains_filtered(&check, &element, environment, states)?;
            if operation == BuiltIn::SubsetOf {
                if !member {
                    return Ok(Value::Boolean(false));
                }
            } else if member == (operation == BuiltIn::Intersection) {
                self.runtime.memory.grow(&mut kept)?;
                kept.push(element);
            }
        }
        Ok(if operation == BuiltIn::SubsetOf {
            Value::Boolean(true)
        } else {
            Value::Set(Rc::new(SetValue::new(kept)))
        })
    }
}
