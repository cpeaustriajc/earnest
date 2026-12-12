use std::collections::{HashMap, HashSet};

use earnest_tla_syntax::Place;
use earnest_tla_values::{Interval, Text, Value, ValueError};

use crate::built_in::BuiltIn;
use crate::error::EvaluationError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RootSymbol {
    Definition(usize),
    Function(usize),
    Constant(usize),
    Variable(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OverrideStatus {
    Original,
    Overridden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FairnessKind {
    Weak,
    Strong,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FunctionKind {
    Plain,
    Recursive,
}

#[derive(Clone, Debug)]
pub(crate) struct OperatorTable {
    pub(crate) arity: usize,
    pub(crate) entries: Vec<(Vec<Value>, Value)>,
}

impl OperatorTable {
    pub(crate) fn format(&self) -> Result<String, ValueError> {
        if self.entries.is_empty() {
            return Ok("{}".to_owned());
        }
        let mut raw = String::from("{ ");
        for (i, (arguments, value)) in self.entries.iter().enumerate() {
            if i > 0 {
                raw.push_str(", ");
            }
            raw.push('<');
            for argument in arguments {
                raw.push_str(&argument.describe_plain()?);
                raw.push_str(", ");
            }
            raw.push_str(&value.describe_plain()?);
            raw.push('>');
        }
        raw.push('}');
        Ok(earnest_tla_values::pretty(&raw))
    }

    pub(crate) fn apply(&self, arguments: &[Value]) -> Result<Value, EvaluationError> {
        if arguments.len() != self.arity {
            return Err(EvaluationError::evaluation(format!(
                "Attempted to apply the operator {}\nwith wrong number of arguments.",
                self.format()?
            )));
        }
        for (expected, value) in &self.entries {
            let mut matched = true;
            for (left, right) in expected.iter().zip(arguments) {
                if !left.equals(right)? {
                    matched = false;
                    break;
                }
            }
            if matched {
                return Ok(value.clone());
            }
        }
        let formatted: Vec<String> = arguments
            .iter()
            .map(Value::describe_plain)
            .collect::<Result<Vec<_>, _>>()?;
        Err(EvaluationError::evaluation(format!(
            "Attempted to apply operator:\n{}\nto arguments ({}), which is undefined.",
            self.format()?,
            formatted.join(", ")
        )))
    }
}

#[derive(Clone, Debug)]
pub(crate) enum ConstantAssignment {
    Value(Value),
    OperatorTable(OperatorTable),
}

#[derive(Clone, Debug)]
pub(crate) struct ModuleParameter {
    pub(crate) variable: bool,
    pub(crate) name: String,
    pub(crate) root_fallback: Option<RootFallback>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RootFallback {
    Constant(usize),
    Variable(usize),
}

#[derive(Clone, Debug)]
pub(crate) struct InstanceTemplate {
    pub(crate) substitutions: Vec<(usize, Argument)>,
}

#[derive(Clone, Debug)]
pub(crate) struct InstanceStep {
    pub(crate) source: InstanceSource,
    pub(crate) arguments: Vec<Argument>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InstanceSource {
    Static(usize),
    Local(usize),
}

#[derive(Clone, Debug)]
pub(crate) enum InstanceTarget {
    Call {
        callee: Callee,
        arguments: Vec<Argument>,
    },
    DefinedFunction(usize),
}

#[derive(Clone, Debug)]
pub(crate) struct ActionSource {
    pub(crate) start: Place,
    pub(crate) end: Place,
    pub(crate) parameters: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct Program {
    pub(crate) simulation_actions: SimulationActions,
    pub(crate) reads_specification: bool,
    pub(crate) theorems: HashSet<usize>,
    pub(crate) constant_theorem_aliases: HashSet<usize>,
    pub(crate) theorem_names: HashSet<String>,
    pub(crate) property_bodies: HashMap<usize, Node>,
    pub(crate) action_sources: HashMap<usize, ActionSource>,
    pub(crate) module_names: Vec<String>,
    pub(crate) local_calls: HashMap<(usize, Place), String>,
    pub(crate) action_ends: HashMap<(usize, Place), Place>,
    pub(crate) bound_ends: HashMap<(usize, Place), Place>,
    pub(crate) argument_levels: HashMap<Place, u8>,
    pub(crate) variables: Vec<String>,
    pub(crate) variable_locations: HashMap<usize, (usize, Place)>,
    pub(crate) range_checks: Vec<Option<Box<[RangeCheck]>>>,
    pub(crate) definitions: Vec<DefinitionNode>,
    pub(crate) constants: Vec<ConstantNode>,
    pub(crate) parameters: Vec<ModuleParameter>,
    pub(crate) instance_templates: Vec<InstanceTemplate>,
    pub(crate) assumptions: Vec<AssumptionNode>,
    pub(crate) root_symbols: HashMap<String, RootSymbol>,
    pub(crate) definition_overrides: HashMap<usize, usize>,
}

#[derive(Debug)]
pub(crate) struct RangeCheck {
    variable: usize,
    interval: Interval,
}

impl RangeCheck {
    fn read(program: &Program, node: &Node) -> Option<Self> {
        let NodeKind::Call {
            callee: Callee::BuiltIn(BuiltIn::In),
            arguments,
        } = &node.kind
        else {
            return None;
        };
        let [Argument::Value(element), Argument::Value(set)] = arguments.as_slice() else {
            return None;
        };
        let NodeKind::Variable(variable) = element.kind else {
            return None;
        };
        let NodeKind::Call { callee, arguments } = &set.kind else {
            return None;
        };
        match callee {
            Callee::BuiltIn(BuiltIn::Range) => {}
            Callee::Definition(index) => {
                let (resolved, _) = program.resolve_definition_index(*index);
                if !matches!(
                    program.definitions[resolved].body,
                    DefinitionBody::BuiltIn(BuiltIn::Range)
                ) {
                    return None;
                }
            }
            _ => return None,
        }
        let [Argument::Value(lower), Argument::Value(upper)] = arguments.as_slice() else {
            return None;
        };
        let (NodeKind::Number { value: low, .. }, NodeKind::Number { value: high, .. }) =
            (&lower.kind, &upper.kind)
        else {
            return None;
        };
        Some(Self {
            variable,
            interval: Interval {
                low: *low,
                high: *high,
            },
        })
    }

    pub(crate) fn holds(&self, values: &[Value]) -> Result<bool, EvaluationError> {
        crate::sets::member(&values[self.variable], &Value::Interval(self.interval))
    }
}

impl Program {
    pub(crate) fn property_body(&self, index: usize) -> Option<&Node> {
        self.property_bodies
            .get(&index)
            .or_else(|| match &self.definitions[index].body {
                DefinitionBody::Expression(body) => Some(body),
                _ => None,
            })
    }

    pub(crate) fn prepare_range_checks(&mut self) {
        self.range_checks = self
            .definitions
            .iter()
            .map(|definition| {
                let DefinitionBody::Expression(node) = &definition.body else {
                    return None;
                };
                let NodeKind::ConjunctionList(items) = &node.kind else {
                    return None;
                };
                items
                    .iter()
                    .map(|item| RangeCheck::read(self, item))
                    .collect()
            })
            .collect();
    }

    pub(crate) fn resolve_definition_index(&self, index: usize) -> (usize, OverrideStatus) {
        resolve_override(&self.definition_overrides, self.definitions.len(), index)
    }

    pub(crate) fn is_constant(&self, node: &Node) -> bool {
        node_is_constant(
            node,
            &self.definitions,
            &self.constants,
            &self.instance_templates,
            &self.definition_overrides,
        )
    }

    pub(crate) fn compute_constancy(&mut self) {
        for definition in &mut self.definitions {
            definition.constant = !matches!(definition.body, DefinitionBody::Unsupported(_));
        }
        loop {
            let mut changed = false;
            for i in 0..self.definitions.len() {
                if !self.definitions[i].constant {
                    continue;
                }
                let stays_constant = match &self.definitions[i].body {
                    DefinitionBody::BuiltIn(built_in) => !is_side_effect(*built_in),
                    DefinitionBody::ConstantValue(_) | DefinitionBody::OperatorTable(_) => true,
                    DefinitionBody::Expression(node) => node_is_constant(
                        node,
                        &self.definitions,
                        &self.constants,
                        &self.instance_templates,
                        &self.definition_overrides,
                    ),
                    DefinitionBody::Function { bounds, body, .. } => {
                        bounds_are_constant(
                            bounds,
                            &self.definitions,
                            &self.constants,
                            &self.instance_templates,
                            &self.definition_overrides,
                        ) && node_is_constant(
                            body,
                            &self.definitions,
                            &self.constants,
                            &self.instance_templates,
                            &self.definition_overrides,
                        )
                    }
                    DefinitionBody::Unsupported(_) => false,
                };
                if !stays_constant {
                    self.definitions[i].constant = false;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
}

pub(crate) fn is_side_effect(built_in: BuiltIn) -> bool {
    matches!(
        built_in,
        BuiltIn::Print
            | BuiltIn::PrintT
            | BuiltIn::Assert
            | BuiltIn::TlcGet
            | BuiltIn::TlcDefer
            | BuiltIn::Trace
            | BuiltIn::TlcSet
            | BuiltIn::TlcGetOrDefault
            | BuiltIn::RandomElement
            | BuiltIn::JavaTime
            | BuiltIn::AssertError
            | BuiltIn::TlcEvalDefinition
            | BuiltIn::RandomSubset
            | BuiltIn::RandomSetOfSubsets
    )
}

fn resolve_override(
    definition_overrides: &HashMap<usize, usize>,
    limit: usize,
    mut index: usize,
) -> (usize, OverrideStatus) {
    let mut status = OverrideStatus::Original;
    for _ in 0..limit {
        let Some(target) = definition_overrides.get(&index) else {
            break;
        };
        index = *target;
        status = OverrideStatus::Overridden;
    }
    (index, status)
}

fn bounds_are_constant(
    bounds: &[BoundNode],
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    instance_templates: &[InstanceTemplate],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    bounds.iter().all(|bound| {
        node_is_constant(
            &bound.set,
            definitions,
            constants,
            instance_templates,
            definition_overrides,
        )
    })
}

fn callee_is_constant(
    callee: &Callee,
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    match callee {
        Callee::Definition(index) => {
            let (resolved, _) = resolve_override(definition_overrides, definitions.len(), *index);
            definitions[resolved].constant
        }
        Callee::Constant(index) => match constants[*index].override_definition {
            Some(target) => {
                let (resolved, _) =
                    resolve_override(definition_overrides, definitions.len(), target);
                definitions[resolved].constant
            }
            None => true,
        },
        Callee::Local(_) => true,
        Callee::Parameter(_) => false,
        Callee::BuiltIn(built_in) => !is_side_effect(*built_in),
    }
}

fn operator_reference_is_constant(
    reference: &OperatorReference,
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    instance_templates: &[InstanceTemplate],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    match reference {
        OperatorReference::Callee(callee) => {
            callee_is_constant(callee, definitions, constants, definition_overrides)
        }
        OperatorReference::Lambda(body) => node_is_constant(
            body,
            definitions,
            constants,
            instance_templates,
            definition_overrides,
        ),
        OperatorReference::Substituted { steps, inner, .. } => {
            steps.iter().all(|step| {
                step_is_constant(
                    step,
                    definitions,
                    constants,
                    instance_templates,
                    definition_overrides,
                )
            }) && operator_reference_is_constant(
                inner,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            )
        }
    }
}

fn step_is_constant(
    step: &InstanceStep,
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    instance_templates: &[InstanceTemplate],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    let source_constant = match step.source {
        InstanceSource::Static(template_index) => instance_templates[template_index]
            .substitutions
            .iter()
            .all(|(_, argument)| {
                argument_is_constant(
                    argument,
                    definitions,
                    constants,
                    instance_templates,
                    definition_overrides,
                )
            }),
        InstanceSource::Local(_) => false,
    };
    source_constant
        && step.arguments.iter().all(|argument| {
            argument_is_constant(
                argument,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            )
        })
}

fn instance_target_is_constant(
    target: &InstanceTarget,
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    instance_templates: &[InstanceTemplate],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    match target {
        InstanceTarget::Call { callee, arguments } => {
            callee_is_constant(callee, definitions, constants, definition_overrides)
                && arguments.iter().all(|argument| {
                    argument_is_constant(
                        argument,
                        definitions,
                        constants,
                        instance_templates,
                        definition_overrides,
                    )
                })
        }
        InstanceTarget::DefinedFunction(index) => {
            let (resolved, _) = resolve_override(definition_overrides, definitions.len(), *index);
            definitions[resolved].constant
        }
    }
}

fn argument_is_constant(
    argument: &Argument,
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    instance_templates: &[InstanceTemplate],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    match argument {
        Argument::Value(node) => node_is_constant(
            node,
            definitions,
            constants,
            instance_templates,
            definition_overrides,
        ),
        Argument::Operator(reference) => operator_reference_is_constant(
            reference,
            definitions,
            constants,
            instance_templates,
            definition_overrides,
        ),
    }
}

fn node_is_constant(
    node: &Node,
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    instance_templates: &[InstanceTemplate],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    match &node.kind {
        NodeKind::Literal(_) | NodeKind::Number { .. } | NodeKind::Local(_) => true,
        NodeKind::Constant(index) => match constants[*index].override_definition {
            Some(target) => {
                let (resolved, _) =
                    resolve_override(definition_overrides, definitions.len(), target);
                definitions[resolved].constant
            }
            None => true,
        },
        NodeKind::DefinedFunction(index) => {
            let (resolved, _) = resolve_override(definition_overrides, definitions.len(), *index);
            definitions[resolved].constant
        }
        NodeKind::Call { callee, arguments } => {
            callee_is_constant(callee, definitions, constants, definition_overrides)
                && arguments.iter().all(|argument| {
                    argument_is_constant(
                        argument,
                        definitions,
                        constants,
                        instance_templates,
                        definition_overrides,
                    )
                })
        }
        NodeKind::Instance { steps, target } => {
            steps.iter().all(|step| {
                step_is_constant(
                    step,
                    definitions,
                    constants,
                    instance_templates,
                    definition_overrides,
                )
            }) && instance_target_is_constant(
                target,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            )
        }
        NodeKind::Parameter(_)
        | NodeKind::Variable(_)
        | NodeKind::Prime(_)
        | NodeKind::Unchanged(_)
        | NodeKind::Enabled(_)
        | NodeKind::Square { .. }
        | NodeKind::Angle { .. }
        | NodeKind::Always(_)
        | NodeKind::Eventually(_)
        | NodeKind::LeadsTo(..)
        | NodeKind::Fairness { .. }
        | NodeKind::ActionComposition(..)
        | NodeKind::UnboundedQuantified { .. }
        | NodeKind::UnboundedChoose
        | NodeKind::Unsupported(_) => false,
        NodeKind::And(left, right)
        | NodeKind::Or(left, right)
        | NodeKind::Implies(left, right)
        | NodeKind::Functions(left, right) => {
            node_is_constant(
                left,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            ) && node_is_constant(
                right,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            )
        }
        NodeKind::ConjunctionList(items)
        | NodeKind::DisjunctionList(items)
        | NodeKind::SetOf(items)
        | NodeKind::Tuple(items)
        | NodeKind::Product(items) => items.iter().all(|item| {
            node_is_constant(
                item,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            )
        }),
        _ => compound_node_is_constant(
            node,
            definitions,
            constants,
            instance_templates,
            definition_overrides,
        ),
    }
}

fn compound_node_is_constant(
    node: &Node,
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    instance_templates: &[InstanceTemplate],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    match &node.kind {
        NodeKind::If {
            condition,
            then,
            otherwise,
        } => {
            node_is_constant(
                condition,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            ) && node_is_constant(
                then,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            ) && node_is_constant(
                otherwise,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            )
        }
        NodeKind::Case { arms, other } => {
            arms.iter().all(|(condition, value)| {
                node_is_constant(
                    condition,
                    definitions,
                    constants,
                    instance_templates,
                    definition_overrides,
                ) && node_is_constant(
                    value,
                    definitions,
                    constants,
                    instance_templates,
                    definition_overrides,
                )
            }) && other.as_deref().is_none_or(|fallback| {
                node_is_constant(
                    fallback,
                    definitions,
                    constants,
                    instance_templates,
                    definition_overrides,
                )
            })
        }
        NodeKind::Let {
            definitions: local_definitions,
            body,
        } => let_is_constant(
            local_definitions,
            body,
            definitions,
            constants,
            instance_templates,
            definition_overrides,
        ),
        _ => structure_is_constant(
            node,
            definitions,
            constants,
            instance_templates,
            definition_overrides,
        ),
    }
}

fn let_is_constant(
    local_definitions: &[LetDefinition],
    body: &Node,
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    instance_templates: &[InstanceTemplate],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    local_definitions
        .iter()
        .all(|definition| match &definition.body {
            LetBody::Recursive(_) => false,
            LetBody::Expression(expression) => node_is_constant(
                expression,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            ),
            LetBody::Function { bounds, body } => {
                bounds_are_constant(
                    bounds,
                    definitions,
                    constants,
                    instance_templates,
                    definition_overrides,
                ) && node_is_constant(
                    body,
                    definitions,
                    constants,
                    instance_templates,
                    definition_overrides,
                )
            }
            LetBody::Instance { substitutions } => substitutions.iter().all(|(_, argument)| {
                argument_is_constant(
                    argument,
                    definitions,
                    constants,
                    instance_templates,
                    definition_overrides,
                )
            }),
        })
        && node_is_constant(
            body,
            definitions,
            constants,
            instance_templates,
            definition_overrides,
        )
}

fn structure_is_constant(
    node: &Node,
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    instance_templates: &[InstanceTemplate],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    match &node.kind {
        NodeKind::Quantified { bounds, body, .. }
        | NodeKind::Image { bounds, body }
        | NodeKind::Function { bounds, body } => {
            bounds_are_constant(
                bounds,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            ) && node_is_constant(
                body,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            )
        }
        NodeKind::Choose { bound, body } | NodeKind::Filter { bound, body } => {
            node_is_constant(
                &bound.set,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            ) && node_is_constant(
                body,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            )
        }
        NodeKind::Record(fields) | NodeKind::Records(fields) => fields.iter().all(|(_, value)| {
            node_is_constant(
                value,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            )
        }),
        NodeKind::Except { function, changes } => {
            node_is_constant(
                function,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            ) && changes.iter().all(|change| {
                node_is_constant(
                    &change.value,
                    definitions,
                    constants,
                    instance_templates,
                    definition_overrides,
                ) && change.path.iter().all(|selector| match selector {
                    SelectorNode::Field(_) => true,
                    SelectorNode::Index(indices) => indices.iter().all(|index| {
                        node_is_constant(
                            index,
                            definitions,
                            constants,
                            instance_templates,
                            definition_overrides,
                        )
                    }),
                })
            })
        }
        NodeKind::Apply {
            function,
            arguments,
        } => {
            node_is_constant(
                function,
                definitions,
                constants,
                instance_templates,
                definition_overrides,
            ) && arguments.iter().all(|argument| {
                node_is_constant(
                    argument,
                    definitions,
                    constants,
                    instance_templates,
                    definition_overrides,
                )
            })
        }
        NodeKind::Field(record, _) => node_is_constant(
            record,
            definitions,
            constants,
            instance_templates,
            definition_overrides,
        ),
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SimulationActions {
    None,
    Names,
    Records,
}

pub(crate) fn uses_history(program: &Program, alias: Option<&str>) -> bool {
    let display = alias.and_then(|name| program.root_symbols.get(name));
    program
        .definitions
        .iter()
        .enumerate()
        .any(|(target, definition)| {
            if !matches!(definition.body, DefinitionBody::BuiltIn(BuiltIn::Trace)) {
                return false;
            }
            program.instance_templates.iter().any(|template| {
                template
                    .substitutions
                    .iter()
                    .any(|(_, argument)| argument_references_definition(argument, target))
            }) || program
                .definitions
                .iter()
                .enumerate()
                .any(|(index, caller)| {
                    if matches!(display,Some(RootSymbol::Definition(id)) if *id==index) {
                        return false;
                    }
                    match &caller.body {
                        DefinitionBody::Expression(body) => references_definition(body, target),
                        DefinitionBody::Function { body, bounds, .. } => {
                            references_definition(body, target)
                                || bounds
                                    .iter()
                                    .any(|bound| references_definition(&bound.set, target))
                        }
                        _ => false,
                    }
                })
        })
}

pub(crate) fn references_definition(node: &Node, target: usize) -> bool {
    match &node.kind {
        NodeKind::DefinedFunction(index) => *index == target,
        NodeKind::Call { callee, arguments } => {
            callee_references_definition(callee, target)
                || arguments
                    .iter()
                    .any(|argument| argument_references_definition(argument, target))
        }
        NodeKind::Instance {
            steps,
            target: instance_target,
        } => {
            steps
                .iter()
                .any(|step| step_references_definition(step, target))
                || match instance_target {
                    InstanceTarget::Call { callee, arguments } => {
                        callee_references_definition(callee, target)
                            || arguments
                                .iter()
                                .any(|argument| argument_references_definition(argument, target))
                    }
                    InstanceTarget::DefinedFunction(index) => *index == target,
                }
        }
        NodeKind::Prime(inner)
        | NodeKind::Unchanged(inner)
        | NodeKind::Enabled(inner)
        | NodeKind::Always(inner)
        | NodeKind::Eventually(inner)
        | NodeKind::Field(inner, _) => references_definition(inner, target),
        NodeKind::Square {
            action: left,
            subscript: right,
        }
        | NodeKind::Angle {
            action: left,
            subscript: right,
        }
        | NodeKind::Fairness {
            subscript: left,
            action: right,
            ..
        }
        | NodeKind::ActionComposition(left, right)
        | NodeKind::LeadsTo(left, right)
        | NodeKind::And(left, right)
        | NodeKind::Or(left, right)
        | NodeKind::Implies(left, right)
        | NodeKind::Functions(left, right) => {
            references_definition(left, target) || references_definition(right, target)
        }
        NodeKind::ConjunctionList(items)
        | NodeKind::DisjunctionList(items)
        | NodeKind::SetOf(items)
        | NodeKind::Tuple(items)
        | NodeKind::Product(items) => items.iter().any(|item| references_definition(item, target)),
        NodeKind::Literal(_)
        | NodeKind::Number { .. }
        | NodeKind::Local(_)
        | NodeKind::Constant(_)
        | NodeKind::Parameter(_)
        | NodeKind::Variable(_)
        | NodeKind::UnboundedQuantified { .. }
        | NodeKind::UnboundedChoose
        | NodeKind::Unsupported(_) => false,
        _ => compound_references_definition(node, target),
    }
}

fn compound_references_definition(node: &Node, target: usize) -> bool {
    match &node.kind {
        NodeKind::If {
            condition,
            then,
            otherwise,
        } => {
            references_definition(condition, target)
                || references_definition(then, target)
                || references_definition(otherwise, target)
        }
        NodeKind::Case { arms, other } => {
            arms.iter().any(|(condition, value)| {
                references_definition(condition, target) || references_definition(value, target)
            }) || other
                .as_deref()
                .is_some_and(|fallback| references_definition(fallback, target))
        }
        NodeKind::Let { definitions, body } => {
            definitions.iter().any(|definition| match &definition.body {
                LetBody::Recursive(group) => {
                    group.iter().any(|node| references_definition(node, target))
                }
                LetBody::Expression(expression) => references_definition(expression, target),
                LetBody::Function { bounds, body } => {
                    bounds
                        .iter()
                        .any(|bound| references_definition(&bound.set, target))
                        || references_definition(body, target)
                }
                LetBody::Instance { substitutions } => substitutions
                    .iter()
                    .any(|(_, argument)| argument_references_definition(argument, target)),
            }) || references_definition(body, target)
        }
        NodeKind::Quantified { bounds, body, .. }
        | NodeKind::Image { bounds, body }
        | NodeKind::Function { bounds, body } => {
            bounds
                .iter()
                .any(|bound| references_definition(&bound.set, target))
                || references_definition(body, target)
        }
        NodeKind::Choose { bound, body } | NodeKind::Filter { bound, body } => {
            references_definition(&bound.set, target) || references_definition(body, target)
        }
        NodeKind::Record(fields) | NodeKind::Records(fields) => fields
            .iter()
            .any(|(_, value)| references_definition(value, target)),
        NodeKind::Except { function, changes } => {
            references_definition(function, target)
                || changes.iter().any(|change| {
                    references_definition(&change.value, target)
                        || change.path.iter().any(|selector| match selector {
                            SelectorNode::Field(_) => false,
                            SelectorNode::Index(indices) => indices
                                .iter()
                                .any(|index| references_definition(index, target)),
                        })
                })
        }
        NodeKind::Apply {
            function,
            arguments,
        } => {
            references_definition(function, target)
                || arguments
                    .iter()
                    .any(|argument| references_definition(argument, target))
        }
        _ => false,
    }
}

fn step_references_definition(step: &InstanceStep, target: usize) -> bool {
    step.arguments
        .iter()
        .any(|argument| argument_references_definition(argument, target))
}

fn callee_references_definition(callee: &Callee, target: usize) -> bool {
    matches!(callee, Callee::Definition(index) if *index == target)
}

fn operator_reference_references_definition(reference: &OperatorReference, target: usize) -> bool {
    match reference {
        OperatorReference::Callee(callee) => callee_references_definition(callee, target),
        OperatorReference::Lambda(body) => references_definition(body, target),
        OperatorReference::Substituted { steps, inner, .. } => {
            steps
                .iter()
                .any(|step| step_references_definition(step, target))
                || operator_reference_references_definition(inner, target)
        }
    }
}

fn argument_references_definition(argument: &Argument, target: usize) -> bool {
    match argument {
        Argument::Value(node) => references_definition(node, target),
        Argument::Operator(reference) => {
            operator_reference_references_definition(reference, target)
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct DefinitionNode {
    pub(crate) name: String,
    pub(crate) signature: String,
    pub(crate) parameters: Vec<usize>,
    pub(crate) body: DefinitionBody,
    pub(crate) constant: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum DefinitionBody {
    Expression(Node),
    Function {
        kind: FunctionKind,
        bounds: Vec<BoundNode>,
        body: Node,
    },
    BuiltIn(BuiltIn),
    ConstantValue(Value),
    OperatorTable(OperatorTable),
    Unsupported(String),
}

#[derive(Debug)]
pub(crate) struct ConstantNode {
    pub(crate) name: String,
    pub(crate) arity: usize,
    pub(crate) assignment: Option<ConstantAssignment>,
    pub(crate) override_definition: Option<usize>,
}

#[derive(Clone, Debug)]
pub(crate) struct AssumptionNode {
    pub(crate) end: Place,
    pub(crate) body: Node,
}

#[derive(Clone, Debug)]
pub(crate) struct Node {
    pub(crate) kind: NodeKind,
    pub(crate) place: Place,
    pub(crate) module: usize,
}

#[derive(Clone, Debug)]
pub(crate) enum NodeKind {
    Literal(Value),
    Number {
        value: i32,
        written: String,
    },
    Local(usize),
    Constant(usize),
    Parameter(usize),
    Variable(usize),
    Call {
        callee: Callee,
        arguments: Vec<Argument>,
    },
    Instance {
        steps: Vec<InstanceStep>,
        target: InstanceTarget,
    },
    DefinedFunction(usize),
    Prime(Box<Node>),
    Unchanged(Box<Node>),
    Enabled(Box<Node>),
    Square {
        action: Box<Node>,
        subscript: Box<Node>,
    },
    Angle {
        action: Box<Node>,
        subscript: Box<Node>,
    },
    Always(Box<Node>),
    Eventually(Box<Node>),
    LeadsTo(Box<Node>, Box<Node>),
    Fairness {
        kind: FairnessKind,
        subscript: Box<Node>,
        action: Box<Node>,
    },
    ActionComposition(Box<Node>, Box<Node>),
    And(Box<Node>, Box<Node>),
    Or(Box<Node>, Box<Node>),
    Implies(Box<Node>, Box<Node>),
    ConjunctionList(Vec<Node>),
    DisjunctionList(Vec<Node>),
    If {
        condition: Box<Node>,
        then: Box<Node>,
        otherwise: Box<Node>,
    },
    Case {
        arms: Vec<(Node, Node)>,
        other: Option<Box<Node>>,
    },
    Let {
        definitions: Vec<LetDefinition>,
        body: Box<Node>,
    },
    Quantified {
        junction: Junction,
        bounds: Vec<BoundNode>,
        body: Box<Node>,
    },
    Choose {
        bound: Box<BoundNode>,
        body: Box<Node>,
    },
    UnboundedQuantified {
        junction: Junction,
    },
    UnboundedChoose,
    SetOf(Vec<Node>),
    Filter {
        bound: Box<BoundNode>,
        body: Box<Node>,
    },
    Image {
        body: Box<Node>,
        bounds: Vec<BoundNode>,
    },
    Function {
        bounds: Vec<BoundNode>,
        body: Box<Node>,
    },
    Functions(Box<Node>, Box<Node>),
    Record(Vec<(Text, Node)>),
    Records(Vec<(Text, Node)>),
    Except {
        function: Box<Node>,
        changes: Vec<ChangeNode>,
    },
    Tuple(Vec<Node>),
    Apply {
        function: Box<Node>,
        arguments: Vec<Node>,
    },
    Field(Box<Node>, Text),
    Product(Vec<Node>),
    Unsupported(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Junction {
    Conjunction,
    Disjunction,
}

impl Junction {
    pub(crate) fn empty_value(self) -> bool {
        self == Junction::Conjunction
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Callee {
    Definition(usize),
    Constant(usize),
    Local(usize),
    Parameter(usize),
    BuiltIn(BuiltIn),
}

#[derive(Clone, Debug)]
pub(crate) enum Argument {
    Value(Node),
    Operator(OperatorReference),
}

#[derive(Clone, Debug)]
pub(crate) enum OperatorReference {
    Callee(Callee),
    Lambda(Box<Node>),
    Substituted {
        steps: Vec<InstanceStep>,
        inner: Box<OperatorReference>,
        display_name: String,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct LetDefinition {
    pub(crate) body: LetBody,
}

#[derive(Clone, Debug)]
pub(crate) enum LetBody {
    Recursive(Vec<Node>),
    Expression(Node),
    Function {
        bounds: Vec<BoundNode>,
        body: Node,
    },
    Instance {
        substitutions: Vec<(usize, Argument)>,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct BoundNode {
    pub(crate) names: Vec<String>,
    pub(crate) tuple: bool,
    pub(crate) set: Node,
}

#[derive(Clone, Debug)]
pub(crate) struct ChangeNode {
    pub(crate) path: Vec<SelectorNode>,
    pub(crate) value: Node,
}

#[derive(Clone, Debug)]
pub(crate) enum SelectorNode {
    Field(Text),
    Index(Vec<Node>),
}
