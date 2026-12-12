use std::collections::HashMap;

use earnest_tla_syntax::Place;
use earnest_tla_values::{Text, Value};

use crate::built_in::BuiltIn;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RootSymbol {
    Definition(usize),
    Function(usize),
    Constant(usize),
    Variable(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FairnessKind {
    Weak,
    Strong,
}

#[derive(Debug)]
pub(crate) struct Program {
    pub(crate) module_names: Vec<String>,
    pub(crate) variables: Vec<String>,
    pub(crate) definitions: Vec<DefinitionNode>,
    pub(crate) constants: Vec<ConstantNode>,
    pub(crate) assumptions: Vec<AssumptionNode>,
    pub(crate) root_symbols: HashMap<String, RootSymbol>,
    pub(crate) definition_overrides: HashMap<usize, usize>,
}

impl Program {
    pub(crate) fn resolve_definition_index(&self, index: usize) -> usize {
        resolve_override(&self.definition_overrides, self.definitions.len(), index)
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
                    DefinitionBody::Expression(node) => node_is_constant(
                        node,
                        &self.definitions,
                        &self.constants,
                        &self.definition_overrides,
                    ),
                    DefinitionBody::Function { bounds, body } => {
                        bounds_are_constant(
                            bounds,
                            &self.definitions,
                            &self.constants,
                            &self.definition_overrides,
                        ) && node_is_constant(
                            body,
                            &self.definitions,
                            &self.constants,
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

fn is_side_effect(built_in: BuiltIn) -> bool {
    matches!(
        built_in,
        BuiltIn::Print
            | BuiltIn::PrintT
            | BuiltIn::Assert
            | BuiltIn::TlcGet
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
) -> usize {
    for _ in 0..limit {
        let Some(target) = definition_overrides.get(&index) else {
            break;
        };
        index = *target;
    }
    index
}

fn bounds_are_constant(
    bounds: &[BoundNode],
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    bounds
        .iter()
        .all(|bound| node_is_constant(&bound.set, definitions, constants, definition_overrides))
}

fn argument_is_constant(
    argument: &Argument,
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    match argument {
        Argument::Value(node) => {
            node_is_constant(node, definitions, constants, definition_overrides)
        }
        Argument::Operator(reference) => match reference {
            OperatorReference::Callee(Callee::Definition(index)) => {
                let resolved = resolve_override(definition_overrides, definitions.len(), *index);
                definitions[resolved].constant
            }
            OperatorReference::Callee(Callee::Constant(index)) => {
                match constants[*index].override_definition {
                    Some(target) => {
                        let resolved =
                            resolve_override(definition_overrides, definitions.len(), target);
                        definitions[resolved].constant
                    }
                    None => true,
                }
            }
            OperatorReference::Callee(Callee::Local(_)) => true,
            OperatorReference::Callee(Callee::BuiltIn(built_in)) => !is_side_effect(*built_in),
            OperatorReference::Lambda(body) => {
                node_is_constant(body, definitions, constants, definition_overrides)
            }
        },
    }
}

fn node_is_constant(
    node: &Node,
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    match &node.kind {
        NodeKind::Literal(_) | NodeKind::Number { .. } | NodeKind::Local(_) => true,
        NodeKind::Constant(index) => match constants[*index].override_definition {
            Some(target) => {
                let resolved = resolve_override(definition_overrides, definitions.len(), target);
                definitions[resolved].constant
            }
            None => true,
        },
        NodeKind::DefinedFunction(index) => {
            let resolved = resolve_override(definition_overrides, definitions.len(), *index);
            definitions[resolved].constant
        }
        NodeKind::Call { callee, arguments } => {
            let callee_constant = match callee {
                Callee::Definition(index) => {
                    let resolved =
                        resolve_override(definition_overrides, definitions.len(), *index);
                    definitions[resolved].constant
                }
                Callee::Constant(index) => match constants[*index].override_definition {
                    Some(target) => {
                        let resolved =
                            resolve_override(definition_overrides, definitions.len(), target);
                        definitions[resolved].constant
                    }
                    None => true,
                },
                Callee::Local(_) => true,
                Callee::BuiltIn(built_in) => !is_side_effect(*built_in),
            };
            callee_constant
                && arguments.iter().all(|argument| {
                    argument_is_constant(argument, definitions, constants, definition_overrides)
                })
        }
        NodeKind::Variable(_)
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
            node_is_constant(left, definitions, constants, definition_overrides)
                && node_is_constant(right, definitions, constants, definition_overrides)
        }
        NodeKind::ConjunctionList(items)
        | NodeKind::DisjunctionList(items)
        | NodeKind::SetOf(items)
        | NodeKind::Tuple(items)
        | NodeKind::Product(items) => items
            .iter()
            .all(|item| node_is_constant(item, definitions, constants, definition_overrides)),
        _ => compound_node_is_constant(node, definitions, constants, definition_overrides),
    }
}

fn compound_node_is_constant(
    node: &Node,
    definitions: &[DefinitionNode],
    constants: &[ConstantNode],
    definition_overrides: &HashMap<usize, usize>,
) -> bool {
    match &node.kind {
        NodeKind::If {
            condition,
            then,
            otherwise,
        } => {
            node_is_constant(condition, definitions, constants, definition_overrides)
                && node_is_constant(then, definitions, constants, definition_overrides)
                && node_is_constant(otherwise, definitions, constants, definition_overrides)
        }
        NodeKind::Case { arms, other } => {
            arms.iter().all(|(condition, value)| {
                node_is_constant(condition, definitions, constants, definition_overrides)
                    && node_is_constant(value, definitions, constants, definition_overrides)
            }) && other.as_deref().is_none_or(|fallback| {
                node_is_constant(fallback, definitions, constants, definition_overrides)
            })
        }
        NodeKind::Let {
            definitions: local_definitions,
            body,
        } => {
            local_definitions
                .iter()
                .all(|definition| match &definition.body {
                    LetBody::Expression(expression) => {
                        node_is_constant(expression, definitions, constants, definition_overrides)
                    }
                    LetBody::Function { bounds, body } => {
                        bounds_are_constant(bounds, definitions, constants, definition_overrides)
                            && node_is_constant(body, definitions, constants, definition_overrides)
                    }
                })
                && node_is_constant(body, definitions, constants, definition_overrides)
        }
        NodeKind::Quantified { bounds, body, .. }
        | NodeKind::Image { bounds, body }
        | NodeKind::Function { bounds, body } => {
            bounds_are_constant(bounds, definitions, constants, definition_overrides)
                && node_is_constant(body, definitions, constants, definition_overrides)
        }
        NodeKind::Choose { bound, body } | NodeKind::Filter { bound, body } => {
            node_is_constant(&bound.set, definitions, constants, definition_overrides)
                && node_is_constant(body, definitions, constants, definition_overrides)
        }
        NodeKind::Record(fields) | NodeKind::Records(fields) => fields.iter().all(|(_, value)| {
            node_is_constant(value, definitions, constants, definition_overrides)
        }),
        NodeKind::Except { function, changes } => {
            node_is_constant(function, definitions, constants, definition_overrides)
                && changes.iter().all(|change| {
                    node_is_constant(&change.value, definitions, constants, definition_overrides)
                        && change.path.iter().all(|selector| match selector {
                            SelectorNode::Field(_) => true,
                            SelectorNode::Index(indices) => indices.iter().all(|index| {
                                node_is_constant(
                                    index,
                                    definitions,
                                    constants,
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
            node_is_constant(function, definitions, constants, definition_overrides)
                && arguments.iter().all(|argument| {
                    node_is_constant(argument, definitions, constants, definition_overrides)
                })
        }
        NodeKind::Field(record, _) => {
            node_is_constant(record, definitions, constants, definition_overrides)
        }
        _ => false,
    }
}

#[derive(Debug)]
pub(crate) struct DefinitionNode {
    pub(crate) name: String,
    pub(crate) signature: String,
    pub(crate) parameters: Vec<usize>,
    pub(crate) body: DefinitionBody,
    pub(crate) constant: bool,
}

#[derive(Debug)]
pub(crate) enum DefinitionBody {
    Expression(Node),
    Function { bounds: Vec<BoundNode>, body: Node },
    BuiltIn(BuiltIn),
    Unsupported(String),
}

#[derive(Debug)]
pub(crate) struct ConstantNode {
    pub(crate) name: String,
    pub(crate) arity: usize,
    pub(crate) value: Option<Value>,
    pub(crate) override_definition: Option<usize>,
}

#[derive(Debug)]
pub(crate) struct AssumptionNode {
    pub(crate) body: Node,
}

#[derive(Debug)]
pub(crate) struct Node {
    pub(crate) kind: NodeKind,
    pub(crate) place: Place,
    pub(crate) module: usize,
}

#[derive(Debug)]
pub(crate) enum NodeKind {
    Literal(Value),
    Number {
        value: i32,
        written: String,
    },
    Local(usize),
    Constant(usize),
    Variable(usize),
    Call {
        callee: Callee,
        arguments: Vec<Argument>,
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

#[derive(Debug)]
pub(crate) enum Callee {
    Definition(usize),
    Constant(usize),
    Local(usize),
    BuiltIn(BuiltIn),
}

#[derive(Debug)]
pub(crate) enum Argument {
    Value(Node),
    Operator(OperatorReference),
}

#[derive(Debug)]
pub(crate) enum OperatorReference {
    Callee(Callee),
    Lambda(Box<Node>),
}

#[derive(Debug)]
pub(crate) struct LetDefinition {
    pub(crate) body: LetBody,
}

#[derive(Debug)]
pub(crate) enum LetBody {
    Expression(Node),
    Function { bounds: Vec<BoundNode>, body: Node },
}

#[derive(Debug)]
pub(crate) struct BoundNode {
    pub(crate) names: usize,
    pub(crate) tuple: bool,
    pub(crate) set: Node,
}

#[derive(Debug)]
pub(crate) struct ChangeNode {
    pub(crate) path: Vec<SelectorNode>,
    pub(crate) value: Node,
}

#[derive(Debug)]
pub(crate) enum SelectorNode {
    Field(Text),
    Index(Vec<Node>),
}
