use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;

use earnest_tla_values::{
    FunctionDomain, FunctionValue, InternTable, RecordValue, SetValue, Text, Value,
};

use crate::built_in::{self, BuiltIn, Surroundings};
use crate::error::EvaluationError;
use crate::program::{
    Argument, BoundNode, Callee, ChangeNode, DefinitionBody, Junction, LetBody, Node, NodeKind,
    OperatorReference, Program, SelectorNode,
};
use crate::sets;

type Evaluated = Result<Value, EvaluationError>;

/// The names bound around an expression, innermost first.
type Environment<'program> = Option<Rc<Frame<'program>>>;

struct Frame<'program> {
    binding: Binding<'program>,
    parent: Environment<'program>,
}

#[derive(Clone)]
enum Binding<'program> {
    Value(Value),
    Lazy(Rc<Lazy<'program>>),
    Operator(Rc<Closure<'program>>),
    Definition(usize),
    BuiltIn(BuiltIn),
    Function {
        bounds: &'program [BoundNode],
        body: &'program Node,
    },
}

/// An argument of a defined operator, evaluated the first time the operator's body uses it, as
/// TLC evaluates it.
struct Lazy<'program> {
    node: &'program Node,
    environment: Environment<'program>,
    value: OnceCell<Value>,
}

/// A LAMBDA, or an operator a LET defines, with the names bound where it was written.
struct Closure<'program> {
    body: &'program Node,
    environment: Environment<'program>,
}

fn bind<'program>(
    environment: &Environment<'program>,
    binding: Binding<'program>,
) -> Rc<Frame<'program>> {
    Rc::new(Frame {
        binding,
        parent: environment.clone(),
    })
}

fn frame<'environment, 'program>(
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

/// One place a bound name takes its values from: a name of `x, y \in S`, or the whole of
/// `<<x, y>> \in S`, which splits each element into its parts.
struct Slot {
    elements: Vec<Value>,
    parts: Option<usize>,
}

/// Evaluates the nodes of a program as TLC evaluates the expressions they come from.
pub(crate) struct Evaluator<'program> {
    program: &'program Program,
    table: &'program mut InternTable,
    printed: Vec<String>,
    definition_values: HashMap<usize, Value>,
}

impl Surroundings for Evaluator<'_> {
    fn print(&mut self, line: String) {
        self.printed.push(line);
    }

    fn intern(&mut self, content: &str) -> Value {
        Value::String(self.table.intern(content))
    }
}

/// The text TLC gives a value's kind in its messages.
fn kind_string(value: &Value) -> &'static str {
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
        _ => "a special set constant",
    }
}

fn shown(value: &Value) -> Result<String, EvaluationError> {
    Ok(value.print()?)
}

impl<'program> Evaluator<'program> {
    pub(crate) fn new(program: &'program Program, table: &'program mut InternTable) -> Self {
        Self {
            program,
            table,
            printed: Vec::new(),
            definition_values: HashMap::new(),
        }
    }

    /// The lines `Print` and `PrintT` printed so far, taken out.
    pub(crate) fn take_printed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.printed)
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

    fn located(&self, message: &str, node: &Node) -> EvaluationError {
        EvaluationError::evaluation(format!("{message}\n{}", self.location(node)))
    }

    fn expected_boolean(&self, node: &Node) -> EvaluationError {
        EvaluationError::evaluation(format!(
            "TLC expected a boolean value, but did not find one. {}",
            self.location(node)
        ))
    }

    /// Evaluates an assumption, which TLC requires to be `TRUE` or `FALSE`.
    pub(crate) fn assumption(&mut self, node: &'program Node) -> Result<bool, EvaluationError> {
        match self.evaluate(node, &None)? {
            Value::Boolean(holds) => Ok(holds),
            _ => Err(self.expected_boolean(node)),
        }
    }

    fn evaluate(&mut self, node: &'program Node, environment: &Environment<'program>) -> Evaluated {
        match &node.kind {
            NodeKind::Literal(value) => Ok(value.clone()),
            NodeKind::Number { value, .. } => Ok(Value::Integer(*value)),
            NodeKind::Local(depth) => self.local(*depth, environment),
            NodeKind::Constant(index) => self.constant(*index),
            NodeKind::Call { callee, arguments } => self.call(callee, arguments, environment, node),
            NodeKind::DefinedFunction(index) => self.defined_function(*index),
            NodeKind::And(left, right) => self.and(left, right, environment, node),
            NodeKind::Or(left, right) => self.or(left, right, environment, node),
            NodeKind::Implies(left, right) => self.implies(left, right, environment, node),
            NodeKind::ConjunctionList(items) => {
                self.list(items, Junction::Conjunction, environment)
            }
            NodeKind::DisjunctionList(items) => {
                self.list(items, Junction::Disjunction, environment)
            }
            NodeKind::If {
                condition,
                then,
                otherwise,
            } => self.if_then_else(condition, then, otherwise, environment, node),
            NodeKind::Case { arms, other } => self.case(arms, other.as_deref(), environment, node),
            NodeKind::Let { definitions, body } => self.let_in(definitions, body, environment),
            NodeKind::Quantified {
                junction,
                bounds,
                body,
            } => self.quantified(*junction, bounds, body, environment),
            NodeKind::Choose { bound, body } => self.choose(bound, body, environment, node),
            _ => self.evaluate_structure(node, environment),
        }
    }

    fn evaluate_structure(
        &mut self,
        node: &'program Node,
        environment: &Environment<'program>,
    ) -> Evaluated {
        match &node.kind {
            NodeKind::SetOf(items) => {
                let elements = self.evaluate_all(items, environment)?;
                Ok(Value::Set(Rc::new(SetValue::new(elements))))
            }
            NodeKind::Filter { bound, body } => self.filter(bound, body, environment),
            NodeKind::Image { body, bounds } => self.image(body, bounds, environment),
            NodeKind::Function { bounds, body } => self.function(bounds, body, environment),
            NodeKind::Functions(domain, range) => {
                let domain = self.evaluate(domain, environment)?;
                let range = self.evaluate(range, environment)?;
                functions(&domain, &range)
            }
            NodeKind::Record(fields) => {
                let mut names = Vec::with_capacity(fields.len());
                let mut values = Vec::with_capacity(fields.len());
                for (name, value) in fields {
                    names.push(name.clone());
                    values.push(self.evaluate(value, environment)?);
                }
                Ok(Value::Record(Rc::new(RecordValue::new(names, values))))
            }
            NodeKind::Records(fields) => self.records(fields, environment),
            NodeKind::Except { function, changes } => self.except(function, changes, environment),
            NodeKind::Tuple(items) => {
                let elements = self.evaluate_all(items, environment)?;
                Ok(Value::Tuple(elements.into()))
            }
            NodeKind::Apply {
                function,
                arguments,
            } => self.apply(function, arguments, environment, node),
            NodeKind::Field(record, name) => self.field(record, name, environment, node),
            NodeKind::Product(items) => {
                let sets = self.evaluate_all(items, environment)?;
                product(&sets)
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
    ) -> Result<Vec<Value>, EvaluationError> {
        let mut values = Vec::with_capacity(nodes.len());
        for node in nodes {
            values.push(self.evaluate(node, environment)?);
        }
        Ok(values)
    }

    fn local(&mut self, depth: usize, environment: &Environment<'program>) -> Evaluated {
        let found = Rc::clone(frame(environment, depth)?);
        match &found.binding {
            Binding::Value(value) => Ok(value.clone()),
            Binding::Lazy(lazy) => self.force(lazy),
            Binding::Operator(closure) => self.evaluate(closure.body, &closure.environment),
            Binding::Definition(index) => self.call_definition(*index, &[], environment),
            Binding::BuiltIn(built_in) => built_in::apply(*built_in, &[], self),
            Binding::Function { bounds, body } => {
                let own = Some(Rc::clone(&found));
                self.function(bounds, body, &own)
            }
        }
    }

    fn force(&mut self, lazy: &Lazy<'program>) -> Evaluated {
        if let Some(value) = lazy.value.get() {
            return Ok(value.clone());
        }
        let value = self.evaluate(lazy.node, &lazy.environment)?;
        let _ = lazy.value.set(value.clone());
        Ok(value)
    }

    fn constant(&self, index: usize) -> Evaluated {
        let constant = &self.program.constants[index];
        constant.value.clone().ok_or_else(|| {
            EvaluationError::evaluation(format!(
                "The constant parameter {} is not assigned a value by the configuration file.",
                constant.name
            ))
        })
    }

    fn defined_function(&mut self, index: usize) -> Evaluated {
        if let Some(value) = self.definition_values.get(&index) {
            return Ok(value.clone());
        }
        let program = self.program;
        let DefinitionBody::Function { bounds, body } = &program.definitions[index].body else {
            return Err(EvaluationError::evaluation(
                "A function definition has no function.".to_owned(),
            ));
        };
        let value = self.function(bounds, body, &None)?;
        self.definition_values.insert(index, value.clone());
        Ok(value)
    }

    fn call(
        &mut self,
        callee: &Callee,
        arguments: &'program [Argument],
        environment: &Environment<'program>,
        node: &'program Node,
    ) -> Evaluated {
        match callee {
            Callee::BuiltIn(built_in) => {
                self.call_built_in(*built_in, arguments, environment, node)
            }
            Callee::Definition(index) => self.call_definition(*index, arguments, environment),
            Callee::Local(depth) => {
                let found = Rc::clone(frame(environment, *depth)?);
                match &found.binding {
                    Binding::Operator(closure) => {
                        let bound =
                            Self::bind_arguments(arguments, environment, &closure.environment)?;
                        self.evaluate(closure.body, &bound)
                    }
                    Binding::Definition(index) => {
                        self.call_definition(*index, arguments, environment)
                    }
                    Binding::BuiltIn(built_in) => {
                        self.call_built_in(*built_in, arguments, environment, node)
                    }
                    _ => Err(self.located("Attempted to apply a value as an operator.", node)),
                }
            }
        }
    }

    fn call_definition(
        &mut self,
        index: usize,
        arguments: &'program [Argument],
        environment: &Environment<'program>,
    ) -> Evaluated {
        let program = self.program;
        let definition = &program.definitions[index];
        match &definition.body {
            DefinitionBody::BuiltIn(built_in) => {
                let values = self.argument_values(arguments, environment)?;
                built_in::apply(*built_in, &values, self)
            }
            DefinitionBody::Expression(body) => {
                if arguments.is_empty() {
                    if let Some(value) = self.definition_values.get(&index) {
                        return Ok(value.clone());
                    }
                    let value = self.evaluate(body, &None)?;
                    self.definition_values.insert(index, value.clone());
                    return Ok(value);
                }
                let bound = Self::bind_arguments(arguments, environment, &None)?;
                self.evaluate(body, &bound)
            }
            DefinitionBody::Function { .. } => self.defined_function(index),
            DefinitionBody::Unsupported(message) => {
                Err(EvaluationError::unsupported(message.clone()))
            }
        }
    }

    fn argument_values(
        &mut self,
        arguments: &'program [Argument],
        environment: &Environment<'program>,
    ) -> Result<Vec<Value>, EvaluationError> {
        let mut values = Vec::with_capacity(arguments.len());
        for argument in arguments {
            match argument {
                Argument::Value(node) => values.push(self.evaluate(node, environment)?),
                Argument::Operator(_) => {
                    return Err(EvaluationError::evaluation(
                        "An operator was given where TLC computes a value.".to_owned(),
                    ));
                }
            }
        }
        Ok(values)
    }

    fn bind_arguments(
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

    fn call_built_in(
        &mut self,
        built_in: BuiltIn,
        arguments: &'program [Argument],
        environment: &Environment<'program>,
        node: &'program Node,
    ) -> Evaluated {
        let values = self.argument_values(arguments, environment)?;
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

    fn boolean(
        &mut self,
        node: &'program Node,
        environment: &Environment<'program>,
    ) -> Result<Result<bool, Value>, EvaluationError> {
        match self.evaluate(node, environment)? {
            Value::Boolean(holds) => Ok(Ok(holds)),
            other => Ok(Err(other)),
        }
    }

    fn connective(&self, form: &str, side: &str, value: &Value, node: &Node) -> EvaluationError {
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
    ) -> Evaluated {
        match self.boolean(left, environment)? {
            Err(value) => Err(self.connective("P /\\ Q", "P", &value, node)),
            Ok(false) => Ok(Value::Boolean(false)),
            Ok(true) => match self.boolean(right, environment)? {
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
    ) -> Evaluated {
        match self.boolean(left, environment)? {
            Err(value) => Err(self.connective("P \\/ Q", "P", &value, node)),
            Ok(true) => Ok(Value::Boolean(true)),
            Ok(false) => match self.boolean(right, environment)? {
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
    ) -> Evaluated {
        match self.boolean(left, environment)? {
            Err(value) => Err(self.connective("P => Q", "P", &value, node)),
            Ok(false) => Ok(Value::Boolean(true)),
            Ok(true) => match self.boolean(right, environment)? {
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
    ) -> Evaluated {
        let form = if junction == Junction::Conjunction {
            "conjunction"
        } else {
            "disjunction"
        };
        for item in items {
            match self.boolean(item, environment)? {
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
    ) -> Evaluated {
        match self.boolean(condition, environment)? {
            Err(value) => Err(self.located(
                &format!(
                    "A non-boolean expression ({}) was used as the condition of an IF.",
                    kind_string(&value)
                ),
                node,
            )),
            Ok(true) => self.evaluate(then, environment),
            Ok(false) => self.evaluate(otherwise, environment),
        }
    }

    fn case(
        &mut self,
        arms: &'program [(Node, Node)],
        other: Option<&'program Node>,
        environment: &Environment<'program>,
        node: &'program Node,
    ) -> Evaluated {
        for (condition, value) in arms {
            match self.boolean(condition, environment)? {
                Err(found) => {
                    return Err(EvaluationError::evaluation(format!(
                        "A non-boolean expression ({}) was used as a condition of a CASE. {}",
                        kind_string(&found),
                        self.location(condition)
                    )));
                }
                Ok(true) => return self.evaluate(value, environment),
                Ok(false) => {}
            }
        }
        match other {
            Some(other) => self.evaluate(other, environment),
            None => Err(self.located(
                "Attempted to evaluate a CASE with no conditions true.",
                node,
            )),
        }
    }

    fn let_in(
        &mut self,
        definitions: &'program [crate::program::LetDefinition],
        body: &'program Node,
        environment: &Environment<'program>,
    ) -> Evaluated {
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
        self.evaluate(body, &inner)
    }

    /// The sets of some bounds, evaluated where the bounds are written.
    fn slots(
        &mut self,
        bounds: &'program [BoundNode],
        environment: &Environment<'program>,
    ) -> Result<Vec<Slot>, EvaluationError> {
        let mut slots = Vec::new();
        for bound in bounds {
            let set = self.evaluate(&bound.set, environment)?;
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
    fn bind_choice(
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
    fn choices(slots: &[Slot]) -> Vec<Vec<Value>> {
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
    ) -> Evaluated {
        let slots = self.slots(bounds, environment)?;
        for choice in Self::choices(&slots) {
            let bound = Self::bind_choice(&slots, &choice, environment)?;
            match self.boolean(body, &bound)? {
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
    ) -> Evaluated {
        let set = self.evaluate(&bound.set, environment)?;
        if !matches!(set, Value::Set(_) | Value::Interval(_)) {
            return Err(self.located(
                "Attempted to compute the value of an expression of\nform CHOOSE x \\in S: P, but S was not enumerable.",
                node,
            ));
        }
        let slot = Slot {
            elements: sets::elements(&set)?,
            parts: bound.tuple.then_some(bound.names),
        };
        let slots = [slot];
        for element in &slots[0].elements {
            let bound_environment =
                Self::bind_choice(&slots, std::slice::from_ref(element), environment)?;
            match self.boolean(body, &bound_environment)? {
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
    ) -> Evaluated {
        let set = self.evaluate(&bound.set, environment)?;
        let slots = [Slot {
            elements: sets::elements(&set)?,
            parts: bound.tuple.then_some(bound.names),
        }];
        let mut kept = Vec::new();
        for element in &slots[0].elements {
            let bound_environment =
                Self::bind_choice(&slots, std::slice::from_ref(element), environment)?;
            match self.boolean(body, &bound_environment)? {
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
    ) -> Evaluated {
        let slots = self.slots(bounds, environment)?;
        let mut values = Vec::new();
        for choice in Self::choices(&slots) {
            let bound = Self::bind_choice(&slots, &choice, environment)?;
            values.push(self.evaluate(body, &bound)?);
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
    ) -> Evaluated {
        let slots = self.slots(bounds, environment)?;
        let interval = match (bounds, slots.as_slice()) {
            ([bound], [_]) => match self.evaluate(&bound.set, environment)? {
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
            values.push(self.evaluate(body, &bound)?);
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

    /// Applies `[x \in S |-> e]` to one argument without computing its other values, as TLC
    /// applies a function it keeps as its definition, which a recursive function needs.
    fn apply_definition(
        &mut self,
        bounds: &'program [BoundNode],
        body: &'program Node,
        environment: &Environment<'program>,
        argument: &Value,
    ) -> Evaluated {
        let mut domain_sets = Vec::new();
        for bound in bounds {
            let set = self.evaluate(&bound.set, environment)?;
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
        self.evaluate(body, &bound)
    }

    fn apply(
        &mut self,
        function: &'program Node,
        arguments: &'program [Node],
        environment: &Environment<'program>,
        node: &'program Node,
    ) -> Evaluated {
        let values = self.evaluate_all(arguments, environment)?;
        let argument = if values.len() == 1 {
            values[0].clone()
        } else {
            Value::Tuple(values.clone().into())
        };
        let program = self.program;
        match &function.kind {
            NodeKind::DefinedFunction(index) => {
                if let DefinitionBody::Function { bounds, body } = &program.definitions[*index].body
                {
                    return self.apply_definition(bounds, body, &None, &argument);
                }
            }
            NodeKind::Function { bounds, body } => {
                return self.apply_definition(bounds, body, environment, &argument);
            }
            NodeKind::Local(depth) => {
                let found = Rc::clone(frame(environment, *depth)?);
                if let Binding::Function { bounds, body } = &found.binding {
                    let own = Some(Rc::clone(&found));
                    return self.apply_definition(bounds, body, &own, &argument);
                }
            }
            _ => {}
        }
        let function_value = self.evaluate(function, environment)?;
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
    ) -> Evaluated {
        let value = self.evaluate(record, environment)?;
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
    ) -> Evaluated {
        let mut slots = Vec::with_capacity(fields.len());
        let mut names = Vec::with_capacity(fields.len());
        for (name, set) in fields {
            let set = self.evaluate(set, environment)?;
            slots.push(Slot {
                elements: sets::elements(&set)?,
                parts: None,
            });
            names.push(name.clone());
        }
        let mut records = Vec::new();
        for choice in Self::choices(&slots) {
            let record = RecordValue::new(names.clone(), choice);
            records.push(Value::Record(Rc::new(record)));
        }
        Ok(Value::Set(Rc::new(SetValue::new(records))))
    }

    fn except(
        &mut self,
        function: &'program Node,
        changes: &'program [ChangeNode],
        environment: &Environment<'program>,
    ) -> Evaluated {
        let mut result = self.evaluate(function, environment)?;
        for change in changes {
            let mut path = Vec::with_capacity(change.path.len());
            for selector in &change.path {
                let key = match selector {
                    SelectorNode::Field(name) => Value::String(name.clone()),
                    SelectorNode::Index(indices) => {
                        let values = self.evaluate_all(indices, environment)?;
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
            let replacement = self.evaluate(&change.value, &with_old)?;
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

/// The value a function gives an argument, found as TLC finds it: by position in an interval
/// domain, else by binary search in the normalized domain.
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

/// `[S -> T]`, with every function listed.
fn functions(domain: &Value, range: &Value) -> Evaluated {
    let keys = sets::elements(domain)?;
    let targets = sets::elements(range)?;
    let slots: Vec<Slot> = keys
        .iter()
        .map(|_| Slot {
            elements: targets.clone(),
            parts: None,
        })
        .collect();
    let mut listed = Vec::new();
    for choice in Evaluator::choices(&slots) {
        let function = FunctionValue::over_listed(keys.clone(), choice);
        listed.push(Value::Function(Rc::new(function)));
    }
    Ok(Value::Set(Rc::new(SetValue::new(listed))))
}

/// `S \X T`, with every tuple listed.
fn product(sets_given: &[Value]) -> Evaluated {
    let mut slots = Vec::with_capacity(sets_given.len());
    for set in sets_given {
        slots.push(Slot {
            elements: sets::elements(set)?,
            parts: None,
        });
    }
    let tuples = Evaluator::choices(&slots)
        .into_iter()
        .map(|choice| Value::Tuple(choice.into()))
        .collect();
    Ok(Value::Set(Rc::new(SetValue::new(tuples))))
}
