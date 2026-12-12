use super::super::{DefinitionBody, IncomingAction, SpecificationEvaluator};
use super::EvaluationFailure;
use super::statistics::integer;
use earnest_tla_syntax::{
    Config, Defined, Expression, ExpressionKind, Module, Place, Specification, Unit,
};
use earnest_tla_values::{InternTable, RecordValue, SetValue, Value};
use std::rc::Rc;

fn record(table: &mut InternTable, fields: Vec<(&str, Value)>) -> Value {
    let (names, values) = fields
        .into_iter()
        .map(|(key, value)| (table.intern(key), value))
        .unzip();
    Value::Record(Rc::new(RecordValue::new(names, values)))
}

fn location(
    table: &mut InternTable,
    module: &str,
    start: Place,
    end: Place,
) -> Result<Value, EvaluationFailure> {
    let module = Value::String(table.intern(module));
    Ok(record(
        table,
        vec![
            ("beginLine", integer(start.line)?),
            ("beginColumn", integer(start.column)?),
            ("endLine", integer(end.line)?),
            ("endColumn", integer(end.column)?),
            ("module", module),
        ],
    ))
}

pub(crate) fn unknown_action(table: &mut InternTable) -> Value {
    let name = Value::String(table.intern("UnnamedAction"));
    let missing = Place { line: 0, column: 0 };
    let location =
        location(table, "--TLA+ BUILTINS--", missing, missing).expect("zero fits an integer");
    record(table, vec![("name", name), ("location", location)])
}

pub(super) fn action(
    engine: &mut SpecificationEvaluator,
    incoming: &IncomingAction,
) -> Result<Value, EvaluationFailure> {
    action_record(&engine.program, &mut engine.table, incoming)
}

pub(crate) fn action_record(
    program: &crate::program::Program,
    table: &mut InternTable,
    incoming: &IncomingAction,
) -> Result<Value, EvaluationFailure> {
    let (definition, arguments, module, start, end) = match incoming {
        IncomingAction::Named {
            definition,
            arguments,
        } => {
            let source = &program.action_sources[definition];
            let DefinitionBody::Expression(body) = &program.definitions[*definition].body else {
                return Err(super::unsupported("Missing action expression"));
            };
            (
                Some(*definition),
                arguments,
                body.module,
                source.start,
                source.end,
            )
        }
        IncomingAction::Branch {
            definition,
            arguments,
            module,
            start,
            end,
        } => (*definition, arguments, *module, *start, *end),
    };
    let name = definition.map_or("UnnamedAction", |index| {
        program.definitions[index].name.as_str()
    });
    let bindings = definition
        .and_then(|index| program.action_sources.get(&index))
        .into_iter()
        .flat_map(|source| &source.parameters)
        .zip(arguments)
        .map(|(name, value)| (name.as_str(), value.clone()))
        .collect::<Vec<_>>();
    action_descriptor(
        table,
        &program.module_names[module],
        name,
        start,
        end,
        bindings,
    )
}

fn action_descriptor(
    table: &mut InternTable,
    module: &str,
    name: &str,
    start: Place,
    end: Place,
    bindings: Vec<(&str, Value)>,
) -> Result<Value, EvaluationFailure> {
    let mut fields = vec![
        ("name", Value::String(table.intern(name))),
        ("location", location(table, module, start, end)?),
    ];
    if !bindings.is_empty() {
        let names = bindings
            .iter()
            .map(|(name, _)| Value::String(table.intern(name)))
            .collect::<Vec<_>>();
        fields.push(("context", record(table, bindings)));
        fields.push(("parameters", Value::Tuple(names.into())));
    }
    Ok(record(table, fields))
}

fn descriptor(
    table: &mut InternTable,
    module: &Module,
    name: &str,
    start: Place,
    end: Place,
) -> Result<Value, EvaluationFailure> {
    let name = Value::String(table.intern(name));
    let location = location(table, &module.name.text, start, end)?;
    Ok(record(table, vec![("name", name), ("location", location)]))
}

fn set(values: Vec<Value>) -> Value {
    Value::Set(Rc::new(SetValue::new(values)))
}

pub(super) fn predicate_location(
    specification: &Specification,
    program: &crate::program::Program,
    name: &str,
) -> Option<String> {
    let resolved = crate::state::resolve_configuration_definition(program, name)?;
    let body = &program.definitions[resolved].body;
    let (DefinitionBody::Expression(node) | DefinitionBody::Function { body: node, .. }) = body
    else {
        return None;
    };
    let module_name = &program.module_names[node.module];
    let module = std::iter::once(&specification.root)
        .chain(&specification.modules)
        .find(|module| module.name.text == *module_name)?;
    let start = if matches!(body, DefinitionBody::Function { .. }) {
        module.units.iter().find_map(|unit| {
            let Unit::Definition(definition) = unit else {
                return None;
            };
            let Defined::Function { body, .. } = &definition.body else {
                return None;
            };
            (body.place == node.place).then_some(definition.name.place)
        })?
    } else {
        node.place
    };
    let end = module.spans.get(&node.place)?;
    Some(format!(
        "line {}, col {} to line {}, col {} of module {module_name}",
        start.line, start.column, end.line, end.column
    ))
}

fn definition<'module>(
    module: &'module Module,
    name: &str,
) -> Option<&'module earnest_tla_syntax::Definition> {
    module.units.iter().find_map(|unit| match unit {
        Unit::Definition(definition) if definition.name.text == name => Some(definition),
        _ => None,
    })
}

fn operator<'module>(module: &'module Module, name: &str) -> Option<(Place, &'module Expression)> {
    let definition = definition(module, name)?;
    let Defined::Operator { body, .. } = &definition.body else {
        return None;
    };
    Some((definition.name.place, body))
}

#[derive(Clone, Eq, PartialEq, Ord, PartialOrd)]
enum Scalar {
    Integer(i32),
    Boolean(bool),
    String(earnest_tla_values::Text),
}

impl Scalar {
    fn to_value(&self) -> Value {
        match self {
            Self::Integer(number) => Value::Integer(*number),
            Self::Boolean(value) => Value::Boolean(*value),
            Self::String(text) => Value::String(text.clone()),
        }
    }
}

struct Binding<'a> {
    name: &'a str,
    values: Rc<[Scalar]>,
    stride: usize,
}

struct Bindings<'a> {
    variables: Vec<Binding<'a>>,
    count: usize,
}

struct ActionSet<'a> {
    table: &'a mut InternTable,
    module: &'a Module,
    items: &'a mut Vec<Value>,
    remaining: usize,
    expanded: std::collections::BTreeSet<(String, Vec<Scalar>)>,
}

impl ActionSet<'_> {
    fn scalar(&mut self, expression: &Expression, locals: &[(&str, Scalar)]) -> Option<Scalar> {
        self.remaining = self.remaining.checked_sub(1)?;
        match &expression.kind {
            ExpressionKind::Number(text) => crate::lower::number(text).ok().map(Scalar::Integer),
            ExpressionKind::Text(text) => Some(Scalar::String(self.table.intern(text))),
            ExpressionKind::Parens(inner) => self.scalar(inner, locals),
            ExpressionKind::Prefix(symbol, inner)
                if symbol.text == "-." && definition(self.module, &symbol.text).is_none() =>
            {
                let Scalar::Integer(number) = self.scalar(inner, locals)? else {
                    return None;
                };
                number.checked_neg().map(Scalar::Integer)
            }
            _ => match operator_name(expression)?.as_str() {
                "TRUE" => Some(Scalar::Boolean(true)),
                "FALSE" => Some(Scalar::Boolean(false)),
                name => locals
                    .iter()
                    .rev()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| value.clone()),
            },
        }
    }

    fn domain(
        &mut self,
        expression: &Expression,
        locals: &[(&str, Scalar)],
        depth: usize,
    ) -> Option<Vec<Scalar>> {
        if depth >= crate::state::EXPANSION_LIMIT {
            return None;
        }
        self.remaining = self.remaining.checked_sub(1)?;
        match &unwrapped(expression).kind {
            ExpressionKind::SetOf(items) if items.len() <= self.remaining => {
                items.iter().map(|item| self.scalar(item, locals)).collect()
            }
            ExpressionKind::Name(segments) => {
                let [segment] = segments.as_slice() else {
                    return None;
                };
                self.domain_call(&segment.name.text, segment.arguments.iter(), locals, depth)
            }
            ExpressionKind::Infix(symbol, first, last)
                if definition(self.module, &symbol.text).is_some() =>
            {
                self.domain_call(
                    &symbol.text,
                    [first.as_ref(), last.as_ref()].into_iter(),
                    locals,
                    depth,
                )
            }
            ExpressionKind::Infix(symbol, first, last) if symbol.text == ".." => {
                let Scalar::Integer(low) = self.scalar(first, locals)? else {
                    return None;
                };
                let Scalar::Integer(high) = self.scalar(last, locals)? else {
                    return None;
                };
                self.remaining = self.remaining.checked_sub((low..=high).size_hint().1?)?;
                Some((low..=high).map(Scalar::Integer).collect())
            }
            _ => None,
        }
    }

    fn domain_call<'a>(
        &mut self,
        name: &str,
        arguments: impl ExactSizeIterator<Item = &'a Expression>,
        locals: &[(&str, Scalar)],
        depth: usize,
    ) -> Option<Vec<Scalar>> {
        let Defined::Operator { parameters, body } = &definition(self.module, name)?.body else {
            return None;
        };
        if parameters.len() != arguments.len() {
            return None;
        }
        let mut bindings = Vec::new();
        for (parameter, argument) in parameters.iter().zip(arguments) {
            bindings.push((parameter.name.text.as_str(), self.scalar(argument, locals)?));
        }
        self.domain(body, &bindings, depth + 1)
    }

    fn bindings<'a>(
        &mut self,
        bounds: &'a [earnest_tla_syntax::Bound],
        locals: &[(&str, Scalar)],
    ) -> Option<Bindings<'a>> {
        let mut bindings = Bindings {
            variables: Vec::new(),
            count: 1,
        };
        for bound in bounds.iter().rev() {
            let set = bound.set.as_ref()?;
            if bound.tuple {
                let ExpressionKind::SetOf(items) = &set.kind else {
                    return None;
                };
                let stride = bindings.count;
                bindings.count = bindings.count.checked_mul(items.len())?;
                for (index, variable) in bound.names.iter().enumerate() {
                    let mut values = Vec::new();
                    for item in items {
                        let ExpressionKind::Tuple(fields) = &item.kind else {
                            return None;
                        };
                        if fields.len() != bound.names.len() {
                            return None;
                        }
                        values.push(self.scalar(&fields[index], locals)?);
                    }
                    bindings.variables.push(Binding {
                        name: &variable.text,
                        values: values.into(),
                        stride,
                    });
                }
            } else {
                let values: Rc<[Scalar]> = self.domain(set, locals, 0)?.into();
                for variable in bound.names.iter().rev() {
                    bindings.variables.push(Binding {
                        name: &variable.text,
                        values: Rc::clone(&values),
                        stride: bindings.count,
                    });
                    bindings.count = bindings.count.checked_mul(values.len())?;
                }
            }
            if bindings.count == 0 {
                break;
            }
        }
        self.remaining = self
            .remaining
            .checked_sub(bindings.count.checked_mul(bindings.variables.len())?)?;
        Some(bindings)
    }

    fn state_argument(&self, expression: &Expression) -> bool {
        operator_name(expression).is_some_and(|name| self.module.units.iter().any(|unit| {
            matches!(unit, Unit::Variables(names) if names.iter().any(|variable| variable.text == *name))
        }))
    }

    fn call(
        &mut self,
        expression: &Expression,
        call: &earnest_tla_syntax::Segment,
        locals: &[(&str, Scalar)],
        depth: usize,
    ) -> Result<bool, EvaluationFailure> {
        let name = &call.name.text;
        if matches!(name.as_str(), "TRUE" | "FALSE") {
            return self.emit(expression, name, &[]);
        }
        let Some(definition) = definition(self.module, name) else {
            return Ok(false);
        };
        let Defined::Operator { parameters, body } = &definition.body else {
            return Ok(false);
        };
        if parameters.len() != call.arguments.len() {
            return Ok(false);
        }
        if call
            .arguments
            .iter()
            .any(|argument| self.state_argument(argument))
        {
            return self.emit(expression, name, &[]);
        }
        let mut bindings = Vec::new();
        for (formal, argument) in parameters.iter().zip(&call.arguments) {
            let Some(value) = self.scalar(argument, locals) else {
                return Ok(false);
            };
            bindings.push((formal.name.text.as_str(), value));
        }
        let key = (
            name.clone(),
            bindings.iter().map(|(_, value)| value.clone()).collect(),
        );
        if self.expanded.contains(&key) {
            return Ok(true);
        }
        if !self.visit(body, name, &bindings, &bindings, depth)? {
            return Ok(false);
        }
        self.expanded.insert(key);
        Ok(true)
    }

    fn visit(
        &mut self,
        expression: &Expression,
        name: &str,
        parameters: &[(&str, Scalar)],
        locals: &[(&str, Scalar)],
        depth: usize,
    ) -> Result<bool, EvaluationFailure> {
        if depth >= crate::state::EXPANSION_LIMIT || self.remaining == 0 {
            return Ok(false);
        }
        self.remaining -= 1;
        let next = depth + 1;
        match &expression.kind {
            ExpressionKind::Bullets(false, items) => {
                for item in items {
                    if !self.visit(item, name, parameters, locals, next)? {
                        return Ok(false);
                    }
                }
                return Ok(true);
            }
            ExpressionKind::Infix(symbol, left, right) if symbol.text == r"\/" => {
                return Ok(self.visit(left, name, parameters, locals, next)?
                    && self.visit(right, name, parameters, locals, next)?);
            }
            ExpressionKind::Parens(inner) => {
                return self.visit(inner, name, parameters, locals, next);
            }
            ExpressionKind::Name(segments) => {
                let [call] = segments.as_slice() else {
                    return Ok(false);
                };
                return self.call(expression, call, locals, next);
            }
            ExpressionKind::Quantified(earnest_tla_syntax::Quantifier::Exists, bounds, body) => {
                let Some(bindings) = self.bindings(bounds, locals) else {
                    return Ok(false);
                };
                if bindings.count > 0 {
                    let mut scope = locals.to_vec();
                    for index in 0..bindings.count {
                        scope.truncate(locals.len());
                        for binding in &bindings.variables {
                            let value =
                                &binding.values[(index / binding.stride) % binding.values.len()];
                            scope.push((binding.name, value.clone()));
                        }
                        if !self.visit(body, name, parameters, &scope, next)? {
                            return Ok(false);
                        }
                    }
                    return Ok(true);
                }
            }
            ExpressionKind::Bullets(true, _)
            | ExpressionKind::If(..)
            | ExpressionKind::Case(..) => {}
            ExpressionKind::Prefix(symbol, _) if symbol.text == "UNCHANGED" => {}
            ExpressionKind::Infix(symbol, _, _)
                if matches!(symbol.text.as_str(), "=" | r"\in" | r"/\") => {}
            _ => return Ok(false),
        }
        self.emit(expression, name, parameters)
    }

    fn emit(
        &mut self,
        expression: &Expression,
        action: &str,
        context: &[(&str, Scalar)],
    ) -> Result<bool, EvaluationFailure> {
        let Some(&end) = self
            .module
            .disjunct_ends
            .get(&expression.place)
            .or_else(|| self.module.spans.get(&expression.place))
        else {
            return Ok(false);
        };
        self.items.push(action_descriptor(
            self.table,
            &self.module.name.text,
            action,
            expression.place,
            end,
            context
                .iter()
                .map(|(key, value)| (*key, value.to_value()))
                .collect(),
        )?);
        Ok(true)
    }
}

fn properties(
    module: &Module,
    name: &str,
    expression: &Expression,
    table: &mut InternTable,
    actions: &mut Vec<Value>,
    temporals: &mut Vec<Value>,
) -> Result<bool, EvaluationFailure> {
    if let ExpressionKind::Bullets(true, items) = &expression.kind {
        for item in items {
            if !properties(module, name, item, table, actions, temporals)? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    let Some(&end) = module.spans.get(&expression.place) else {
        return Ok(false);
    };
    if let ExpressionKind::Prefix(symbol, operand) = &expression.kind
        && symbol.text == "[]"
        && matches!(operand.kind, ExpressionKind::Square(..))
    {
        actions.push(descriptor(table, module, name, operand.place, end)?);
    } else if matches!(&expression.kind, ExpressionKind::Prefix(symbol, _) if symbol.text == "<>")
        || matches!(&expression.kind, ExpressionKind::Infix(symbol, _, _) if symbol.text == "~>")
    {
        temporals.push(descriptor(table, module, name, expression.place, end)?);
    } else {
        return Ok(false);
    }
    Ok(true)
}

fn operator_name(expression: &Expression) -> Option<&String> {
    match &expression.kind {
        ExpressionKind::Name(segments) => match segments.as_slice() {
            [segment] if segment.arguments.is_empty() => Some(&segment.name.text),
            _ => None,
        },
        ExpressionKind::Parens(inner) => operator_name(inner),
        _ => None,
    }
}

#[derive(Default)]
struct Behavior<'a> {
    initial: &'a [String],
    next: &'a [String],
    fairness: Vec<(Place, Place)>,
}

impl<'a> Behavior<'a> {
    fn collect(
        &mut self,
        specification: &'a Specification,
        expression: &'a Expression,
        depth: usize,
        remaining: &mut usize,
    ) -> Option<()> {
        if depth >= crate::state::EXPANSION_LIMIT {
            return None;
        }
        *remaining = remaining.checked_sub(1)?;
        let module = &specification.root;
        let next = depth + 1;
        match &expression.kind {
            ExpressionKind::Infix(symbol, left, right) if symbol.text == r"/\" => {
                self.collect(specification, left, next, remaining)?;
                self.collect(specification, right, next, remaining)?;
            }
            ExpressionKind::Bullets(true, items) => {
                for item in items {
                    self.collect(specification, item, next, remaining)?;
                }
            }
            ExpressionKind::Parens(inner) => self.collect(specification, inner, next, remaining)?,
            ExpressionKind::Prefix(symbol, operand)
                if symbol.text == "[]" && self.next.is_empty() =>
            {
                let ExpressionKind::Square(action, _) = &operand.kind else {
                    return None;
                };
                self.next = std::slice::from_ref(operator_name(action)?);
            }
            ExpressionKind::Fair(..) => {
                self.fairness.push((
                    expression.place,
                    *module.fairness_ends.get(&expression.place)?,
                ));
            }
            _ => {
                let name = operator_name(expression)?;
                match specification.operator_level(name)? {
                    0 | 1 if self.initial.is_empty() => self.initial = std::slice::from_ref(name),
                    3 => self.collect(specification, operator(module, name)?.1, next, remaining)?,
                    _ => return None,
                }
            }
        }
        Some(())
    }
}

fn behavior<'a>(specification: &'a Specification, config: &'a Config) -> Option<Behavior<'a>> {
    let Some(name) = &config.specification else {
        return Some(Behavior {
            initial: config.init.as_slice(),
            next: config.next.as_slice(),
            fairness: Vec::new(),
        });
    };
    let (_, body) = operator(&specification.root, name)?;
    let mut result = Behavior::default();
    let mut remaining = 65_536;
    result.collect(specification, body, 0, &mut remaining)?;
    (!result.initial.is_empty() && !result.next.is_empty()).then_some(result)
}

fn unwrapped(mut expression: &Expression) -> &Expression {
    while let ExpressionKind::Parens(inner) = &expression.kind {
        expression = inner;
    }
    expression
}

fn initial_expression<'a>(
    module: &'a Module,
    configuration: &'a Config,
) -> Option<(&'a str, &'a Expression)> {
    if let Some(name) = &configuration.init {
        return Some((name, operator(module, name)?.1));
    }
    let mut node = operator(module, configuration.specification.as_ref()?)?.1;
    loop {
        node = match &node.kind {
            ExpressionKind::Infix(symbol, left, _) if symbol.text == r"/\" => left,
            ExpressionKind::Bullets(true, items) => items.first()?,
            ExpressionKind::Parens(inner) => inner,
            _ => break,
        };
    }
    if let Some(name) = operator_name(node) {
        Some((name, operator(module, name)?.1))
    } else {
        Some(("UnnamedAction", node))
    }
}

pub(super) fn initialize_simulation(
    evaluator: &mut SpecificationEvaluator,
    source: &Specification,
    configuration: &Config,
    started: std::time::Instant,
) -> Result<(), EvaluationFailure> {
    let module = &source.root;
    let initial = behavior(source, configuration)
        .and_then(|behavior| behavior.initial.first())
        .and_then(|name| Some((name.as_str(), operator(module, name)?.1)))
        .or_else(|| initial_expression(module, configuration))
        .and_then(|(name, body)| {
            let body = unwrapped(body);
            let end = module.spans.get(&body.place)?;
            Some(descriptor(&mut evaluator.table, module, name, body.place, *end).map(Rc::new))
        })
        .transpose()?;
    evaluator.runtime.simulation_trace =
        Some(crate::evaluate::SimulationTrace::new(initial, started));
    Ok(())
}

impl SpecificationEvaluator {
    pub(in crate::state) fn trace_action(
        &mut self,
        state: &super::State,
        level: usize,
    ) -> Result<Option<Rc<Value>>, EvaluationFailure> {
        let Some(trace) = &self.runtime.simulation_trace else {
            return Ok(None);
        };
        if level == 1 {
            return Ok(trace.initial.clone());
        }
        state
            .incoming
            .as_ref()
            .map(|incoming| action(self, incoming).map(Rc::new))
            .transpose()
    }

    pub(super) fn set_candidate_action(
        &mut self,
        state: &super::State,
        level: usize,
    ) -> Result<(), EvaluationFailure> {
        if self.runtime.simulation_trace.is_some() {
            let candidate = self.trace_action(state, level)?;
            if let Some(trace) = &mut self.runtime.simulation_trace {
                trace.candidate = candidate;
            }
        }
        Ok(())
    }
}

pub(super) fn initialize(
    evaluator: &mut SpecificationEvaluator,
    source: &Specification,
    configuration: &Config,
) -> Result<(), EvaluationFailure> {
    if evaluator.program.reads_specification
        && let Some(value) = specification(&mut evaluator.table, source, configuration)?
    {
        evaluator.runtime.set_statistic("spec", value);
    }
    Ok(())
}

fn variables(table: &mut InternTable, module: &Module) -> Result<Value, EvaluationFailure> {
    let mut variables = Vec::new();
    for unit in &module.units {
        if let Unit::Variables(names) = unit {
            for name in names {
                let mut end = name.place;
                end.column += name.text.chars().count() - 1;
                variables.push(descriptor(table, module, &name.text, name.place, end)?);
            }
        }
    }
    Ok(set(variables))
}

fn specification(
    table: &mut InternTable,
    specification: &Specification,
    configuration: &Config,
) -> Result<Option<Value>, EvaluationFailure> {
    let module = &specification.root;
    let Some(Behavior {
        initial,
        next,
        fairness,
    }) = behavior(specification, configuration)
    else {
        return Ok(None);
    };
    if !configuration.overrides.is_empty()
        || !module
            .extends
            .iter()
            .all(|name| earnest_tla_syntax::standard_module(&name.text).is_some())
    {
        return Ok(None);
    }
    let mut fields = Vec::new();
    fields.push(("variables", variables(table, module)?));
    for (key, names, declaration) in [
        ("inits", initial, false),
        ("actions", next, false),
        ("invariants", configuration.invariants.as_slice(), false),
        ("constraints", configuration.constraints.as_slice(), true),
        (
            "actionconstraints",
            configuration.action_constraints.as_slice(),
            true,
        ),
    ] {
        let mut items = Vec::new();
        for name in names {
            let Some((start, body)) = operator(module, name) else {
                return Ok(None);
            };
            if key == "actions" {
                let mut actions = ActionSet {
                    table,
                    module,
                    items: &mut items,
                    remaining: 65_536,
                    expanded: std::collections::BTreeSet::new(),
                };
                if !actions.visit(body, name, &[], &[], 0)? {
                    return Ok(None);
                }
                continue;
            }
            let body = if key == "inits" {
                unwrapped(body)
            } else {
                body
            };
            let Some(&end) = module.spans.get(&body.place) else {
                return Ok(None);
            };
            items.push(descriptor(
                table,
                module,
                name,
                if declaration { start } else { body.place },
                end,
            )?);
        }
        fields.push((key, set(items)));
    }
    let mut actions = Vec::new();
    let mut temporals = Vec::new();
    let mut initial = Vec::new();
    for name in &configuration.properties {
        let Some((_, body)) = operator(module, name) else {
            return Ok(None);
        };
        if specification.operator_level(name) == Some(1) {
            let Some(&end) = module.spans.get(&body.place) else {
                return Ok(None);
            };
            initial.push(descriptor(table, module, name, body.place, end)?);
        } else if !properties(module, name, body, table, &mut actions, &mut temporals)? {
            return Ok(None);
        }
    }
    let premises = fairness
        .into_iter()
        .map(|(start, end)| descriptor(table, module, "UnnamedAction", start, end))
        .collect::<Result<Vec<_>, _>>()?;
    fields.extend([
        ("impliedinits", set(initial)),
        ("impliedactions", set(actions)),
        ("impliedtemporals", set(temporals)),
        ("temporals", set(premises)),
    ]);
    Ok(Some(record(table, fields)))
}
