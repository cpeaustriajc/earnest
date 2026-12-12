use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;

use earnest_tla_values::{
    FunctionDomain, FunctionValue, InternTable, LazySet, RecordValue, SetValue, Text, Value,
};

use crate::built_in::{self, BuiltIn, Surroundings};
use crate::error::EvaluationError;
use crate::program::{
    Argument, BoundNode, Callee, ChangeNode, DefinitionBody, Junction, LetBody, Node, NodeKind,
    OperatorReference, Program, SelectorNode,
};
use crate::sets;

pub(crate) type Evaluated = Result<Value, EvaluationError>;

/// The names bound around an expression, innermost first.
pub(crate) type Environment<'program> = Option<Rc<Frame<'program>>>;

pub(crate) struct Frame<'program> {
    pub(crate) binding: Binding<'program>,
    pub(crate) parent: Environment<'program>,
}

#[derive(Clone)]
pub(crate) enum Binding<'program> {
    Value(Value),
    Lazy(Rc<Lazy<'program>>),
    Operator(Rc<Closure<'program>>),
    Definition(usize),
    Constant(usize),
    BuiltIn(BuiltIn),
    Function {
        bounds: &'program [BoundNode],
        body: &'program Node,
    },
}

/// An argument of a defined operator, evaluated the first time the operator's body uses it, as
/// TLC evaluates it.
pub(crate) struct Lazy<'program> {
    pub(crate) node: &'program Node,
    pub(crate) environment: Environment<'program>,
    pub(crate) value: OnceCell<Value>,
}

/// A LAMBDA, or an operator a LET defines, with the names bound where it was written.
pub(crate) struct Closure<'program> {
    pub(crate) body: &'program Node,
    pub(crate) environment: Environment<'program>,
}

pub(crate) fn bind<'program>(
    environment: &Environment<'program>,
    binding: Binding<'program>,
) -> Rc<Frame<'program>> {
    Rc::new(Frame {
        binding,
        parent: environment.clone(),
    })
}

pub(crate) fn frame<'environment, 'program>(
    environment: &'environment Environment<'program>,
    depth: usize,
) -> Result<&'environment Rc<Frame<'program>>, EvaluationError> {
    let mut current = environment;
    for _ in 0..depth {
        match current {
            Some(found) => current = &found.parent,
            None => break,
        }
    }
    current
        .as_ref()
        .ok_or_else(|| EvaluationError::evaluation("A bound name has no value.".to_owned()))
}

/// The values one name of `x, y \in S` takes, or `<<x, y>> \in S` split into parts.
pub(crate) struct Slot {
    pub(crate) elements: Vec<Value>,
    pub(crate) parts: Option<usize>,
}

#[derive(Clone, Copy)]
pub(crate) enum StateFrame<'state> {
    None,
    Full(&'state [Value]),
    Partial(&'state [Option<Value>]),
}

impl<'state> StateFrame<'state> {
    pub(crate) fn lookup(&self, index: usize) -> Option<&'state Value> {
        match self {
            StateFrame::None => None,
            StateFrame::Full(values) => values.get(index),
            StateFrame::Partial(values) => values.get(index).and_then(Option::as_ref),
        }
    }

    pub(crate) fn is_none(&self) -> bool {
        matches!(self, StateFrame::None)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct States<'state> {
    pub(crate) current: StateFrame<'state>,
    pub(crate) next: StateFrame<'state>,
}

impl<'state> States<'state> {
    pub(crate) fn empty() -> Self {
        Self {
            current: StateFrame::None,
            next: StateFrame::None,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.current.is_none() && self.next.is_none()
    }

    pub(crate) fn full_current(values: &'state [Value]) -> Self {
        Self {
            current: StateFrame::Full(values),
            next: StateFrame::None,
        }
    }

    pub(crate) fn partial_current(values: &'state [Option<Value>]) -> Self {
        Self {
            current: StateFrame::Partial(values),
            next: StateFrame::None,
        }
    }

    pub(crate) fn transition(current: StateFrame<'state>, next: &'state [Option<Value>]) -> Self {
        Self {
            current,
            next: StateFrame::Partial(next),
        }
    }

    pub(crate) fn full_transition(current: &'state [Value], next: &'state [Value]) -> Self {
        Self {
            current: StateFrame::Full(current),
            next: StateFrame::Full(next),
        }
    }

    pub(crate) fn primed(self) -> Self {
        Self {
            current: self.next,
            next: StateFrame::None,
        }
    }

    pub(crate) fn unprimed(self) -> Self {
        Self {
            current: self.current,
            next: StateFrame::None,
        }
    }
}

/// Evaluates the nodes of a program as TLC evaluates the expressions they come from.
pub(crate) struct Evaluator<'program, 'cache> {
    program: &'program Program,
    table: &'cache mut InternTable,
    printed: &'cache mut Vec<String>,
    definition_values: &'cache mut HashMap<usize, Value>,
}

impl Surroundings for Evaluator<'_, '_> {
    fn print(&mut self, line: String) {
        self.printed.push(line);
    }

    fn intern(&mut self, content: &str) -> Value {
        Value::String(self.table.intern(content))
    }
}

/// The text TLC gives a value's kind in its messages.
pub(crate) fn kind_string(value: &Value) -> &'static str {
    match value {
        Value::Boolean(_) => "a Boolean value",
        Value::Integer(_) => "an integer",
        Value::String(_) => "a string",
        Value::Model(_) => "a model value",
        Value::Set(_) => "a set of the form {e1, ... ,eN}",
        Value::Interval(_) => "a set of the form i..j",
        Value::Tuple(_) => "a tuple",
        Value::Record(_) => "a record",
        Value::Function(_) => "a function  of the form (d1 :> e1 @@ ... @@ dN :> eN)",
        Value::Lazy(lazy) => match lazy.as_ref() {
            LazySet::PowerSet(_) => "a set of the form SUBSET S",
            LazySet::Functions { .. } => "a set of the form [S -> T]",
            LazySet::Records { .. } => "a set of the form [d1 : S1, ... , dN : SN]",
            LazySet::Product(_) => "a cartesian product",
            LazySet::Union(..) => "a set of the form S \\cup T",
            LazySet::Intersection(..) => "a set of the form S \\cap T",
            LazySet::Difference(..) => "a set of the form S \\ T",
            LazySet::BigUnion(_) => "a set of the form UNION  S",
            _ => "a special set constant",
        },
        _ => "a special set constant",
    }
}

pub(crate) fn shown(value: &Value) -> Result<String, EvaluationError> {
    Ok(value.describe()?)
}

impl<'program, 'cache> Evaluator<'program, 'cache> {
    pub(crate) fn new(
        program: &'program Program,
        table: &'cache mut InternTable,
        printed: &'cache mut Vec<String>,
        definition_values: &'cache mut HashMap<usize, Value>,
    ) -> Self {
        Self {
            program,
            table,
            printed,
            definition_values,
        }
    }

    pub(crate) fn program(&self) -> &'program Program {
        self.program
    }

    /// The lines `Print` and `PrintT` printed so far, taken out.
    pub(crate) fn take_printed(&mut self) -> Vec<String> {
        std::mem::take(self.printed)
    }

    /// Where a node is, as TLC names a place in its messages; TLC names a number by the number
    /// itself.
    pub(crate) fn location(&self, node: &Node) -> String {
        if let NodeKind::Number { written, .. } = &node.kind {
            return written.clone();
        }
        let module = self
            .program
            .module_names
            .get(node.module)
            .map_or("", String::as_str);
        format!(
            "line {line}, col {column} to line {line}, col {column} of module {module}",
            line = node.place.line,
            column = node.place.column,
        )
    }

    pub(crate) fn located(&self, message: &str, node: &Node) -> EvaluationError {
        EvaluationError::evaluation(format!("{message}\n{}", self.location(node)))
    }

    pub(crate) fn expected_boolean(&self, node: &Node) -> EvaluationError {
        EvaluationError::evaluation(format!(
            "TLC expected a boolean value, but did not find one. {}",
            self.location(node)
        ))
    }

    /// Evaluates an assumption, which TLC requires to be `TRUE` or `FALSE`.
    pub(crate) fn assumption(&mut self, node: &'program Node) -> Result<bool, EvaluationError> {
        match self.evaluate(node, &None, States::empty())? {
            Value::Boolean(holds) => Ok(holds),
            _ => Err(self.expected_boolean(node)),
        }
    }

    pub(crate) fn evaluate(
        &mut self,
        node: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        match &node.kind {
            NodeKind::Literal(value) => Ok(value.clone()),
            NodeKind::Number { value, .. } => Ok(Value::Integer(*value)),
            NodeKind::Local(depth) => self.local(*depth, environment, states),
            NodeKind::Constant(index) => self.constant(*index, states),
            NodeKind::Variable(index) => match states.current.lookup(*index) {
                Some(value) => Ok(value.clone()),
                None => Err(self.located(
                    &format!(
                        "In evaluation, the identifier {} is either undefined or not an operator.",
                        self.program.variables[*index]
                    ),
                    node,
                )),
            },
            NodeKind::Call { callee, arguments } => {
                self.call(callee, arguments, environment, node, states)
            }
            NodeKind::DefinedFunction(index) => self.defined_function(*index, states),
            NodeKind::Prime(inner) => self.evaluate(inner, environment, states.primed()),
            NodeKind::Unchanged(_)
            | NodeKind::Angle { .. }
            | NodeKind::Square { .. }
            | NodeKind::Enabled(_)
            | NodeKind::ActionComposition(..)
            | NodeKind::Always(_)
            | NodeKind::Eventually(_)
            | NodeKind::LeadsTo(..)
            | NodeKind::Fairness { .. } => {
                self.evaluate_action_or_temporal(node, environment, states)
            }
            NodeKind::And(left, right) => self.and(left, right, environment, node, states),
            NodeKind::Or(left, right) => self.or(left, right, environment, node, states),
            NodeKind::Implies(left, right) => self.implies(left, right, environment, node, states),
            NodeKind::ConjunctionList(items) => {
                self.list(items, Junction::Conjunction, environment, states)
            }
            NodeKind::DisjunctionList(items) => {
                self.list(items, Junction::Disjunction, environment, states)
            }
            NodeKind::If {
                condition,
                then,
                otherwise,
            } => self.if_then_else(condition, then, otherwise, environment, node, states),
            NodeKind::Case { arms, other } => {
                self.case(arms, other.as_deref(), environment, node, states)
            }
            NodeKind::Let { definitions, body } => {
                self.let_in(definitions, body, environment, states)
            }
            NodeKind::Quantified {
                junction,
                bounds,
                body,
            } => self.quantified(*junction, bounds, body, environment, states),
            NodeKind::Choose { bound, body } => self.choose(bound, body, environment, node, states),
            _ => self.evaluate_structure(node, environment, states),
        }
    }

    fn evaluate_action_or_temporal(
        &mut self,
        node: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        match &node.kind {
            NodeKind::Unchanged(inner) => {
                let before = self.evaluate(inner, environment, states.unprimed())?;
                let after = self.evaluate(inner, environment, states.primed())?;
                Ok(Value::Boolean(before.equals(&after)?))
            }
            NodeKind::Angle { action, subscript } => {
                match self.boolean(action, environment, states)? {
                    Err(_) => Err(self.located(
                        "Attempted to evaluate an expression of the form <<A>>_e when A was not a boolean.",
                        node,
                    )),
                    Ok(false) => Ok(Value::Boolean(false)),
                    Ok(true) => {
                        let before = self.evaluate(subscript, environment, states.unprimed())?;
                        let after = self.evaluate(subscript, environment, states.primed())?;
                        Ok(Value::Boolean(!before.equals(&after)?))
                    }
                }
            }
            NodeKind::Square { action, subscript } => {
                match self.boolean(action, environment, states)? {
                    Err(_) => Err(self.located(
                        "Attempted to evaluate an expression of the form [A]_e when A was not a boolean.",
                        node,
                    )),
                    Ok(true) => Ok(Value::Boolean(true)),
                    Ok(false) => {
                        let before = self.evaluate(subscript, environment, states.unprimed())?;
                        let after = self.evaluate(subscript, environment, states.primed())?;
                        Ok(Value::Boolean(before.equals(&after)?))
                    }
                }
            }
            NodeKind::Enabled(action) => {
                let enabled = crate::state::is_enabled(self, action, environment, states.current)?;
                Ok(Value::Boolean(enabled))
            }
            NodeKind::ActionComposition(first, second) => {
                let _ = (first, second);
                Err(self.located(
                    "The current version of TLC does not support action composition.  An incomplete implementation can be enabled via the tlc2.tool.impl.Tool.cdot=true java property.",
                    node,
                ))
            }
            NodeKind::Always(inner) | NodeKind::Eventually(inner) => {
                let _ = inner;
                Err(EvaluationError::unsupported(format!(
                    "earnest can't evaluate temporal expressions yet ({})",
                    self.location(node)
                )))
            }
            NodeKind::LeadsTo(left, right) => {
                let _ = (left, right);
                Err(EvaluationError::unsupported(format!(
                    "earnest can't evaluate temporal expressions yet ({})",
                    self.location(node)
                )))
            }
            NodeKind::Fairness {
                kind,
                subscript,
                action,
            } => {
                let _ = (kind, subscript, action);
                Err(EvaluationError::unsupported(format!(
                    "earnest can't evaluate temporal expressions yet ({})",
                    self.location(node)
                )))
            }
            _ => Err(EvaluationError::unsupported(format!(
                "earnest can't evaluate this expression yet ({})",
                self.location(node)
            ))),
        }
    }

    fn evaluate_structure(
        &mut self,
        node: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        match &node.kind {
            NodeKind::SetOf(items) => {
                let elements = self.evaluate_all(items, environment, states)?;
                Ok(Value::Set(Rc::new(SetValue::new(elements))))
            }
            NodeKind::Filter { bound, body } => self.filter(bound, body, environment, states),
            NodeKind::Image { body, bounds } => self.image(body, bounds, environment, states),
            NodeKind::Function { bounds, body } => self.function(bounds, body, environment, states),
            NodeKind::Functions(domain, range) => {
                let domain = self.evaluate(domain, environment, states)?;
                let range = self.evaluate(range, environment, states)?;
                Ok(Value::Lazy(Rc::new(LazySet::Functions { domain, range })))
            }
            NodeKind::Record(fields) => {
                let mut names = Vec::with_capacity(fields.len());
                let mut values = Vec::with_capacity(fields.len());
                for (name, value) in fields {
                    names.push(name.clone());
                    values.push(self.evaluate(value, environment, states)?);
                }
                Ok(Value::Record(Rc::new(RecordValue::new(names, values))))
            }
            NodeKind::Records(fields) => self.records(fields, environment, states),
            NodeKind::Except { function, changes } => {
                self.except(function, changes, environment, states)
            }
            NodeKind::Tuple(items) => {
                let elements = self.evaluate_all(items, environment, states)?;
                Ok(Value::Tuple(elements.into()))
            }
            NodeKind::Apply {
                function,
                arguments,
            } => self.apply(function, arguments, environment, node, states),
            NodeKind::Field(record, name) => self.field(record, name, environment, node, states),
            NodeKind::Product(items) => {
                let sets = self.evaluate_all(items, environment, states)?;
                Ok(Value::Lazy(Rc::new(LazySet::Product(sets))))
            }
            NodeKind::Unsupported(message) => Err(EvaluationError::unsupported(message.clone())),
            _ => Err(EvaluationError::unsupported(format!(
                "earnest can't evaluate this expression yet ({})",
                self.location(node)
            ))),
        }
    }

    fn evaluate_all(
        &mut self,
        nodes: &'program [Node],
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Result<Vec<Value>, EvaluationError> {
        let mut values = Vec::with_capacity(nodes.len());
        for node in nodes {
            values.push(self.evaluate(node, environment, states)?);
        }
        Ok(values)
    }

    fn local(
        &mut self,
        depth: usize,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let found = Rc::clone(frame(environment, depth)?);
        match &found.binding {
            Binding::Value(value) => Ok(value.clone()),
            Binding::Lazy(lazy) => self.force(lazy, states),
            Binding::Operator(closure) => self.evaluate(closure.body, &closure.environment, states),
            Binding::Definition(index) => self.call_definition(*index, &[], environment, states),
            Binding::Constant(index) => self.constant(*index, states),
            Binding::BuiltIn(built_in) => built_in::apply(*built_in, &[], self),
            Binding::Function { bounds, body } => {
                let own = Some(Rc::clone(&found));
                self.function(bounds, body, &own, states)
            }
        }
    }

    fn force(&mut self, lazy: &Lazy<'program>, states: States<'_>) -> Evaluated {
        if states.is_empty() {
            if let Some(value) = lazy.value.get() {
                return Ok(value.clone());
            }
            let value = self.evaluate(lazy.node, &lazy.environment, states)?;
            let _ = lazy.value.set(value.clone());
            return Ok(value);
        }
        self.evaluate(lazy.node, &lazy.environment, states)
    }

    pub(crate) fn constant(&mut self, index: usize, states: States<'_>) -> Evaluated {
        let constant = &self.program.constants[index];
        if let Some(target) = constant.override_definition {
            return self.call_definition(target, &[], &None, states);
        }
        constant.value.clone().ok_or_else(|| {
            EvaluationError::evaluation(format!(
                "The constant parameter {} is not assigned a value by the configuration file.",
                constant.name
            ))
        })
    }

    pub(crate) fn defined_function(&mut self, index: usize, states: States<'_>) -> Evaluated {
        let index = self.program.resolve_definition_index(index);
        let program = self.program;
        let definition = &program.definitions[index];
        if !matches!(definition.body, DefinitionBody::Function { .. }) {
            return self.call_definition(index, &[], &None, states);
        }
        if definition.constant
            && let Some(value) = self.definition_values.get(&index)
        {
            return Ok(value.clone());
        }
        let DefinitionBody::Function { bounds, body } = &definition.body else {
            return Err(EvaluationError::evaluation(
                "A function definition has no function.".to_owned(),
            ));
        };
        let value = self.function(bounds, body, &None, states)?;
        if definition.constant {
            self.definition_values.insert(index, value.clone());
        }
        Ok(value)
    }

    fn call(
        &mut self,
        callee: &Callee,
        arguments: &'program [Argument],
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        match callee {
            Callee::BuiltIn(built_in) => {
                self.call_built_in(*built_in, arguments, environment, node, states)
            }
            Callee::Definition(index) => {
                self.call_definition(*index, arguments, environment, states)
            }
            Callee::Constant(index) => {
                self.call_constant(*index, arguments, environment, node, states)
            }
            Callee::Local(depth) => {
                let found = Rc::clone(frame(environment, *depth)?);
                match &found.binding {
                    Binding::Operator(closure) => {
                        let bound =
                            Self::bind_arguments(arguments, environment, &closure.environment)?;
                        self.evaluate(closure.body, &bound, states)
                    }
                    Binding::Definition(index) => {
                        self.call_definition(*index, arguments, environment, states)
                    }
                    Binding::Constant(index) => {
                        self.call_constant(*index, arguments, environment, node, states)
                    }
                    Binding::BuiltIn(built_in) => {
                        self.call_built_in(*built_in, arguments, environment, node, states)
                    }
                    _ => Err(self.located("Attempted to apply a value as an operator.", node)),
                }
            }
        }
    }

    fn call_constant(
        &mut self,
        index: usize,
        arguments: &'program [Argument],
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        let constant = &self.program.constants[index];
        if let Some(target) = constant.override_definition {
            return self.call_definition(target, arguments, environment, states);
        }
        if arguments.is_empty() {
            return self.constant(index, states);
        }
        if constant.value.is_some() {
            return Err(self.located("Attempted to apply a value as an operator.", node));
        }
        Err(EvaluationError::evaluation(format!(
            "The constant parameter {} is not assigned a value by the configuration file.",
            constant.name
        )))
    }

    pub(crate) fn call_definition(
        &mut self,
        index: usize,
        arguments: &'program [Argument],
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let index = self.program.resolve_definition_index(index);
        let program = self.program;
        let definition = &program.definitions[index];
        match &definition.body {
            DefinitionBody::BuiltIn(built_in) => {
                let values = self.argument_values(arguments, environment, states)?;
                built_in::apply(*built_in, &values, self)
            }
            DefinitionBody::Expression(body) => {
                if arguments.is_empty() {
                    if definition.constant {
                        if let Some(value) = self.definition_values.get(&index) {
                            return Ok(value.clone());
                        }
                        let value = self.evaluate(body, &None, states)?;
                        self.definition_values.insert(index, value.clone());
                        return Ok(value);
                    }
                    return self.evaluate(body, &None, states);
                }
                let bound = Self::bind_arguments(arguments, environment, &None)?;
                self.evaluate(body, &bound, states)
            }
            DefinitionBody::Function { .. } => self.defined_function(index, states),
            DefinitionBody::Unsupported(message) => {
                Err(EvaluationError::unsupported(message.clone()))
            }
        }
    }

    fn argument_values(
        &mut self,
        arguments: &'program [Argument],
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Result<Vec<Value>, EvaluationError> {
        let mut values = Vec::with_capacity(arguments.len());
        for argument in arguments {
            match argument {
                Argument::Value(node) => values.push(self.evaluate(node, environment, states)?),
                Argument::Operator(_) => {
                    return Err(EvaluationError::evaluation(
                        "An operator was given where TLC computes a value.".to_owned(),
                    ));
                }
            }
        }
        Ok(values)
    }

    pub(crate) fn bind_arguments(
        arguments: &'program [Argument],
        caller: &Environment<'program>,
        base: &Environment<'program>,
    ) -> Result<Environment<'program>, EvaluationError> {
        let mut bound = base.clone();
        for argument in arguments {
            let binding = match argument {
                Argument::Value(node) => Binding::Lazy(Rc::new(Lazy {
                    node,
                    environment: caller.clone(),
                    value: OnceCell::new(),
                })),
                Argument::Operator(reference) => Self::operator_binding(reference, caller)?,
            };
            bound = Some(bind(&bound, binding));
        }
        Ok(bound)
    }

    fn operator_binding(
        reference: &'program OperatorReference,
        caller: &Environment<'program>,
    ) -> Result<Binding<'program>, EvaluationError> {
        let binding = match reference {
            OperatorReference::Callee(Callee::Definition(index)) => Binding::Definition(*index),
            OperatorReference::Callee(Callee::Constant(index)) => Binding::Constant(*index),
            OperatorReference::Callee(Callee::BuiltIn(built_in)) => Binding::BuiltIn(*built_in),
            OperatorReference::Callee(Callee::Local(depth)) => {
                frame(caller, *depth)?.binding.clone()
            }
            OperatorReference::Lambda(body) => Binding::Operator(Rc::new(Closure {
                body,
                environment: caller.clone(),
            })),
        };
        Ok(binding)
    }

    pub(crate) fn call_built_in(
        &mut self,
        built_in: BuiltIn,
        arguments: &'program [Argument],
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        let values = self.argument_values(arguments, environment, states)?;
        match (built_in, values.as_slice()) {
            (BuiltIn::Not, [operand]) if !matches!(operand, Value::Boolean(_)) => {
                Err(self.located(
                    &format!(
                        "Attempted to apply the operator ~ to a non-boolean\n({})",
                        kind_string(operand)
                    ),
                    node,
                ))
            }
            (BuiltIn::Equivalent, [left, right])
                if !matches!(left, Value::Boolean(_)) || !matches!(right, Value::Boolean(_)) =>
            {
                Err(self.located(
                    "Attempted to evaluate an expression of form P <=> Q when P or Q was not a boolean.",
                    node,
                ))
            }
            (BuiltIn::Domain, [function]) if !is_function(function) => Err(self.located(
                &format!(
                    "Attempted to apply the operator DOMAIN to a non-function\n({})",
                    kind_string(function)
                ),
                node,
            )),
            _ => built_in::apply(built_in, &values, self),
        }
    }

    pub(crate) fn boolean(
        &mut self,
        node: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Result<Result<bool, Value>, EvaluationError> {
        match self.evaluate(node, environment, states)? {
            Value::Boolean(holds) => Ok(Ok(holds)),
            other => Ok(Err(other)),
        }
    }

    pub(crate) fn connective(
        &self,
        form: &str,
        side: &str,
        value: &Value,
        node: &Node,
    ) -> EvaluationError {
        self.located(
            &format!(
                "Attempted to evaluate an expression of form {form} when {side} was\n{}.",
                kind_string(value)
            ),
            node,
        )
    }

    fn and(
        &mut self,
        left: &'program Node,
        right: &'program Node,
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        match self.boolean(left, environment, states)? {
            Err(value) => Err(self.connective("P /\\ Q", "P", &value, node)),
            Ok(false) => Ok(Value::Boolean(false)),
            Ok(true) => match self.boolean(right, environment, states)? {
                Err(value) => Err(self.connective("P /\\ Q", "Q", &value, node)),
                Ok(holds) => Ok(Value::Boolean(holds)),
            },
        }
    }

    fn or(
        &mut self,
        left: &'program Node,
        right: &'program Node,
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        match self.boolean(left, environment, states)? {
            Err(value) => Err(self.connective("P \\/ Q", "P", &value, node)),
            Ok(true) => Ok(Value::Boolean(true)),
            Ok(false) => match self.boolean(right, environment, states)? {
                Err(value) => Err(self.connective("P \\/ Q", "Q", &value, node)),
                Ok(holds) => Ok(Value::Boolean(holds)),
            },
        }
    }

    fn implies(
        &mut self,
        left: &'program Node,
        right: &'program Node,
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        match self.boolean(left, environment, states)? {
            Err(value) => Err(self.connective("P => Q", "P", &value, node)),
            Ok(false) => Ok(Value::Boolean(true)),
            Ok(true) => match self.boolean(right, environment, states)? {
                Err(value) => Err(self.connective("P => Q", "Q", &value, node)),
                Ok(holds) => Ok(Value::Boolean(holds)),
            },
        }
    }

    fn list(
        &mut self,
        items: &'program [Node],
        junction: Junction,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let form = if junction == Junction::Conjunction {
            "conjunction"
        } else {
            "disjunction"
        };
        for item in items {
            match self.boolean(item, environment, states)? {
                Err(value) => {
                    return Err(self.located(
                        &format!(
                            "A non-boolean expression ({}) was used as a formula in a {form}.",
                            kind_string(&value)
                        ),
                        item,
                    ));
                }
                Ok(holds) => {
                    if holds != junction.empty_value() {
                        return Ok(Value::Boolean(holds));
                    }
                }
            }
        }
        Ok(Value::Boolean(junction.empty_value()))
    }

    fn if_then_else(
        &mut self,
        condition: &'program Node,
        then: &'program Node,
        otherwise: &'program Node,
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        match self.boolean(condition, environment, states)? {
            Err(value) => Err(self.located(
                &format!(
                    "A non-boolean expression ({}) was used as the condition of an IF.",
                    kind_string(&value)
                ),
                node,
            )),
            Ok(true) => self.evaluate(then, environment, states),
            Ok(false) => self.evaluate(otherwise, environment, states),
        }
    }

    fn case(
        &mut self,
        arms: &'program [(Node, Node)],
        other: Option<&'program Node>,
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        for (condition, value) in arms {
            match self.boolean(condition, environment, states)? {
                Err(found) => {
                    return Err(EvaluationError::evaluation(format!(
                        "A non-boolean expression ({}) was used as a condition of a CASE. {}",
                        kind_string(&found),
                        self.location(condition)
                    )));
                }
                Ok(true) => return self.evaluate(value, environment, states),
                Ok(false) => {}
            }
        }
        match other {
            Some(other) => self.evaluate(other, environment, states),
            None => Err(self.located(
                "Attempted to evaluate a CASE with no conditions true.",
                node,
            )),
        }
    }

    pub(crate) fn let_environment(
        definitions: &'program [crate::program::LetDefinition],
        environment: &Environment<'program>,
    ) -> Environment<'program> {
        let mut inner = environment.clone();
        for definition in definitions {
            let binding = match &definition.body {
                LetBody::Expression(expression) => Binding::Operator(Rc::new(Closure {
                    body: expression,
                    environment: inner.clone(),
                })),
                LetBody::Function { bounds, body } => Binding::Function { bounds, body },
            };
            inner = Some(bind(&inner, binding));
        }
        inner
    }

    fn let_in(
        &mut self,
        definitions: &'program [crate::program::LetDefinition],
        body: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let inner = Self::let_environment(definitions, environment);
        self.evaluate(body, &inner, states)
    }

    /// The sets of some bounds, evaluated where the bounds are written.
    pub(crate) fn slots(
        &mut self,
        bounds: &'program [BoundNode],
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Result<Vec<Slot>, EvaluationError> {
        let mut slots = Vec::new();
        for bound in bounds {
            let set = self.evaluate(&bound.set, environment, states)?;
            let elements = sets::elements(&set)?;
            if bound.tuple {
                slots.push(Slot {
                    elements,
                    parts: Some(bound.names),
                });
                continue;
            }
            for _ in 0..bound.names {
                slots.push(Slot {
                    elements: elements.clone(),
                    parts: None,
                });
            }
        }
        Ok(slots)
    }

    /// The environment with one choice of an element for each slot bound.
    pub(crate) fn bind_choice(
        slots: &[Slot],
        choice: &[Value],
        environment: &Environment<'program>,
    ) -> Result<Environment<'program>, EvaluationError> {
        let mut bound = environment.clone();
        for (slot, element) in slots.iter().zip(choice) {
            match slot.parts {
                None => bound = Some(bind(&bound, Binding::Value(element.clone()))),
                Some(count) => {
                    let parts = element.as_tuple().filter(|parts| parts.len() == count);
                    let Some(parts) = parts else {
                        return Err(EvaluationError::evaluation(format!(
                            "Attempted to bind the value\n{}\nto a tuple of {count} names.",
                            shown(element)?
                        )));
                    };
                    for part in parts.iter() {
                        bound = Some(bind(&bound, Binding::Value(part.clone())));
                    }
                }
            }
        }
        Ok(bound)
    }

    /// Every choice of one element from each slot, the last slot changing fastest.
    pub(crate) fn choices(slots: &[Slot]) -> Vec<Vec<Value>> {
        let mut choices = vec![Vec::new()];
        for slot in slots {
            let mut grown = Vec::with_capacity(choices.len() * slot.elements.len());
            for choice in &choices {
                for element in &slot.elements {
                    let mut longer = choice.clone();
                    longer.push(element.clone());
                    grown.push(longer);
                }
            }
            choices = grown;
        }
        choices
    }

    fn quantified(
        &mut self,
        junction: Junction,
        bounds: &'program [BoundNode],
        body: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let slots = self.slots(bounds, environment, states)?;
        for choice in Self::choices(&slots) {
            let bound = Self::bind_choice(&slots, &choice, environment)?;
            match self.boolean(body, &bound, states)? {
                Err(_) => return Err(self.expected_boolean(body)),
                Ok(holds) => {
                    if holds != junction.empty_value() {
                        return Ok(Value::Boolean(holds));
                    }
                }
            }
        }
        Ok(Value::Boolean(junction.empty_value()))
    }

    fn choose(
        &mut self,
        bound: &'program BoundNode,
        body: &'program Node,
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        let set = self.evaluate(&bound.set, environment, states)?;
        let Some(listed) = set.enumerated()? else {
            return Err(self.located(
                "Attempted to compute the value of an expression of\nform CHOOSE x \\in S: P, but S was not enumerable.",
                node,
            ));
        };
        let slot = Slot {
            elements: listed.elements().to_vec(),
            parts: bound.tuple.then_some(bound.names),
        };
        let slots = [slot];
        for element in &slots[0].elements {
            let bound_environment =
                Self::bind_choice(&slots, std::slice::from_ref(element), environment)?;
            match self.boolean(body, &bound_environment, states)? {
                Err(_) => return Err(self.expected_boolean(body)),
                Ok(true) => return Ok(element.clone()),
                Ok(false) => {}
            }
        }
        Err(self.located(
            "Attempted to compute the value of an expression of form\nCHOOSE x \\in S: P, but no element of S satisfied P.",
            node,
        ))
    }

    fn filter(
        &mut self,
        bound: &'program BoundNode,
        body: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let set = self.evaluate(&bound.set, environment, states)?;
        let slots = [Slot {
            elements: sets::elements(&set)?,
            parts: bound.tuple.then_some(bound.names),
        }];
        let mut kept = Vec::new();
        for element in &slots[0].elements {
            let bound_environment =
                Self::bind_choice(&slots, std::slice::from_ref(element), environment)?;
            match self.boolean(body, &bound_environment, states)? {
                Err(value) => {
                    return Err(self.located(
                        &format!(
                            "Attempted to evaluate an expression of form {{x \\in S : P(x)}} when P was {}.",
                            kind_string(&value)
                        ),
                        body,
                    ));
                }
                Ok(true) => kept.push(element.clone()),
                Ok(false) => {}
            }
        }
        Ok(Value::Set(Rc::new(SetValue::new(kept))))
    }

    fn image(
        &mut self,
        body: &'program Node,
        bounds: &'program [BoundNode],
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let slots = self.slots(bounds, environment, states)?;
        let mut values = Vec::new();
        for choice in Self::choices(&slots) {
            let bound = Self::bind_choice(&slots, &choice, environment)?;
            values.push(self.evaluate(body, &bound, states)?);
        }
        Ok(Value::Set(Rc::new(SetValue::new(values))))
    }

    /// `[x \in S |-> e]` with every value computed, as TLC turns a function over finite sets
    /// into a table.
    fn function(
        &mut self,
        bounds: &'program [BoundNode],
        body: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let slots = self.slots(bounds, environment, states)?;
        let interval = match (bounds, slots.as_slice()) {
            ([bound], [_]) => match self.evaluate(&bound.set, environment, states)? {
                Value::Interval(interval) if !bound.tuple => Some(interval),
                _ => None,
            },
            _ => None,
        };
        let single = slots.len() == 1;
        let mut domain = Vec::new();
        let mut values = Vec::new();
        for choice in Self::choices(&slots) {
            let bound = Self::bind_choice(&slots, &choice, environment)?;
            values.push(self.evaluate(body, &bound, states)?);
            let key = if single {
                choice[0].clone()
            } else {
                Value::Tuple(choice.into())
            };
            domain.push(key);
        }
        let function = match interval {
            Some(interval) => FunctionValue::over_interval(interval, values),
            None => FunctionValue::over_listed(domain, values),
        };
        Ok(Value::Function(Rc::new(function)))
    }

    /// Applies `[x \in S |-> e]` to one argument without computing the rest; recursion needs
    /// this.
    fn apply_definition(
        &mut self,
        bounds: &'program [BoundNode],
        body: &'program Node,
        environment: &Environment<'program>,
        argument: &Value,
        states: States<'_>,
    ) -> Evaluated {
        let mut domain_sets = Vec::new();
        for bound in bounds {
            let set = self.evaluate(&bound.set, environment, states)?;
            let names = if bound.tuple { 1 } else { bound.names };
            for _ in 0..names {
                domain_sets.push((set.clone(), bound.tuple.then_some(bound.names)));
            }
        }
        let parts: Vec<Value> = if domain_sets.len() == 1 {
            vec![argument.clone()]
        } else {
            match argument.as_tuple() {
                Some(parts) if parts.len() == domain_sets.len() => parts.to_vec(),
                _ => {
                    return Err(EvaluationError::evaluation(format!(
                        "In applying a function, the argument list is:\n{}\nwhich does not match its formal parameter.",
                        shown(argument)?
                    )));
                }
            }
        };
        let mut slots = Vec::with_capacity(parts.len());
        for ((set, tuple), part) in domain_sets.iter().zip(&parts) {
            if !sets::member(part, set)? {
                return Err(EvaluationError::evaluation(format!(
                    "In applying a function, the argument is:\n{}\nwhich is not in its domain.",
                    shown(part)?
                )));
            }
            slots.push(Slot {
                elements: Vec::new(),
                parts: *tuple,
            });
        }
        let bound = Self::bind_choice(&slots, &parts, environment)?;
        self.evaluate(body, &bound, states)
    }

    fn apply(
        &mut self,
        function: &'program Node,
        arguments: &'program [Node],
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        let values = self.evaluate_all(arguments, environment, states)?;
        let argument = if values.len() == 1 {
            values[0].clone()
        } else {
            Value::Tuple(values.clone().into())
        };
        let program = self.program;
        match &function.kind {
            NodeKind::DefinedFunction(index) => {
                let resolved = program.resolve_definition_index(*index);
                if let DefinitionBody::Function { bounds, body } =
                    &program.definitions[resolved].body
                {
                    return self.apply_definition(bounds, body, &None, &argument, states);
                }
            }
            NodeKind::Constant(index) => {
                if let Some(target) = program.constants[*index].override_definition {
                    let resolved = program.resolve_definition_index(target);
                    if let DefinitionBody::Function { bounds, body } =
                        &program.definitions[resolved].body
                    {
                        return self.apply_definition(bounds, body, &None, &argument, states);
                    }
                }
            }
            NodeKind::Function { bounds, body } => {
                return self.apply_definition(bounds, body, environment, &argument, states);
            }
            NodeKind::Local(depth) => {
                let found = Rc::clone(frame(environment, *depth)?);
                if let Binding::Function { bounds, body } = &found.binding {
                    let own = Some(Rc::clone(&found));
                    return self.apply_definition(bounds, body, &own, &argument, states);
                }
                if let Binding::Definition(index) = &found.binding {
                    let resolved = program.resolve_definition_index(*index);
                    if let DefinitionBody::Function { bounds, body } =
                        &program.definitions[resolved].body
                    {
                        return self.apply_definition(bounds, body, &None, &argument, states);
                    }
                }
            }
            _ => {}
        }
        let function_value = self.evaluate(function, environment, states)?;
        self.apply_value(&function_value, &values, &argument, node)
    }

    fn apply_value(
        &self,
        function: &Value,
        values: &[Value],
        argument: &Value,
        node: &Node,
    ) -> Evaluated {
        match function {
            Value::Tuple(_) | Value::Record(_) if values.len() != 1 => Err(self.located(
                "Attempted to evaluate an expression of form f[e1, ... , eN]\nwith f a tuple or record and N > 1.",
                node,
            )),
            Value::Tuple(elements) => {
                let Value::Integer(index) = argument else {
                    return Err(EvaluationError::evaluation(format!(
                        "Attempted to access tuple at a non integral index: {}",
                        shown(argument)?
                    )));
                };
                let position = usize::try_from(*index).ok().filter(|position| (1..=elements.len()).contains(position));
                match position {
                    Some(position) => Ok(elements[position - 1].clone()),
                    None => Err(EvaluationError::evaluation(format!(
                        "Attempted to access index {index} of tuple\n{}\nwhich is out of bounds.",
                        shown(function)?
                    ))),
                }
            }
            Value::Record(record) => {
                let Value::String(name) = argument else {
                    return Err(EvaluationError::evaluation(format!(
                        "Attempted to access record by a non-string argument: {}",
                        shown(argument)?
                    )));
                };
                match record_field(record, name) {
                    Some(value) => Ok(value),
                    None => Err(EvaluationError::evaluation(format!(
                        "Attempted to access nonexistent field '{}' of record\n{}",
                        name.content(),
                        shown(function)?
                    ))),
                }
            }
            Value::Function(table) => match select(table, argument)? {
                Some(value) => Ok(value),
                None => Err(EvaluationError::evaluation(format!(
                    "Attempted to apply function:\n{}\nto argument {}, which is not in the domain of the function.",
                    shown(function)?,
                    shown(argument)?
                ))),
            },
            _ => Err(self.located(
                &format!(
                    "A non-function ({}) was applied as a function.",
                    kind_string(function)
                ),
                node,
            )),
        }
    }

    fn field(
        &mut self,
        record: &'program Node,
        name: &Text,
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        let value = self.evaluate(record, environment, states)?;
        let quoted = Value::String(name.clone());
        if let Value::Record(fields) = &value {
            return record_field(fields, name).ok_or_else(|| {
                let message = format!(
                    "Attempted to select nonexistent field {} from the record\n{}",
                    shown(&quoted).unwrap_or_default(),
                    shown(&value).unwrap_or_default()
                );
                self.located(&message, node)
            });
        }
        match value.as_function()? {
            Some(function) => match select(&function, &quoted)? {
                Some(found) => Ok(found),
                None => Err(EvaluationError::evaluation(format!(
                    "Attempted to apply function:\n{}\nto argument {}, which is not in the domain of the function.",
                    shown(&value)?,
                    shown(&quoted)?
                ))),
            },
            None => Err(self.located(
                &format!(
                    "Attempted to select field {} from a non-record value {}",
                    shown(&quoted)?,
                    shown(&value)?
                ),
                node,
            )),
        }
    }

    fn records(
        &mut self,
        fields: &'program [(Text, Node)],
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let mut names = Vec::with_capacity(fields.len());
        let mut sets = Vec::with_capacity(fields.len());
        for (name, set) in fields {
            names.push(name.clone());
            sets.push(self.evaluate(set, environment, states)?);
        }
        Ok(Value::Lazy(Rc::new(LazySet::records(names, sets))))
    }

    fn except(
        &mut self,
        function: &'program Node,
        changes: &'program [ChangeNode],
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let mut result = self.evaluate(function, environment, states)?;
        for change in changes {
            let mut path = Vec::with_capacity(change.path.len());
            for selector in &change.path {
                let key = match selector {
                    SelectorNode::Field(name) => Value::String(name.clone()),
                    SelectorNode::Index(indices) => {
                        let values = self.evaluate_all(indices, environment, states)?;
                        if values.len() == 1 {
                            values[0].clone()
                        } else {
                            Value::Tuple(values.into())
                        }
                    }
                };
                path.push(key);
            }
            let Some(old) = select_path(&result, &path)? else {
                continue;
            };
            let with_old = Some(bind(environment, Binding::Value(old)));
            let replacement = self.evaluate(&change.value, &with_old, states)?;
            result = replace_path(&result, &path, replacement)?;
        }
        Ok(result)
    }
}

fn is_function(value: &Value) -> bool {
    matches!(
        value,
        Value::Tuple(_) | Value::Record(_) | Value::Function(_)
    )
}

fn record_field(record: &RecordValue, name: &Text) -> Option<Value> {
    record
        .names()
        .iter()
        .position(|known| known == name)
        .map(|position| record.values()[position].clone())
}

/// The value a function gives `argument`: by position in an interval domain, else by binary
/// search.
fn select(
    function: &Rc<FunctionValue>,
    argument: &Value,
) -> Result<Option<Value>, EvaluationError> {
    if let FunctionDomain::Interval(interval) = function.domain() {
        let Value::Integer(index) = argument else {
            return Err(EvaluationError::evaluation(format!(
                "Attempted to apply function with integer domain to the non-integer argument {}",
                shown(argument)?
            )));
        };
        if *index < interval.low || *index > interval.high {
            return Ok(None);
        }
        let offset =
            usize::try_from(i64::from(*index) - i64::from(interval.low)).unwrap_or(usize::MAX);
        return Ok(function.values().get(offset).cloned());
    }
    let normalized = function.normalized()?;
    let domain = built_in::function_domain_values(&normalized);
    let mut low = 0;
    let mut high = domain.len();
    while low < high {
        let middle = low + (high - low) / 2;
        match argument.compare(&domain[middle])? {
            std::cmp::Ordering::Less => high = middle,
            std::cmp::Ordering::Greater => low = middle + 1,
            std::cmp::Ordering::Equal => return Ok(Some(normalized.values()[middle].clone())),
        }
    }
    Ok(None)
}

fn select_one(value: &Value, key: &Value) -> Result<Option<Value>, EvaluationError> {
    let selected = match value {
        Value::Tuple(elements) => match key {
            Value::Integer(index) => usize::try_from(*index)
                .ok()
                .filter(|position| (1..=elements.len()).contains(position))
                .map(|position| elements[position - 1].clone()),
            _ => None,
        },
        Value::Record(record) => match key {
            Value::String(name) => record_field(record, name),
            _ => None,
        },
        Value::Function(function) => select(function, key)?,
        _ => None,
    };
    Ok(selected)
}

fn select_path(value: &Value, path: &[Value]) -> Result<Option<Value>, EvaluationError> {
    let mut current = value.clone();
    for key in path {
        match select_one(&current, key)? {
            Some(next) => current = next,
            None => return Ok(None),
        }
    }
    Ok(Some(current))
}

fn replace_path(value: &Value, path: &[Value], replacement: Value) -> Evaluated {
    let Some((key, rest)) = path.split_first() else {
        return Ok(replacement);
    };
    let Some(inner) = select_one(value, key)? else {
        return Ok(value.clone());
    };
    let changed = replace_path(&inner, rest, replacement)?;
    let replaced = match value {
        Value::Tuple(elements) => {
            let mut copied = elements.to_vec();
            let position = match key {
                Value::Integer(index) => usize::try_from(*index - 1).ok(),
                _ => None,
            };
            if let Some(position) = position {
                copied[position] = changed;
            }
            Value::Tuple(copied.into())
        }
        Value::Record(record) => {
            let mut values = record.values().to_vec();
            let position = record
                .names()
                .iter()
                .position(|name| matches!(key, Value::String(text) if text == name));
            if let Some(position) = position {
                values[position] = changed;
            }
            Value::Record(Rc::new(RecordValue::new(record.names().to_vec(), values)))
        }
        Value::Function(function) => replace_in_function(function, key, changed)?,
        other => other.clone(),
    };
    Ok(replaced)
}

fn replace_in_function(function: &FunctionValue, key: &Value, changed: Value) -> Evaluated {
    let mut values = function.values().to_vec();
    if let FunctionDomain::Interval(interval) = function.domain() {
        let position = match key {
            Value::Integer(index) => {
                usize::try_from(i64::from(*index) - i64::from(interval.low)).ok()
            }
            _ => None,
        };
        if let Some(position) = position {
            values[position] = changed;
        }
        let rebuilt = FunctionValue::over_interval(*interval, values);
        return Ok(Value::Function(Rc::new(rebuilt)));
    }
    let domain = built_in::function_domain_values(function);
    for (position, known) in domain.iter().enumerate() {
        if known.equals(key)? {
            values[position] = changed;
            break;
        }
    }
    let rebuilt = FunctionValue::over_listed(domain, values);
    Ok(Value::Function(Rc::new(rebuilt)))
}
