/// Where a piece of a module starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Place {
    /// Counted from 1.
    pub line: usize,
    /// Counted from 1 along the line, in characters.
    pub column: usize,
}

/// A name as the module writes it: an identifier, or the symbol of an operator it defines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    /// The identifier, or the operator's symbol in its ASCII form, such as `\cup` for `∪`.
    pub text: String,
    /// Where it is written.
    pub place: Place,
}

/// One TLA+ module, from its `---- MODULE` line to its `====` line.
#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    /// The name after `MODULE`.
    pub name: Name,
    /// The modules named after `EXTENDS`, in order.
    pub extends: Vec<Name>,
    /// Every unit of the module in the order it is written, with the separator lines left out.
    pub units: Vec<Unit>,
}

/// One unit of a module.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Unit {
    /// `VARIABLE x, y`.
    Variables(Vec<Name>),
    /// `CONSTANT N, F(_, _)`: each constant with the number of arguments it takes.
    Constants(Vec<Declared>),
    /// `RECURSIVE F(_)`: operators defined later that may call themselves.
    Recursive(Vec<Declared>),
    /// An operator, a function or a named instance, with whether it is `LOCAL`.
    Definition(Definition),
    /// `INSTANCE M WITH a <- e` written as a unit of its own, with whether it is `LOCAL`.
    Instance(Instance),
    /// `ASSUME`, `ASSUMPTION` or `AXIOM`, with its name when it has one.
    Assume(Assumption),
    /// `THEOREM`, `LEMMA`, `PROPOSITION` or `COROLLARY`, with its proof when it has one.
    Theorem(Theorem),
    /// `USE` or `HIDE` at the level of the module.
    Use(Usage),
    /// A module written inside this one.
    Module(Module),
}

/// A constant, a recursive operator or an operator parameter, with how many arguments it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared {
    /// Its name or operator symbol.
    pub name: Name,
    /// How many `_` it is declared with: 0 for a plain value.
    pub arity: usize,
}

/// A definition: `F(x) == e`, `f[x \in S] == e`, `a ++ b == e` or `I == INSTANCE M`.
#[derive(Clone, Debug, PartialEq)]
pub struct Definition {
    /// Whether it is `LOCAL`, so a module that extends or instances this one doesn't see it.
    pub local: bool,
    /// The name it defines.
    pub name: Name,
    /// What it defines.
    pub body: Defined,
}

/// What a definition defines.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Defined {
    /// An operator with its parameters, which are empty for `F == e`.
    Operator {
        /// Each parameter, in order.
        parameters: Vec<Declared>,
        /// The expression it stands for.
        body: Expr,
    },
    /// `f[x \in S, y \in T] == e`.
    Function {
        /// The bounds of the arguments.
        bounds: Vec<Bound>,
        /// The value at each argument.
        body: Expr,
    },
    /// `I(x) == INSTANCE M WITH ...`.
    Instance {
        /// Each parameter, in order.
        parameters: Vec<Declared>,
        /// The instance.
        instance: Instance,
    },
}

/// `INSTANCE M WITH a <- e, b <- f`.
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    /// Whether it is `LOCAL`.
    pub local: bool,
    /// The module it instantiates.
    pub module: Name,
    /// Each substitution, in order.
    pub substitutions: Vec<(Name, Expr)>,
}

/// `ASSUME e`, `ASSUME A == e`, and the same with `ASSUMPTION` or `AXIOM`.
#[derive(Clone, Debug, PartialEq)]
pub struct Assumption {
    /// The name, when it has one.
    pub name: Option<Name>,
    /// What it assumes.
    pub body: Expr,
}

/// A theorem and its proof.
#[derive(Clone, Debug, PartialEq)]
pub struct Theorem {
    /// The name, when it has one.
    pub name: Option<Name>,
    /// What it states.
    pub body: Statement,
    /// The proof, when it has one.
    pub proof: Option<Proof>,
}

/// What a theorem or a proof step states.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Statement {
    /// A formula.
    Formula(Expr),
    /// `ASSUME ... PROVE ...`.
    AssumeProve {
        /// What is assumed, in order.
        assumptions: Vec<Assumed>,
        /// What follows from them.
        goal: Box<Expr>,
    },
}

/// One item after `ASSUME` in `ASSUME ... PROVE`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Assumed {
    /// A formula, or a nested `ASSUME ... PROVE`.
    Statement(Statement),
    /// `NEW x`, `NEW x \in S`, `NEW CONSTANT x`, `NEW VARIABLE x` or `NEW F(_)`.
    New {
        /// The name and arity.
        declared: Declared,
        /// The set after `\in`, when there is one.
        set: Option<Expr>,
    },
    /// A definition made inside the assumptions.
    Definition(Definition),
}

/// A proof.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Proof {
    /// `OBVIOUS`.
    Obvious,
    /// `OMITTED`.
    Omitted,
    /// `BY ...`.
    By(Usage),
    /// Proof steps, the last of them `QED`.
    Steps(Vec<ProofStep>),
}

/// The facts and definitions of a `BY`, `USE` or `HIDE`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Usage {
    /// Whether it says `ONLY`.
    pub only: bool,
    /// The facts, in order: expressions, steps and `MODULE M`.
    pub facts: Vec<Expr>,
    /// The definitions named after `DEF` or `DEFS`.
    pub definitions: Vec<Expr>,
}

/// The level of a proof step: `<1>`, `<*>` or `<+>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Level {
    /// `<n>`.
    Number(usize),
    /// `<*>`: the level of the step around it.
    Same,
    /// `<+>`: one deeper than the step around it.
    Deeper,
}

/// One step of a proof.
#[derive(Clone, Debug, PartialEq)]
pub struct ProofStep {
    /// Its level.
    pub level: Level,
    /// The name after the level, such as `1` in `<1>1.`, or empty.
    pub name: String,
    /// What it does.
    pub body: StepBody,
    /// Its own proof, when it has one.
    pub proof: Option<Proof>,
    /// Where it starts.
    pub place: Place,
}

/// What a proof step does.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum StepBody {
    /// `QED`.
    Qed,
    /// A statement to prove.
    Assert(Statement),
    /// `SUFFICES` and a statement.
    Suffices(Statement),
    /// `CASE e`.
    Case(Expr),
    /// `PICK x \in S : e`.
    Pick {
        /// The bounds of what is picked.
        bounds: Vec<Bound>,
        /// What holds of it.
        body: Expr,
    },
    /// `HAVE e`.
    Have(Expr),
    /// `TAKE x \in S`.
    Take(Vec<Bound>),
    /// `WITNESS e, f`.
    Witness(Vec<Expr>),
    /// `DEFINE` or bare definitions.
    Define(Vec<Definition>),
    /// `USE` or `HIDE` as a step.
    Use(Usage),
    /// `INSTANCE M` as a step.
    Instance(Instance),
}

/// The names bound by `x \in S`, `x, y \in S`, `<<x, y>> \in S` or an unbounded `x`.
#[derive(Clone, Debug, PartialEq)]
pub struct Bound {
    /// The names, each bound to a member of the set, or the names of a tuple pattern.
    pub names: Vec<Name>,
    /// Whether the names are a tuple pattern `<<x, y>>` that one member is split into.
    pub tuple: bool,
    /// The set, when the names are bounded.
    pub set: Option<Expr>,
}

/// An expression and where it starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    /// What it is.
    pub kind: ExprKind,
    /// Where it starts.
    pub place: Place,
}

/// One part of a name reached through instances, such as `M(x)` in `M(x)!Op`.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    /// The identifier, operator symbol, or selector such as `1` or `<<`.
    pub name: Name,
    /// The arguments given to it, empty when none are written.
    pub arguments: Vec<Expr>,
}

/// The kinds of quantifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Quantifier {
    /// `\A`.
    Forall,
    /// `\E`.
    Exists,
    /// `\AA`, over temporal values.
    TemporalForall,
    /// `\EE`, over temporal values.
    TemporalExists,
}

/// One change in an `EXCEPT`: the path into the value and its new value.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// Each step of the path after `!`.
    pub path: Vec<Selector>,
    /// The new value, in which `@` is the old one.
    pub value: Expr,
}

/// One step into a value in an `EXCEPT` path.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Selector {
    /// `.field`.
    Field(Name),
    /// `[a, b]`.
    Index(Vec<Expr>),
}

/// What an expression is.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ExprKind {
    /// A name, possibly through instances, applied to its arguments when it has any.
    Name(Vec<Segment>),
    /// A number as written: digits, a decimal, or `\b`, `\o` or `\h` and digits.
    Number(String),
    /// A string, with its escapes read.
    Text(String),
    /// `@` in an `EXCEPT`.
    Old,
    /// A proof step named as a fact, such as `<1>2`.
    StepName {
        /// Its level.
        level: Level,
        /// Its name.
        name: String,
    },
    /// `MODULE M` named as a fact.
    ModuleName(Name),
    /// An expression in parentheses.
    Parens(Box<Expr>),
    /// A prefix operator.
    Prefix(Name, Box<Expr>),
    /// An infix operator.
    Infix(Name, Box<Expr>, Box<Expr>),
    /// A postfix operator, such as `'`.
    Postfix(Name, Box<Expr>),
    /// `A \X B \X C`.
    Product(Vec<Expr>),
    /// A bulleted list of `/\` (true) or `\/` (false).
    Bullets(bool, Vec<Expr>),
    /// `IF c THEN a ELSE b`.
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    /// `CASE p -> e [] q -> f [] OTHER -> g`.
    Case(Vec<(Expr, Expr)>, Option<Box<Expr>>),
    /// `LET defs IN body`.
    Let(Vec<Unit>, Box<Expr>),
    /// `\A x \in S : P` and the other quantifiers.
    Quantified(Quantifier, Vec<Bound>, Box<Expr>),
    /// `CHOOSE x \in S : P`.
    Choose(Box<Bound>, Box<Expr>),
    /// `{a, b}`.
    SetOf(Vec<Expr>),
    /// `{x \in S : P}`.
    Filter(Box<Bound>, Box<Expr>),
    /// `{e : x \in S}`.
    Image(Box<Expr>, Vec<Bound>),
    /// `[x \in S |-> e]`.
    Function(Vec<Bound>, Box<Expr>),
    /// `[S -> T]`.
    Functions(Box<Expr>, Box<Expr>),
    /// `[a |-> e, b |-> f]`.
    Record(Vec<(Name, Expr)>),
    /// `[a : S, b : T]`.
    Records(Vec<(Name, Expr)>),
    /// `[f EXCEPT ![a] = e, !.b = f]`.
    Except(Box<Expr>, Vec<Change>),
    /// `<<a, b>>`.
    Tuple(Vec<Expr>),
    /// `f[a, b]`.
    Apply(Box<Expr>, Vec<Expr>),
    /// `r.field`.
    Field(Box<Expr>, Name),
    /// `[A]_v`.
    Square(Box<Expr>, Box<Expr>),
    /// `<<A>>_v`.
    Angle(Box<Expr>, Box<Expr>),
    /// `WF_v(A)` (false) or `SF_v(A)` (true).
    Fair(bool, Box<Expr>, Box<Expr>),
    /// `LAMBDA x, y : e`.
    Lambda(Vec<Name>, Box<Expr>),
    /// `label :: e` or `label(x) :: e`.
    Label(Name, Vec<Name>, Box<Expr>),
}
