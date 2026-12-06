use std::collections::HashMap;
use std::rc::Rc;

use earnest_tla_syntax::{
    Bound, Change, Config, ConfigValue, Defined, Definition, Expression, ExpressionKind, Instance,
    Module, Name, Place, Quantifier, Selector, Specification, Unit,
};
use earnest_tla_values::{InternTable, ModelValue, SetValue, Value};

use crate::built_in::BuiltIn;
use crate::program::{
    Argument, AssumptionNode, BoundNode, Callee, ChangeNode, ConstantNode, DefinitionBody,
    DefinitionNode, Junction, LetBody, LetDefinition, Node, NodeKind, OperatorReference, Program,
    SelectorNode,
};

/// Why a spec can't be lowered: TLC refuses it, or earnest can't evaluate it yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    Tlc(Vec<String>),
    Unsupported(String),
}

type Lowered<T> = Result<T, Refusal>;

#[derive(Clone, Debug)]
enum Symbol {
    Definition {
        index: usize,
        parameters: Vec<usize>,
    },
    Function(usize),
    Constant(usize),
    Variable,
}

type Context = HashMap<String, Symbol>;

struct Local {
    name: String,
    parameters: Vec<usize>,
}

struct Scope<'context> {
    context: &'context Context,
    module: usize,
    locals: Vec<Local>,
}

impl Scope<'_> {
    fn push(&mut self, name: &str, parameters: Vec<usize>) {
        self.locals.push(Local {
            name: name.to_owned(),
            parameters,
        });
    }

    fn pop(&mut self, count: usize) {
        let kept = self.locals.len() - count;
        self.locals.truncate(kept);
    }

    fn local(&self, name: &str) -> Option<(usize, Vec<usize>)> {
        self.locals
            .iter()
            .rev()
            .position(|local| local.name == name)
            .map(|depth| {
                let local = &self.locals[self.locals.len() - 1 - depth];
                (depth, local.parameters.clone())
            })
    }
}

struct Lowerer<'spec> {
    modules: HashMap<&'spec str, &'spec Module>,
    exports: HashMap<String, Rc<Context>>,
    program: Program,
    table: &'spec mut InternTable,
    config: &'spec Config,
}

/// Lowers a spec read by `earnest_tla_syntax` into a program, with the constants the
/// configuration gives.
pub(crate) fn lower(
    specification: &Specification,
    config: &Config,
    table: &mut InternTable,
) -> Lowered<Program> {
    let mut modules = HashMap::new();
    modules.insert(specification.root.name.text.as_str(), &specification.root);
    for module in &specification.modules {
        modules.insert(module.name.text.as_str(), module);
    }
    intern_config(config, table);
    for module in parse_order(specification, &modules) {
        intern_names(module, table);
    }
    let mut lowerer = Lowerer {
        modules,
        exports: HashMap::new(),
        program: Program {
            module_names: Vec::new(),
            definitions: Vec::new(),
            constants: Vec::new(),
            assumptions: Vec::new(),
        },
        table,
        config,
    };
    lowerer.module(&specification.root.name.text)?;
    Ok(lowerer.program)
}

/// TLC reads the configuration before the spec, so the names and strings it holds come first
/// in TLC's order of strings.
fn intern_config(config: &Config, table: &mut InternTable) {
    for constant in &config.constants {
        table.intern(&constant.name);
        for argument in &constant.arguments {
            intern_config_value(argument, table);
        }
        intern_config_value(&constant.value, table);
    }
}

fn intern_config_value(value: &ConfigValue, table: &mut InternTable) {
    match value {
        ConfigValue::Text(text) | ConfigValue::Model(text) => {
            table.intern(text);
        }
        ConfigValue::Set(elements) => {
            for element in elements {
                intern_config_value(element, table);
            }
        }
        _ => {}
    }
}

fn parse_order<'spec>(
    specification: &'spec Specification,
    modules: &HashMap<&str, &'spec Module>,
) -> Vec<&'spec Module> {
    let mut order = vec![&specification.root];
    let mut at = 0;
    while at < order.len() {
        let module = order[at];
        for name in dependencies(module) {
            let Some(found) = modules.get(name.as_str()) else {
                continue;
            };
            if !order.iter().any(|known| known.name.text == found.name.text) {
                order.push(found);
            }
        }
        at += 1;
    }
    order
}

fn dependencies(module: &Module) -> Vec<String> {
    let mut names: Vec<String> = module
        .extends
        .iter()
        .map(|name| name.text.clone())
        .collect();
    for unit in &module.units {
        match unit {
            Unit::Instance(instance)
            | Unit::Definition(Definition {
                body: Defined::Instance { instance, .. },
                ..
            }) => names.push(instance.module.text.clone()),
            _ => {}
        }
    }
    names
}

fn intern_names(module: &Module, table: &mut InternTable) {
    table.intern(&module.name.text);
    for unit in &module.units {
        match unit {
            Unit::Constants(declared) | Unit::Recursive(declared) => {
                for constant in declared {
                    table.intern(&constant.name.text);
                }
            }
            Unit::Variables(names) => {
                for name in names {
                    table.intern(&name.text);
                }
            }
            Unit::Definition(definition) => intern_definition(definition, table),
            Unit::Assume(assumption) => intern_expression(&assumption.body, table),
            _ => {}
        }
    }
}

fn intern_definition(definition: &Definition, table: &mut InternTable) {
    table.intern(&definition.name.text);
    match &definition.body {
        Defined::Operator { parameters, body } => {
            for parameter in parameters {
                table.intern(&parameter.name.text);
            }
            intern_expression(body, table);
        }
        Defined::Function { bounds, body } => {
            intern_bounds(bounds, table);
            intern_expression(body, table);
        }
        _ => {}
    }
}

fn intern_changes(changes: &[Change], table: &mut InternTable) {
    for change in changes {
        for selector in &change.path {
            match selector {
                Selector::Field(name) => {
                    table.intern(&name.text);
                }
                Selector::Index(indices) => {
                    for index in indices {
                        intern_expression(index, table);
                    }
                }
                _ => {}
            }
        }
        intern_expression(&change.value, table);
    }
}

fn intern_bounds(bounds: &[Bound], table: &mut InternTable) {
    for bound in bounds {
        for name in &bound.names {
            table.intern(&name.text);
        }
        if let Some(set) = &bound.set {
            intern_expression(set, table);
        }
    }
}

fn intern_expression(expression: &Expression, table: &mut InternTable) {
    match &expression.kind {
        ExpressionKind::Name(segments) => {
            for segment in segments {
                table.intern(&segment.name.text);
                for argument in &segment.arguments {
                    intern_expression(argument, table);
                }
            }
        }
        ExpressionKind::Parens(inner)
        | ExpressionKind::Prefix(_, inner)
        | ExpressionKind::Postfix(_, inner) => intern_expression(inner, table),
        ExpressionKind::Infix(_, left, right)
        | ExpressionKind::Functions(left, right)
        | ExpressionKind::Square(left, right)
        | ExpressionKind::Angle(left, right)
        | ExpressionKind::Fair(_, left, right) => {
            intern_expression(left, table);
            intern_expression(right, table);
        }
        ExpressionKind::Product(items)
        | ExpressionKind::Bullets(_, items)
        | ExpressionKind::SetOf(items)
        | ExpressionKind::Tuple(items) => {
            for item in items {
                intern_expression(item, table);
            }
        }
        ExpressionKind::If(condition, then, otherwise) => {
            intern_expression(condition, table);
            intern_expression(then, table);
            intern_expression(otherwise, table);
        }
        ExpressionKind::Case(arms, other) => {
            for (condition, value) in arms {
                intern_expression(condition, table);
                intern_expression(value, table);
            }
            if let Some(other) = other {
                intern_expression(other, table);
            }
        }
        ExpressionKind::Let(units, body) => {
            for unit in units {
                if let Unit::Definition(definition) = unit {
                    intern_definition(definition, table);
                }
            }
            intern_expression(body, table);
        }
        ExpressionKind::Quantified(_, bounds, body) | ExpressionKind::Function(bounds, body) => {
            intern_bounds(bounds, table);
            intern_expression(body, table);
        }
        ExpressionKind::Choose(bound, body) | ExpressionKind::Filter(bound, body) => {
            intern_bounds(std::slice::from_ref(bound), table);
            intern_expression(body, table);
        }
        ExpressionKind::Image(body, bounds) => {
            intern_expression(body, table);
            intern_bounds(bounds, table);
        }
        ExpressionKind::Record(fields) | ExpressionKind::Records(fields) => {
            for (name, value) in fields {
                table.intern(&name.text);
                intern_expression(value, table);
            }
        }
        ExpressionKind::Except(function, changes) => {
            intern_expression(function, table);
            intern_changes(changes, table);
        }
        ExpressionKind::Apply(function, arguments) => {
            intern_expression(function, table);
            for argument in arguments {
                intern_expression(argument, table);
            }
        }
        ExpressionKind::Field(record, name) => {
            intern_expression(record, table);
            table.intern(&name.text);
        }
        ExpressionKind::Lambda(names, body) | ExpressionKind::Label(_, names, body) => {
            for name in names {
                table.intern(&name.text);
            }
            intern_expression(body, table);
        }
        _ => {}
    }
}

fn unsupported<T>(what: &str, place: Place) -> Lowered<T> {
    Err(Refusal::Unsupported(format!(
        "earnest can't evaluate {what} yet (line {}, column {})",
        place.line, place.column
    )))
}

impl Lowerer<'_> {
    fn module(&mut self, name: &str) -> Lowered<Rc<Context>> {
        if let Some(exports) = self.exports.get(name) {
            return Ok(Rc::clone(exports));
        }
        let Some(module) = self.modules.get(name).copied() else {
            return Err(Refusal::Unsupported(format!(
                "earnest can't find the module {name}"
            )));
        };
        let mut context = Context::new();
        let mut exported = Context::new();
        for extended in &module.extends {
            let extended_exports = self.module(&extended.text)?;
            for (symbol_name, symbol) in extended_exports.iter() {
                context.insert(symbol_name.clone(), symbol.clone());
                exported.insert(symbol_name.clone(), symbol.clone());
            }
        }
        let module_index = self.program.module_names.len();
        self.program.module_names.push(module.name.text.clone());
        for unit in &module.units {
            self.unit(unit, module, module_index, &mut context, &mut exported)?;
        }
        let exported = Rc::new(exported);
        self.exports.insert(name.to_owned(), Rc::clone(&exported));
        Ok(exported)
    }

    fn unit(
        &mut self,
        unit: &Unit,
        module: &Module,
        module_index: usize,
        context: &mut Context,
        exported: &mut Context,
    ) -> Lowered<()> {
        match unit {
            Unit::Constants(declared) => {
                for constant in declared {
                    let index = self.constant(&constant.name.text)?;
                    let symbol = Symbol::Constant(index);
                    context.insert(constant.name.text.clone(), symbol.clone());
                    exported.insert(constant.name.text.clone(), symbol);
                }
            }
            Unit::Variables(names) => {
                for name in names {
                    context.insert(name.text.clone(), Symbol::Variable);
                    exported.insert(name.text.clone(), Symbol::Variable);
                }
            }
            Unit::Recursive(declared) => {
                for operator in declared {
                    let index = self.reserve();
                    let symbol = Symbol::Definition {
                        index,
                        parameters: vec![0; operator.arity],
                    };
                    context.insert(operator.name.text.clone(), symbol);
                }
            }
            Unit::Definition(definition) => {
                let symbol = self.definition(definition, module, module_index, context)?;
                if let Some(symbol) = symbol {
                    context.insert(definition.name.text.clone(), symbol.clone());
                    if !definition.local {
                        exported.insert(definition.name.text.clone(), symbol);
                    }
                }
            }
            Unit::Instance(instance) => {
                let imported = self.instance(instance)?;
                for (symbol_name, symbol) in imported.iter() {
                    context.insert(symbol_name.clone(), symbol.clone());
                    if !instance.local {
                        exported.insert(symbol_name.clone(), symbol.clone());
                    }
                }
            }
            Unit::Assume(assumption) => {
                let mut scope = Scope {
                    context,
                    module: module_index,
                    locals: Vec::new(),
                };
                let body = match self.expression(&mut scope, &assumption.body) {
                    Ok(body) => body,
                    Err(Refusal::Unsupported(message)) => Node {
                        kind: NodeKind::Unsupported(message),
                        place: assumption.body.place,
                        module: module_index,
                    },
                    Err(refusal) => return Err(refusal),
                };
                self.program.assumptions.push(AssumptionNode { body });
            }
            _ => {}
        }
        Ok(())
    }

    /// The definitions `INSTANCE M` brings in, for a module `M` with no constants or variables
    /// to substitute, where instantiating is the same as extending.
    fn instance(&mut self, instance: &Instance) -> Lowered<Rc<Context>> {
        let name = &instance.module.text;
        let declares = self.modules.get(name.as_str()).is_some_and(|module| {
            module
                .units
                .iter()
                .any(|unit| matches!(unit, Unit::Constants(_) | Unit::Variables(_)))
        });
        if declares || !instance.substitutions.is_empty() {
            return unsupported("INSTANCE with substitutions", instance.module.place);
        }
        self.module(name)
    }

    fn reserve(&mut self) -> usize {
        self.program.definitions.push(DefinitionNode {
            parameters: Vec::new(),
            body: DefinitionBody::BuiltIn(BuiltIn::True),
        });
        self.program.definitions.len() - 1
    }

    fn constant(&mut self, name: &str) -> Lowered<usize> {
        let assigned = self
            .config
            .constants
            .iter()
            .find(|constant| constant.name == name && constant.arguments.is_empty());
        let value = match assigned {
            Some(constant) => Some(self.config_value(&constant.value)?),
            None => None,
        };
        self.program.constants.push(ConstantNode {
            name: name.to_owned(),
            value,
        });
        Ok(self.program.constants.len() - 1)
    }

    fn config_value(&mut self, value: &ConfigValue) -> Lowered<Value> {
        let lowered = match value {
            ConfigValue::Integer(integer) => Value::Integer(*integer),
            ConfigValue::Text(text) => Value::String(self.table.intern(text)),
            ConfigValue::Bool(boolean) => Value::Boolean(*boolean),
            ConfigValue::Set(elements) => {
                let mut values = Vec::with_capacity(elements.len());
                for element in elements {
                    values.push(self.config_value(element)?);
                }
                Value::Set(Rc::new(SetValue::new(values)))
            }
            ConfigValue::Model(name) => Value::Model(ModelValue::new(self.table.intern(name))),
            _ => {
                return Err(Refusal::Unsupported(
                    "earnest can't read this configuration value yet".to_owned(),
                ));
            }
        };
        Ok(lowered)
    }

    fn definition(
        &mut self,
        definition: &Definition,
        module: &Module,
        module_index: usize,
        context: &Context,
    ) -> Lowered<Option<Symbol>> {
        let name = &definition.name.text;
        match &definition.body {
            Defined::Operator { parameters, body } => {
                let arities: Vec<usize> =
                    parameters.iter().map(|parameter| parameter.arity).collect();
                let reserved = match context.get(name) {
                    Some(Symbol::Definition { index, .. }) if self.is_reserved(*index) => {
                        Some(*index)
                    }
                    _ => None,
                };
                let lowered_body = if let Some(built_in) =
                    BuiltIn::of_module(&module.name.text, name)
                {
                    DefinitionBody::BuiltIn(built_in)
                } else {
                    let mut scope = Scope {
                        context,
                        module: module_index,
                        locals: Vec::new(),
                    };
                    for parameter in parameters {
                        scope.push(&parameter.name.text, vec![0; parameter.arity]);
                    }
                    match self.expression(&mut scope, body) {
                        Ok(lowered) => DefinitionBody::Expression(lowered),
                        Err(Refusal::Unsupported(message)) => DefinitionBody::Unsupported(message),
                        Err(refusal) => return Err(refusal),
                    }
                };
                let lowered = DefinitionNode {
                    parameters: arities.clone(),
                    body: lowered_body,
                };
                let index = if let Some(index) = reserved {
                    self.program.definitions[index] = lowered;
                    index
                } else {
                    self.program.definitions.push(lowered);
                    self.program.definitions.len() - 1
                };
                Ok(Some(Symbol::Definition {
                    index,
                    parameters: arities,
                }))
            }
            Defined::Function { bounds, body } => {
                let index = self.reserve();
                let mut own_context = context.clone();
                own_context.insert(name.clone(), Symbol::Function(index));
                let mut scope = Scope {
                    context: &own_context,
                    module: module_index,
                    locals: Vec::new(),
                };
                let lowered = self.function_definition(&mut scope, bounds, body);
                let lowered_body = match lowered {
                    Ok((bounds, body)) => DefinitionBody::Function { bounds, body },
                    Err(Refusal::Unsupported(message)) => DefinitionBody::Unsupported(message),
                    Err(refusal) => return Err(refusal),
                };
                self.program.definitions[index] = DefinitionNode {
                    parameters: Vec::new(),
                    body: lowered_body,
                };
                Ok(Some(Symbol::Function(index)))
            }
            Defined::Instance { instance, .. } => unsupported("INSTANCE", instance.module.place),
            _ => Ok(None),
        }
    }

    fn function_definition(
        &mut self,
        scope: &mut Scope<'_>,
        bounds: &[Bound],
        body: &Expression,
    ) -> Lowered<(Vec<BoundNode>, Node)> {
        let (lowered_bounds, count) = self.bounds(scope, bounds)?;
        let lowered_body = self.expression(scope, body);
        scope.pop(count);
        Ok((lowered_bounds, lowered_body?))
    }

    fn is_reserved(&self, index: usize) -> bool {
        matches!(
            self.program.definitions[index].body,
            DefinitionBody::BuiltIn(BuiltIn::True)
        ) && self.program.definitions[index].parameters.is_empty()
    }

    fn node(scope: &Scope<'_>, kind: NodeKind, place: Place) -> Node {
        Node {
            kind,
            place,
            module: scope.module,
        }
    }

    fn expression(&mut self, scope: &mut Scope<'_>, expression: &Expression) -> Lowered<Node> {
        let place = expression.place;
        let kind = match &expression.kind {
            ExpressionKind::Name(segments) => {
                let [segment] = segments.as_slice() else {
                    return unsupported("a name through an instance", place);
                };
                return self.name(scope, &segment.name, &segment.arguments, place);
            }
            ExpressionKind::Number(text) => NodeKind::Number {
                value: number(text)?,
                written: text.clone(),
            },
            ExpressionKind::Text(text) => NodeKind::Literal(Value::String(self.table.intern(text))),
            ExpressionKind::Old => match scope.local("@") {
                Some((depth, _)) => NodeKind::Local(depth),
                None => return unsupported("@ outside EXCEPT", place),
            },
            ExpressionKind::Parens(inner) | ExpressionKind::Label(_, _, inner) => {
                return self.expression(scope, inner);
            }
            ExpressionKind::Prefix(operator, operand) => {
                return self.prefix(scope, operator, operand, place);
            }
            ExpressionKind::Infix(operator, left, right) => {
                return self.infix(scope, operator, left, right, place);
            }
            ExpressionKind::Bullets(conjunction, items) => {
                let lowered = self.expressions(scope, items)?;
                if *conjunction {
                    NodeKind::ConjunctionList(lowered)
                } else {
                    NodeKind::DisjunctionList(lowered)
                }
            }
            ExpressionKind::Product(items) => NodeKind::Product(self.expressions(scope, items)?),
            ExpressionKind::SetOf(items) => NodeKind::SetOf(self.expressions(scope, items)?),
            ExpressionKind::Tuple(items) => NodeKind::Tuple(self.expressions(scope, items)?),
            _ => return self.compound(scope, expression),
        };
        Ok(Self::node(scope, kind, place))
    }

    fn expressions(&mut self, scope: &mut Scope<'_>, items: &[Expression]) -> Lowered<Vec<Node>> {
        items
            .iter()
            .map(|item| self.expression(scope, item))
            .collect()
    }

    fn boxed(&mut self, scope: &mut Scope<'_>, expression: &Expression) -> Lowered<Box<Node>> {
        Ok(Box::new(self.expression(scope, expression)?))
    }

    fn compound(&mut self, scope: &mut Scope<'_>, expression: &Expression) -> Lowered<Node> {
        let place = expression.place;
        let kind = match &expression.kind {
            ExpressionKind::If(condition, then, otherwise) => NodeKind::If {
                condition: self.boxed(scope, condition)?,
                then: self.boxed(scope, then)?,
                otherwise: self.boxed(scope, otherwise)?,
            },
            ExpressionKind::Case(arms, other) => {
                let mut lowered = Vec::with_capacity(arms.len());
                for (condition, value) in arms {
                    lowered.push((
                        self.expression(scope, condition)?,
                        self.expression(scope, value)?,
                    ));
                }
                let other = match other {
                    Some(other) => Some(self.boxed(scope, other)?),
                    None => None,
                };
                NodeKind::Case {
                    arms: lowered,
                    other,
                }
            }
            ExpressionKind::Let(units, body) => self.let_in(scope, units, body)?,
            ExpressionKind::Quantified(quantifier, bounds, body) => {
                let junction = match quantifier {
                    Quantifier::Forall => Junction::Conjunction,
                    Quantifier::Exists => Junction::Disjunction,
                    _ => return unsupported("a temporal quantifier", place),
                };
                let (bounds, count) = self.bounds(scope, bounds)?;
                let body = self.boxed(scope, body)?;
                scope.pop(count);
                NodeKind::Quantified {
                    junction,
                    bounds,
                    body,
                }
            }
            ExpressionKind::Choose(bound, body) => {
                let (mut bounds, count) = self.bounds(scope, std::slice::from_ref(bound))?;
                let body = self.boxed(scope, body)?;
                scope.pop(count);
                NodeKind::Choose {
                    bound: Box::new(bounds.remove(0)),
                    body,
                }
            }
            ExpressionKind::Filter(bound, body) => {
                let (mut bounds, count) = self.bounds(scope, std::slice::from_ref(bound))?;
                let body = self.boxed(scope, body)?;
                scope.pop(count);
                NodeKind::Filter {
                    bound: Box::new(bounds.remove(0)),
                    body,
                }
            }
            ExpressionKind::Image(body, bounds) => {
                let (bounds, count) = self.bounds(scope, bounds)?;
                let body = self.boxed(scope, body)?;
                scope.pop(count);
                NodeKind::Image { body, bounds }
            }
            ExpressionKind::Function(bounds, body) => {
                let (bounds, count) = self.bounds(scope, bounds)?;
                let body = self.boxed(scope, body)?;
                scope.pop(count);
                NodeKind::Function { bounds, body }
            }
            _ => return self.structure(scope, expression),
        };
        Ok(Self::node(scope, kind, place))
    }

    fn structure(&mut self, scope: &mut Scope<'_>, expression: &Expression) -> Lowered<Node> {
        let place = expression.place;
        let kind = match &expression.kind {
            ExpressionKind::Functions(domain, range) => {
                NodeKind::Functions(self.boxed(scope, domain)?, self.boxed(scope, range)?)
            }
            ExpressionKind::Record(fields) => NodeKind::Record(self.fields(scope, fields)?),
            ExpressionKind::Records(fields) => NodeKind::Records(self.fields(scope, fields)?),
            ExpressionKind::Except(function, changes) => NodeKind::Except {
                function: self.boxed(scope, function)?,
                changes: self.changes(scope, changes)?,
            },
            ExpressionKind::Apply(function, arguments) => NodeKind::Apply {
                function: self.boxed(scope, function)?,
                arguments: self.expressions(scope, arguments)?,
            },
            ExpressionKind::Field(record, name) => {
                NodeKind::Field(self.boxed(scope, record)?, self.table.intern(&name.text))
            }
            ExpressionKind::Lambda(..) => return unsupported("LAMBDA outside an argument", place),
            ExpressionKind::Postfix(operator, _) => {
                return unsupported(&format!("the operator {}", operator.text), place);
            }
            _ => return unsupported("this expression", place),
        };
        Ok(Self::node(scope, kind, place))
    }

    fn fields(
        &mut self,
        scope: &mut Scope<'_>,
        fields: &[(Name, Expression)],
    ) -> Lowered<Vec<(earnest_tla_values::Text, Node)>> {
        let mut lowered = Vec::with_capacity(fields.len());
        for (name, value) in fields {
            let text = self.table.intern(&name.text);
            lowered.push((text, self.expression(scope, value)?));
        }
        Ok(lowered)
    }

    fn changes(&mut self, scope: &mut Scope<'_>, changes: &[Change]) -> Lowered<Vec<ChangeNode>> {
        let mut lowered = Vec::with_capacity(changes.len());
        for change in changes {
            let mut path = Vec::with_capacity(change.path.len());
            for selector in &change.path {
                match selector {
                    Selector::Field(name) => {
                        path.push(SelectorNode::Field(self.table.intern(&name.text)));
                    }
                    Selector::Index(indices) => {
                        path.push(SelectorNode::Index(self.expressions(scope, indices)?));
                    }
                    _ => return unsupported("this EXCEPT path", change.value.place),
                }
            }
            scope.push("@", Vec::new());
            let value = self.expression(scope, &change.value);
            scope.pop(1);
            lowered.push(ChangeNode {
                path,
                value: value?,
            });
        }
        Ok(lowered)
    }

    fn bounds(
        &mut self,
        scope: &mut Scope<'_>,
        bounds: &[Bound],
    ) -> Lowered<(Vec<BoundNode>, usize)> {
        let mut lowered = Vec::with_capacity(bounds.len());
        for bound in bounds {
            let Some(set) = &bound.set else {
                let place = bound
                    .names
                    .first()
                    .map(|name| name.place)
                    .unwrap_or_default();
                return unsupported("an unbounded quantifier", place);
            };
            lowered.push(BoundNode {
                names: bound.names.len(),
                tuple: bound.tuple,
                set: self.expression(scope, set)?,
            });
        }
        let mut count = 0;
        for bound in bounds {
            for name in &bound.names {
                scope.push(&name.text, Vec::new());
                count += 1;
            }
        }
        Ok((lowered, count))
    }

    fn let_in(
        &mut self,
        scope: &mut Scope<'_>,
        units: &[Unit],
        body: &Expression,
    ) -> Lowered<NodeKind> {
        let mut definitions = Vec::new();
        for unit in units {
            let Unit::Definition(definition) = unit else {
                return unsupported("this unit inside LET", body.place);
            };
            match &definition.body {
                Defined::Operator { parameters, body } => {
                    for parameter in parameters {
                        scope.push(&parameter.name.text, vec![0; parameter.arity]);
                    }
                    let lowered = self.expression(scope, body);
                    scope.pop(parameters.len());
                    definitions.push(LetDefinition {
                        body: LetBody::Expression(lowered?),
                    });
                    let arities = parameters.iter().map(|parameter| parameter.arity).collect();
                    scope.push(&definition.name.text, arities);
                }
                Defined::Function { bounds, body } => {
                    scope.push(&definition.name.text, Vec::new());
                    let (bounds, count) = self.bounds(scope, bounds)?;
                    let lowered = self.expression(scope, body);
                    scope.pop(count);
                    definitions.push(LetDefinition {
                        body: LetBody::Function {
                            bounds,
                            body: lowered?,
                        },
                    });
                }
                _ => return unsupported("INSTANCE inside LET", definition.name.place),
            }
        }
        let lowered_body = self.boxed(scope, body);
        scope.pop(definitions.len());
        Ok(NodeKind::Let {
            definitions,
            body: lowered_body?,
        })
    }

    fn name(
        &mut self,
        scope: &mut Scope<'_>,
        name: &Name,
        arguments: &[Expression],
        place: Place,
    ) -> Lowered<Node> {
        if let Some((depth, parameters)) = scope.local(&name.text) {
            if parameters.is_empty() && arguments.is_empty() {
                return Ok(Self::node(scope, NodeKind::Local(depth), place));
            }
            let arguments = self.arguments(scope, &parameters, arguments)?;
            let kind = NodeKind::Call {
                callee: Callee::Local(depth),
                arguments,
            };
            return Ok(Self::node(scope, kind, place));
        }
        let symbol = scope.context.get(&name.text).cloned();
        match symbol {
            Some(Symbol::Definition { index, parameters }) => {
                let arguments = self.arguments(scope, &parameters, arguments)?;
                let kind = NodeKind::Call {
                    callee: Callee::Definition(index),
                    arguments,
                };
                Ok(Self::node(scope, kind, place))
            }
            Some(Symbol::Function(index)) => {
                Ok(Self::node(scope, NodeKind::DefinedFunction(index), place))
            }
            Some(Symbol::Constant(index)) => {
                Ok(Self::node(scope, NodeKind::Constant(index), place))
            }
            Some(Symbol::Variable) => unsupported("a variable", place),
            None => self.built_in_call(scope, &name.text, arguments, place),
        }
    }

    fn built_in_call(
        &mut self,
        scope: &mut Scope<'_>,
        name: &str,
        arguments: &[Expression],
        place: Place,
    ) -> Lowered<Node> {
        let Some(built_in) = BuiltIn::of_language(name) else {
            return unsupported(&format!("the operator {name}"), place);
        };
        let mut lowered = Vec::with_capacity(arguments.len());
        for argument in arguments {
            lowered.push(Argument::Value(self.expression(scope, argument)?));
        }
        let kind = NodeKind::Call {
            callee: Callee::BuiltIn(built_in),
            arguments: lowered,
        };
        Ok(Self::node(scope, kind, place))
    }

    fn arguments(
        &mut self,
        scope: &mut Scope<'_>,
        parameters: &[usize],
        arguments: &[Expression],
    ) -> Lowered<Vec<Argument>> {
        let mut lowered = Vec::with_capacity(arguments.len());
        for (argument, arity) in arguments.iter().zip(parameters) {
            if *arity == 0 {
                lowered.push(Argument::Value(self.expression(scope, argument)?));
            } else {
                lowered.push(Argument::Operator(
                    self.operator_reference(scope, argument)?,
                ));
            }
        }
        Ok(lowered)
    }

    fn operator_reference(
        &mut self,
        scope: &mut Scope<'_>,
        argument: &Expression,
    ) -> Lowered<OperatorReference> {
        match &argument.kind {
            ExpressionKind::Lambda(names, body) => {
                for name in names {
                    scope.push(&name.text, Vec::new());
                }
                let lowered = self.boxed(scope, body);
                scope.pop(names.len());
                Ok(OperatorReference::Lambda(lowered?))
            }
            ExpressionKind::Name(segments) => {
                let [segment] = segments.as_slice() else {
                    return unsupported("an operator through an instance", argument.place);
                };
                let text = &segment.name.text;
                if let Some((depth, _)) = scope.local(text) {
                    return Ok(OperatorReference::Callee(Callee::Local(depth)));
                }
                match scope.context.get(text) {
                    Some(Symbol::Definition { index, .. }) => {
                        Ok(OperatorReference::Callee(Callee::Definition(*index)))
                    }
                    _ => match BuiltIn::of_language(text) {
                        Some(built_in) => Ok(OperatorReference::Callee(Callee::BuiltIn(built_in))),
                        None => unsupported("this operator argument", argument.place),
                    },
                }
            }
            _ => unsupported("this operator argument", argument.place),
        }
    }

    fn operator_call(
        &mut self,
        scope: &mut Scope<'_>,
        symbol: &str,
        operands: &[&Expression],
        place: Place,
    ) -> Lowered<Node> {
        if let Some(Symbol::Definition { index, parameters }) = scope.context.get(symbol).cloned() {
            let owned: Vec<Expression> =
                operands.iter().map(|operand| (*operand).clone()).collect();
            let arguments = self.arguments(scope, &parameters, &owned)?;
            let kind = NodeKind::Call {
                callee: Callee::Definition(index),
                arguments,
            };
            return Ok(Self::node(scope, kind, place));
        }
        let Some(built_in) = BuiltIn::of_language(symbol) else {
            return unsupported(&format!("the operator {symbol}"), place);
        };
        let mut arguments = Vec::with_capacity(operands.len());
        for operand in operands {
            arguments.push(Argument::Value(self.expression(scope, operand)?));
        }
        let kind = NodeKind::Call {
            callee: Callee::BuiltIn(built_in),
            arguments,
        };
        Ok(Self::node(scope, kind, place))
    }

    fn prefix(
        &mut self,
        scope: &mut Scope<'_>,
        operator: &Name,
        operand: &Expression,
        place: Place,
    ) -> Lowered<Node> {
        let symbol = if operator.text == "-" {
            "-."
        } else {
            synonym(&operator.text)
        };
        self.operator_call(scope, symbol, &[operand], place)
    }

    fn infix(
        &mut self,
        scope: &mut Scope<'_>,
        operator: &Name,
        left: &Expression,
        right: &Expression,
        place: Place,
    ) -> Lowered<Node> {
        let kind = match synonym(&operator.text) {
            "/\\" => NodeKind::And(self.boxed(scope, left)?, self.boxed(scope, right)?),
            "\\/" => NodeKind::Or(self.boxed(scope, left)?, self.boxed(scope, right)?),
            "=>" => NodeKind::Implies(self.boxed(scope, left)?, self.boxed(scope, right)?),
            symbol => return self.operator_call(scope, symbol, &[left, right], place),
        };
        Ok(Self::node(scope, kind, place))
    }
}

/// The one spelling of an operator SANY gives several, as the standard modules define it.
fn synonym(symbol: &str) -> &str {
    match symbol {
        "\\land" => "/\\",
        "\\lor" => "\\/",
        "\\lnot" | "\\neg" => "~",
        "\\equiv" => "<=>",
        "\\union" => "\\cup",
        "\\intersect" => "\\cap",
        "\\leq" => "<=",
        "\\geq" => ">=",
        "\\o" => "\\circ",
        other => other,
    }
}

fn number(text: &str) -> Lowered<i32> {
    let (digits, radix) = if let Some(rest) = text
        .strip_prefix("\\b")
        .or_else(|| text.strip_prefix("\\B"))
    {
        (rest, 2)
    } else if let Some(rest) = text
        .strip_prefix("\\o")
        .or_else(|| text.strip_prefix("\\O"))
    {
        (rest, 8)
    } else if let Some(rest) = text
        .strip_prefix("\\h")
        .or_else(|| text.strip_prefix("\\H"))
    {
        (rest, 16)
    } else {
        (text, 10)
    };
    if digits.contains('.') {
        return Err(Refusal::Unsupported(format!(
            "earnest can't evaluate the decimal {text} yet"
        )));
    }
    i32::from_str_radix(digits, radix).map_err(|_| {
        let shown = u128::from_str_radix(digits, radix)
            .map_or_else(|_| digits.to_owned(), |value| value.to_string());
        Refusal::Tlc(vec![
            "Error: TLC can't handle a number this big.".to_owned(),
            shown,
        ])
    })
}
