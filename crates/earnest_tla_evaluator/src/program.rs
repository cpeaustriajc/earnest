use earnest_tla_syntax::Place;
use earnest_tla_values::{Text, Value};

use crate::built_in::BuiltIn;

/// A spec lowered for evaluation: each name resolved to the definition, constant or bound
/// variable it means.
#[derive(Debug)]
pub(crate) struct Program {
    pub(crate) module_names: Vec<String>,
    pub(crate) definitions: Vec<DefinitionNode>,
    pub(crate) constants: Vec<ConstantNode>,
    pub(crate) assumptions: Vec<AssumptionNode>,
}

#[derive(Debug)]
pub(crate) struct DefinitionNode {
    pub(crate) parameters: Vec<usize>,
    pub(crate) body: DefinitionBody,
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
    pub(crate) value: Option<Value>,
}

#[derive(Debug)]
pub(crate) struct AssumptionNode {
    pub(crate) body: Node,
}

/// One expression, with each name resolved.
///
/// A local name is counted from the innermost binding: `Local(0)` is the name bound last.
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
    Call {
        callee: Callee,
        arguments: Vec<Argument>,
    },
    DefinedFunction(usize),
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

/// How a list of formulas, or a formula over every element of a set, combines into one truth
/// value: `/\` and `\A` are conjunctions, `\/` and `\E` disjunctions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Junction {
    Conjunction,
    Disjunction,
}

impl Junction {
    /// The value of the empty list, which is also what a list keeps while no formula decides it.
    pub(crate) fn empty_value(self) -> bool {
        self == Junction::Conjunction
    }
}

#[derive(Debug)]
pub(crate) enum Callee {
    Definition(usize),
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

/// `x, y \in S` binds two names, each to every element of `S`; `<<x, y>> \in S` binds them to
/// the parts of each element.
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
