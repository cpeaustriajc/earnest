use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use earnest_tla_syntax::{
    Bound, Change, Config, ConfigValue, Declared, Defined, Definition, Expression, ExpressionKind,
    Instance, Module, Name, Place, Quantifier, Segment, Selector, Specification, Unit,
};
use earnest_tla_values::{InternTable, ModelValue, SetValue, Value};

use crate::built_in::BuiltIn;
use crate::program::{
    Argument, AssumptionNode, BoundNode, Callee, ChangeNode, ConstantAssignment, ConstantNode,
    DefinitionBody, DefinitionNode, FairnessKind, FunctionKind, InstanceSource, InstanceStep,
    InstanceTarget, InstanceTemplate, Junction, LetBody, LetDefinition, ModuleParameter, Node,
    NodeKind, OperatorReference, OperatorTable, Program, RootFallback, RootSymbol, SelectorNode,
    references_definition,
};

/// Why a spec can't be lowered: TLC refuses it, or earnest can't evaluate it yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    Tlc(Vec<String>),
    Unsupported(String),
}

type Lowered<T> = Result<T, Refusal>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ModuleMode {
    RootOrExtended,
    Instanced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InstancePlacement {
    Module,
    Let,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RootFlag {
    Root,
    NonRoot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParameterKind {
    Constant,
    Variable,
}

#[derive(Clone, Debug)]
struct TemplateParameter {
    name: String,
    arity: usize,
    kind: ParameterKind,
    identities: Vec<usize>,
}

#[derive(Clone, Debug)]
struct ModuleTemplate {
    exported: Context,
    parameters: Vec<TemplateParameter>,
    extends: Vec<String>,
    assumptions: Vec<AssumptionNode>,
}

#[derive(Clone, Debug)]
struct InstanceSymbol {
    parameters: Vec<usize>,
    source: InstanceSource,
    prefix_steps: Vec<InstanceStep>,
    exports: Rc<Context>,
    root_wrappers: HashMap<String, usize>,
}

#[derive(Clone, Debug)]
enum Symbol {
    Definition {
        index: usize,
        parameters: Vec<usize>,
        prefix_steps: Vec<InstanceStep>,
    },
    Function {
        index: usize,
        prefix_steps: Vec<InstanceStep>,
    },
    Constant {
        index: usize,
        parameters: Vec<usize>,
    },
    Variable(usize),
    Parameter {
        identity: usize,
        arity: usize,
    },
    Instance(Rc<InstanceSymbol>),
}

type Context = HashMap<String, Symbol>;

#[derive(Clone)]
enum LocalKind {
    Operator { parameters: Vec<usize> },
    Instance(Rc<InstanceSymbol>),
}

struct Local {
    name: String,
    kind: LocalKind,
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
            kind: LocalKind::Operator { parameters },
        });
    }

    fn push_instance(&mut self, name: &str, instance: Rc<InstanceSymbol>) {
        self.locals.push(Local {
            name: name.to_owned(),
            kind: LocalKind::Instance(instance),
        });
    }

    fn pop(&mut self, count: usize) {
        let kept = self.locals.len() - count;
        self.locals.truncate(kept);
    }

    fn local(&self, name: &str) -> Option<(usize, LocalKind)> {
        self.locals
            .iter()
            .rev()
            .position(|local| local.name == name)
            .map(|depth| {
                let local = &self.locals[self.locals.len() - 1 - depth];
                (depth, local.kind.clone())
            })
    }

    fn local_operator(&self, name: &str) -> Option<(usize, Vec<usize>)> {
        let (depth, kind) = self.local(name)?;
        match kind {
            LocalKind::Operator { parameters } => Some((depth, parameters)),
            LocalKind::Instance(_) => None,
        }
    }
}

struct ModuleBuilder {
    mode: ModuleMode,
    root_flag: RootFlag,
    module_index: usize,
    context: Context,
    exported: Context,
    parameters: Vec<TemplateParameter>,
    parameter_indices: HashMap<String, usize>,
    assumptions: Vec<AssumptionNode>,
}

impl ModuleBuilder {
    fn new(mode: ModuleMode, root_flag: RootFlag, module_index: usize, context: Context) -> Self {
        Self {
            mode,
            root_flag,
            module_index,
            context,
            exported: Context::new(),
            parameters: Vec::new(),
            parameter_indices: HashMap::new(),
            assumptions: Vec::new(),
        }
    }

    fn record_parameter(
        &mut self,
        name: &str,
        arity: usize,
        kind: ParameterKind,
        identities: &[usize],
    ) {
        if let Some(&position) = self.parameter_indices.get(name) {
            let entry = &mut self.parameters[position];
            for &identity in identities {
                if !entry.identities.contains(&identity) {
                    entry.identities.push(identity);
                }
            }
            return;
        }
        let position = self.parameters.len();
        self.parameter_indices.insert(name.to_owned(), position);
        self.parameters.push(TemplateParameter {
            name: name.to_owned(),
            arity,
            kind,
            identities: identities.to_vec(),
        });
    }
}

struct Lowerer<'specification> {
    modules: HashMap<&'specification str, &'specification Module>,
    module_templates: HashMap<String, Rc<ModuleTemplate>>,
    module_symbols: HashMap<String, Context>,
    qualified_bodies: HashMap<usize, usize>,
    let_bodies: HashMap<usize, usize>,
    nested_templates: Vec<HashMap<String, Rc<ModuleTemplate>>>,
    extended_modules: HashSet<String>,
    root_constants_by_name: HashMap<String, usize>,
    root_name: &'specification str,
    root_context: Option<Context>,
    program: Program,
    table: &'specification mut InternTable,
    config: &'specification Config,
    capture_actions: bool,
}

fn collect_variables(
    name: &str,
    modules: &HashMap<&str, &Module>,
    visited: &mut HashSet<String>,
    variables: &mut Vec<String>,
) {
    if !visited.insert(name.to_owned()) {
        return;
    }
    let Some(module) = modules.get(name) else {
        return;
    };
    for extended in &module.extends {
        collect_variables(&extended.text, modules, visited, variables);
    }
    for unit in &module.units {
        if let Unit::Variables(names) = unit {
            for variable in names {
                variables.push(variable.text.clone());
            }
        }
    }
}

/// Lowers a spec read by `earnest_tla_syntax` into a program, with the constants the
/// configuration gives.
pub(crate) fn lower(
    specification: &Specification,
    config: &Config,
    table: &mut InternTable,
    strategy: crate::Strategy,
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
    let mut variables = Vec::new();
    let mut visited = HashSet::new();
    collect_variables(
        &specification.root.name.text,
        &modules,
        &mut visited,
        &mut variables,
    );
    variables.sort();
    variables.dedup();
    let root_name = specification.root.name.text.as_str();
    let mut lowerer = Lowerer {
        modules,
        module_templates: HashMap::new(),
        module_symbols: HashMap::new(),
        qualified_bodies: HashMap::new(),
        let_bodies: HashMap::new(),
        nested_templates: Vec::new(),
        extended_modules: HashSet::new(),
        root_constants_by_name: HashMap::new(),
        root_name,
        root_context: None,
        program: Program {
            theorems: HashSet::new(),
            constant_theorem_aliases: HashSet::new(),
            theorem_names: HashSet::new(),
            property_bodies: HashMap::new(),
            simulation_actions: crate::program::SimulationActions::None,
            reads_specification: false,
            action_sources: HashMap::new(),
            range_checks: Vec::new(),
            module_names: Vec::new(),
            action_ends: HashMap::new(),
            bound_ends: HashMap::new(),
            local_calls: HashMap::new(),
            variable_locations: HashMap::new(),
            argument_levels: specification.argument_levels().clone(),
            variables,
            definitions: Vec::new(),
            constants: Vec::new(),
            parameters: Vec::new(),
            instance_templates: Vec::new(),
            assumptions: Vec::new(),
            root_symbols: HashMap::new(),
            definition_overrides: HashMap::new(),
        },
        table,
        config,
        capture_actions: !config.postconditions.is_empty() || strategy.simulation().is_some(),
    };
    lowerer.module_template(root_name, ModuleMode::RootOrExtended)?;
    lowerer.populate_root_symbols();
    lowerer.apply_config_and_overrides()?;
    for &source in lowerer.program.definition_overrides.keys() {
        let (target, _) = lowerer.program.resolve_definition_index(source);
        if lowerer.program.definition_overrides.contains_key(&target) {
            return Err(Refusal::Unsupported(format!(
                "Circular configuration override of {}",
                lowerer.program.definitions[source].name
            )));
        }
    }
    lowerer.program.compute_constancy();
    lowerer.program.prepare_range_checks();
    if strategy.simulation().is_some() {
        lowerer.prepare_simulation_actions();
    }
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

fn parse_order<'specification>(
    specification: &'specification Specification,
    modules: &HashMap<&str, &'specification Module>,
) -> Vec<&'specification Module> {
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
        unit_dependencies(unit, &mut names);
    }
    names
}

fn unit_dependencies(unit: &Unit, names: &mut Vec<String>) {
    match unit {
        Unit::Instance(instance) => names.push(instance.module.text.clone()),
        Unit::Definition(definition) => match &definition.body {
            Defined::Operator { body, .. } | Defined::Function { body, .. } => {
                expression_dependencies(body, names);
            }
            Defined::Instance { instance, .. } => {
                names.push(instance.module.text.clone());
                for (_, expression) in &instance.substitutions {
                    expression_dependencies(expression, names);
                }
            }
            _ => {}
        },
        Unit::Assume(assumption) => expression_dependencies(&assumption.body, names),
        Unit::Module(inner) => names.extend(dependencies(inner)),
        _ => {}
    }
}

fn expression_dependencies(expression: &Expression, names: &mut Vec<String>) {
    match &expression.kind {
        ExpressionKind::Name(segments) => {
            for segment in segments {
                for argument in &segment.arguments {
                    expression_dependencies(argument, names);
                }
            }
        }
        ExpressionKind::Parens(inner)
        | ExpressionKind::Prefix(_, inner)
        | ExpressionKind::Postfix(_, inner)
        | ExpressionKind::Lambda(_, inner)
        | ExpressionKind::Label(_, _, inner) => expression_dependencies(inner, names),
        ExpressionKind::Infix(_, left, right)
        | ExpressionKind::Functions(left, right)
        | ExpressionKind::Square(left, right)
        | ExpressionKind::Angle(left, right)
        | ExpressionKind::Fair(_, left, right) => {
            expression_dependencies(left, names);
            expression_dependencies(right, names);
        }
        ExpressionKind::Product(items)
        | ExpressionKind::Bullets(_, items)
        | ExpressionKind::SetOf(items)
        | ExpressionKind::Tuple(items) => {
            for item in items {
                expression_dependencies(item, names);
            }
        }
        ExpressionKind::If(condition, then, otherwise) => {
            expression_dependencies(condition, names);
            expression_dependencies(then, names);
            expression_dependencies(otherwise, names);
        }
        ExpressionKind::Case(arms, other) => {
            for (condition, value) in arms {
                expression_dependencies(condition, names);
                expression_dependencies(value, names);
            }
            if let Some(other) = other {
                expression_dependencies(other, names);
            }
        }
        ExpressionKind::Let(units, body) => {
            for unit in units {
                unit_dependencies(unit, names);
            }
            expression_dependencies(body, names);
        }
        ExpressionKind::Quantified(_, bounds, body) | ExpressionKind::Function(bounds, body) => {
            for bound in bounds {
                if let Some(set) = &bound.set {
                    expression_dependencies(set, names);
                }
            }
            expression_dependencies(body, names);
        }
        ExpressionKind::Choose(bound, body) | ExpressionKind::Filter(bound, body) => {
            if let Some(set) = &bound.set {
                expression_dependencies(set, names);
            }
            expression_dependencies(body, names);
        }
        ExpressionKind::Image(body, bounds) => {
            expression_dependencies(body, names);
            for bound in bounds {
                if let Some(set) = &bound.set {
                    expression_dependencies(set, names);
                }
            }
        }
        ExpressionKind::Record(fields) | ExpressionKind::Records(fields) => {
            for (_, value) in fields {
                expression_dependencies(value, names);
            }
        }
        ExpressionKind::Except(function, changes) => {
            expression_dependencies(function, names);
            for change in changes {
                for selector in &change.path {
                    if let Selector::Index(indices) = selector {
                        for index in indices {
                            expression_dependencies(index, names);
                        }
                    }
                }
                expression_dependencies(&change.value, names);
            }
        }
        ExpressionKind::Apply(function, arguments) => {
            expression_dependencies(function, names);
            for argument in arguments {
                expression_dependencies(argument, names);
            }
        }
        ExpressionKind::Field(record, _) => expression_dependencies(record, names),
        _ => {}
    }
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
            Unit::Instance(instance) => {
                for (name, expression) in &instance.substitutions {
                    table.intern(&name.text);
                    intern_expression(expression, table);
                }
            }
            Unit::Theorem(theorem) => {
                if let earnest_tla_syntax::Statement::Formula(body) = &theorem.body {
                    intern_expression(body, table);
                }
            }
            Unit::Assume(assumption) => intern_expression(&assumption.body, table),
            Unit::Module(inner) => intern_names(inner, table),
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
        Defined::Instance {
            parameters,
            instance,
        } => {
            for parameter in parameters {
                table.intern(&parameter.name.text);
            }
            for (name, expression) in &instance.substitutions {
                table.intern(&name.text);
                intern_expression(expression, table);
            }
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
                match unit {
                    Unit::Definition(definition) => intern_definition(definition, table),
                    Unit::Instance(instance) => {
                        for (name, item) in &instance.substitutions {
                            table.intern(&name.text);
                            intern_expression(item, table);
                        }
                    }
                    _ => {}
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

enum ConfigValueKind {
    Value(Value),
    Table(OperatorTable),
}

struct CollectedConfigValues {
    global: HashMap<String, ConfigValueKind>,
    module: HashMap<(String, String), ConfigValueKind>,
}

impl Lowerer<'_> {
    fn lookup_template(&mut self, name: &str, mode: ModuleMode) -> Lowered<Rc<ModuleTemplate>> {
        if mode == ModuleMode::Instanced {
            for scope in self.nested_templates.iter().rev() {
                if let Some(template) = scope.get(name) {
                    return Ok(Rc::clone(template));
                }
            }
        }
        self.module_template(name, mode)
    }

    fn module_template(&mut self, name: &str, mode: ModuleMode) -> Lowered<Rc<ModuleTemplate>> {
        if let Some(template) = self.module_templates.get(name).cloned() {
            if mode == ModuleMode::RootOrExtended {
                self.promote_template_to_root(name, &template)?;
            }
            return Ok(template);
        }
        let Some(module) = self.modules.get(name).copied() else {
            return Err(Refusal::Unsupported(format!(
                "earnest can't find the module {name}"
            )));
        };
        let root_flag = if name == self.root_name {
            RootFlag::Root
        } else {
            RootFlag::NonRoot
        };
        let saved_nested = std::mem::take(&mut self.nested_templates);
        let result = self.lower_module_body(module, mode, root_flag, Context::new());
        self.nested_templates = saved_nested;
        let (template, full_context) = result?;
        self.module_symbols.insert(name.to_owned(), full_context);
        let template = Rc::new(template);
        self.module_templates
            .insert(name.to_owned(), Rc::clone(&template));
        Ok(template)
    }

    fn lower_submodule(
        &mut self,
        module: &Module,
        enclosing_context: &Context,
    ) -> Lowered<Rc<ModuleTemplate>> {
        let (template, full_context) = self.lower_module_body(
            module,
            ModuleMode::Instanced,
            RootFlag::NonRoot,
            enclosing_context.clone(),
        )?;
        self.module_symbols
            .insert(module.name.text.clone(), full_context);
        Ok(Rc::new(template))
    }

    fn lower_module_body(
        &mut self,
        module: &Module,
        mode: ModuleMode,
        root_flag: RootFlag,
        initial_context: Context,
    ) -> Lowered<(ModuleTemplate, Context)> {
        if mode == ModuleMode::RootOrExtended {
            self.extended_modules.insert(module.name.text.clone());
        }
        let module_index = self.program.module_names.len();
        self.program.module_names.push(module.name.text.clone());
        let mut builder = ModuleBuilder::new(mode, root_flag, module_index, initial_context);
        let mut extends_names = Vec::with_capacity(module.extends.len());
        for extended in &module.extends {
            extends_names.push(extended.text.clone());
            let extended_template = self.module_template(&extended.text, mode)?;
            for (symbol_name, symbol) in &extended_template.exported {
                let mut imported = symbol.clone();
                if root_flag == RootFlag::Root
                    && let Symbol::Instance(instance_symbol) = &mut imported
                    && instance_symbol.parameters.is_empty()
                    && instance_symbol.root_wrappers.is_empty()
                {
                    let mut wrapped = (**instance_symbol).clone();
                    let base_steps = wrapped.all_steps();
                    let mut wrappers = HashMap::new();
                    self.create_root_wrappers(
                        symbol_name,
                        &base_steps,
                        &wrapped.exports,
                        module_index,
                        Place::default(),
                        &mut wrappers,
                    );
                    wrapped.root_wrappers = wrappers;
                    imported = Symbol::Instance(Rc::new(wrapped));
                }
                builder
                    .context
                    .insert(symbol_name.clone(), imported.clone());
                builder.exported.insert(symbol_name.clone(), imported);
            }
            for parameter in &extended_template.parameters {
                builder.record_parameter(
                    &parameter.name,
                    parameter.arity,
                    parameter.kind,
                    &parameter.identities,
                );
            }
        }
        self.nested_templates.push(HashMap::new());
        let unit_result = (|| {
            for unit in &module.units {
                self.unit(unit, module, &mut builder)?;
            }
            Ok(())
        })();
        self.nested_templates.pop();
        unit_result?;
        if root_flag == RootFlag::Root {
            self.root_context = Some(builder.context.clone());
        }
        let template = ModuleTemplate {
            exported: builder.exported,
            parameters: builder.parameters,
            extends: extends_names,
            assumptions: builder.assumptions,
        };
        Ok((template, builder.context))
    }

    fn promote_template_to_root(&mut self, name: &str, template: &ModuleTemplate) -> Lowered<()> {
        if !self.extended_modules.insert(name.to_owned()) {
            return Ok(());
        }
        for extended_name in &template.extends {
            if let Some(extended_template) = self.module_templates.get(extended_name).cloned() {
                self.promote_template_to_root(extended_name, &extended_template)?;
            }
        }
        for parameter in &template.parameters {
            let fallback = match parameter.kind {
                ParameterKind::Constant => RootFallback::Constant(
                    self.ensure_root_constant(&parameter.name, parameter.arity),
                ),
                ParameterKind::Variable => {
                    RootFallback::Variable(self.ensure_root_variable(&parameter.name)?)
                }
            };
            for &identity in &parameter.identities {
                self.program.parameters[identity].root_fallback = Some(fallback);
            }
        }
        self.program
            .assumptions
            .extend(template.assumptions.iter().cloned());
        Ok(())
    }

    fn allocate_parameter(
        &mut self,
        name: &str,
        kind: ParameterKind,
        root_fallback: Option<RootFallback>,
    ) -> usize {
        self.program.parameters.push(ModuleParameter {
            variable: kind == ParameterKind::Variable,
            name: name.to_owned(),
            root_fallback,
        });
        self.program.parameters.len() - 1
    }

    fn ensure_root_constant(&mut self, name: &str, arity: usize) -> usize {
        if let Some(&index) = self.root_constants_by_name.get(name) {
            return index;
        }
        self.program.constants.push(ConstantNode {
            name: name.to_owned(),
            arity,
            assignment: None,
            override_definition: None,
        });
        let index = self.program.constants.len() - 1;
        self.root_constants_by_name.insert(name.to_owned(), index);
        index
    }

    fn ensure_root_variable(&self, name: &str) -> Lowered<usize> {
        self.program
            .variables
            .binary_search_by(|candidate| candidate.as_str().cmp(name))
            .ok()
            .ok_or_else(|| {
                Refusal::Unsupported(format!("earnest could not place the variable {name}"))
            })
    }

    fn wrap_root_definition(
        &mut self,
        wrapper_name: String,
        index: usize,
        parameters: &[usize],
        steps: Vec<InstanceStep>,
        module_index: usize,
        place: Place,
    ) -> usize {
        if self.program.theorems.contains(&index) {
            self.program.theorem_names.insert(wrapper_name.clone());
        }
        let signature = if let Some(open) = self.program.definitions[index].signature.find('(') {
            format!(
                "{wrapper_name}{}",
                &self.program.definitions[index].signature[open..]
            )
        } else {
            wrapper_name.clone()
        };
        let forwarded_arguments = parameters
            .iter()
            .enumerate()
            .map(|(position, arity)| {
                let depth = parameters.len() - 1 - position;
                if *arity == 0 {
                    Argument::Value(Node {
                        kind: NodeKind::Local(depth),
                        place,
                        module: module_index,
                    })
                } else {
                    Argument::Operator(OperatorReference::Callee(Callee::Local(depth)))
                }
            })
            .collect();
        let node = Node {
            kind: NodeKind::Instance {
                steps,
                target: InstanceTarget::Call {
                    callee: Callee::Definition(index),
                    arguments: forwarded_arguments,
                },
            },
            place,
            module: module_index,
        };
        self.program.definitions.push(DefinitionNode {
            name: wrapper_name,
            signature,
            parameters: parameters.to_vec(),
            body: DefinitionBody::Expression(node),
            constant: true,
        });
        self.program.definitions.len() - 1
    }

    fn wrap_root_function(
        &mut self,
        wrapper_name: String,
        index: usize,
        steps: Vec<InstanceStep>,
        module_index: usize,
        place: Place,
    ) -> usize {
        let node = Node {
            kind: NodeKind::Instance {
                steps,
                target: InstanceTarget::DefinedFunction(index),
            },
            place,
            module: module_index,
        };
        self.program.definitions.push(DefinitionNode {
            name: wrapper_name.clone(),
            signature: wrapper_name,
            parameters: Vec::new(),
            body: DefinitionBody::Expression(node),
            constant: true,
        });
        self.program.definitions.len() - 1
    }
}

struct RootWrapperContext<'prefix> {
    full_prefix: &'prefix str,
    relative_prefix: &'prefix str,
    module_index: usize,
    place: Place,
}

impl Lowerer<'_> {
    fn create_root_wrappers(
        &mut self,
        prefix: &str,
        base_steps: &[InstanceStep],
        exports: &Context,
        module_index: usize,
        place: Place,
        root_wrappers: &mut HashMap<String, usize>,
    ) {
        let wrapper_context = RootWrapperContext {
            full_prefix: prefix,
            relative_prefix: "",
            module_index,
            place,
        };
        self.create_root_wrappers_inner(&wrapper_context, base_steps, exports, root_wrappers);
    }

    fn create_root_wrappers_inner(
        &mut self,
        wrapper_context: &RootWrapperContext<'_>,
        base_steps: &[InstanceStep],
        exports: &Context,
        root_wrappers: &mut HashMap<String, usize>,
    ) {
        let mut sorted: Vec<(&String, &Symbol)> = exports.iter().collect();
        sorted.sort_by(|left, right| left.0.cmp(right.0));
        for (name, symbol) in sorted {
            let full_name = format!("{}!{name}", wrapper_context.full_prefix);
            let relative_name = if wrapper_context.relative_prefix.is_empty() {
                name.clone()
            } else {
                format!("{}!{name}", wrapper_context.relative_prefix)
            };
            match symbol {
                Symbol::Definition {
                    index,
                    parameters,
                    prefix_steps,
                } => {
                    let mut steps = base_steps.to_vec();
                    steps.extend(prefix_steps.iter().cloned());
                    let wrapper_index = self.wrap_root_definition(
                        full_name.clone(),
                        *index,
                        parameters,
                        steps,
                        wrapper_context.module_index,
                        wrapper_context.place,
                    );
                    root_wrappers.insert(relative_name, wrapper_index);
                    self.program
                        .root_symbols
                        .insert(full_name, RootSymbol::Definition(wrapper_index));
                }
                Symbol::Function {
                    index,
                    prefix_steps,
                } => {
                    let mut steps = base_steps.to_vec();
                    steps.extend(prefix_steps.iter().cloned());
                    let wrapper_index = self.wrap_root_function(
                        full_name.clone(),
                        *index,
                        steps,
                        wrapper_context.module_index,
                        wrapper_context.place,
                    );
                    root_wrappers.insert(relative_name, wrapper_index);
                    self.program
                        .root_symbols
                        .insert(full_name, RootSymbol::Definition(wrapper_index));
                }
                Symbol::Instance(nested) if nested.parameters.is_empty() => {
                    let mut steps = base_steps.to_vec();
                    steps.extend(nested.all_steps());
                    let nested_context = RootWrapperContext {
                        full_prefix: &full_name,
                        relative_prefix: &relative_name,
                        module_index: wrapper_context.module_index,
                        place: wrapper_context.place,
                    };
                    self.create_root_wrappers_inner(
                        &nested_context,
                        &steps,
                        &nested.exports,
                        root_wrappers,
                    );
                }
                _ => {}
            }
        }
    }

    fn populate_root_symbols(&mut self) {
        let Some(context) = self.root_context.take() else {
            return;
        };
        let mut entries: Vec<(String, Symbol)> = context.into_iter().collect();
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        for (name, symbol) in entries {
            match symbol {
                Symbol::Definition {
                    index,
                    parameters,
                    prefix_steps,
                } => {
                    if self.program.theorems.contains(&index) {
                        self.program.theorem_names.insert(name.clone());
                    }
                    let resolved = if prefix_steps.is_empty() {
                        index
                    } else {
                        self.wrap_root_definition(
                            name.clone(),
                            index,
                            &parameters,
                            prefix_steps,
                            0,
                            Place::default(),
                        )
                    };
                    self.program
                        .root_symbols
                        .insert(name, RootSymbol::Definition(resolved));
                }
                Symbol::Function {
                    index,
                    prefix_steps,
                } => {
                    let root_symbol = if prefix_steps.is_empty() {
                        RootSymbol::Function(index)
                    } else {
                        let wrapper_index = self.wrap_root_function(
                            name.clone(),
                            index,
                            prefix_steps,
                            0,
                            Place::default(),
                        );
                        RootSymbol::Definition(wrapper_index)
                    };
                    self.program.root_symbols.insert(name, root_symbol);
                }
                Symbol::Constant { index, .. } => {
                    self.program
                        .root_symbols
                        .insert(name, RootSymbol::Constant(index));
                }
                Symbol::Variable(index) => {
                    self.program
                        .root_symbols
                        .insert(name, RootSymbol::Variable(index));
                }
                Symbol::Parameter { identity, .. } => {
                    if let Some(fallback) = self.program.parameters[identity].root_fallback {
                        let root_symbol = match fallback {
                            RootFallback::Constant(index) => RootSymbol::Constant(index),
                            RootFallback::Variable(index) => RootSymbol::Variable(index),
                        };
                        self.program.root_symbols.insert(name, root_symbol);
                    }
                }
                Symbol::Instance(_) => {}
            }
        }
    }

    fn apply_config_and_overrides(&mut self) -> Lowered<()> {
        let collected = self.collect_config_values()?;
        for ((module_name, symbol_name), assigned) in collected.module {
            let Some(symbol) = self
                .module_symbols
                .get(&module_name)
                .and_then(|context| context.get(&symbol_name))
                .cloned()
            else {
                continue;
            };
            self.apply_config_value_to_symbol(&symbol, &symbol_name, assigned);
        }
        self.apply_module_overrides()?;
        for (&original, &qualified) in &self.qualified_bodies {
            if let Some(&replacement) = self.program.definition_overrides.get(&original) {
                self.program
                    .definition_overrides
                    .insert(qualified, replacement);
            }
        }
        self.apply_global_values(collected.global);
        self.apply_global_overrides()
    }

    fn collect_config_values(&mut self) -> Lowered<CollectedConfigValues> {
        let mut global_values: HashMap<String, ConfigValueKind> = HashMap::new();
        let mut module_values: HashMap<(String, String), ConfigValueKind> = HashMap::new();
        for constant in &self.config.constants {
            let value = self.config_value(&constant.value)?;
            let mut arguments = Vec::with_capacity(constant.arguments.len());
            for argument in &constant.arguments {
                arguments.push(self.config_value(argument)?);
            }
            if let Some(module_name) = &constant.module {
                Self::insert_config_value(
                    &mut module_values,
                    (module_name.clone(), constant.name.clone()),
                    &constant.name,
                    arguments,
                    value,
                )?;
            } else {
                Self::insert_config_value(
                    &mut global_values,
                    constant.name.clone(),
                    &constant.name,
                    arguments,
                    value,
                )?;
            }
        }
        Ok(CollectedConfigValues {
            global: global_values,
            module: module_values,
        })
    }

    fn apply_module_overrides(&mut self) -> Lowered<()> {
        for override_entry in &self.config.overrides {
            let Some(module_name) = &override_entry.module else {
                continue;
            };
            let Some(module_context) = self.module_symbols.get(module_name) else {
                return Err(Refusal::Tlc(vec![format!(
                    "Error: In the configuration file, the module name {module_name} is not a module in the specification."
                )]));
            };
            let Some(source_symbol) = module_context.get(&override_entry.name).cloned() else {
                return Err(Refusal::Tlc(vec![format!(
                    "Error: In the configuration file, the identifier {} does not appear in the specification.",
                    override_entry.name
                )]));
            };
            let Some((source_index, source_shape)) = self.module_override_source(&source_symbol)
            else {
                return Err(Refusal::Tlc(vec![format!(
                    "Error: In the configuration file, the identifier {} does not appear in the specification.",
                    override_entry.name
                )]));
            };
            let Some((target_index, target_shape)) =
                self.override_target(override_entry, None, source_shape)?
            else {
                continue;
            };
            if source_shape.incompatible_with(target_shape) {
                return Err(Refusal::Tlc(vec![format!(
                    "Error: The configuration file substitutes for {} with {} of different number of arguments.",
                    override_entry.name, override_entry.with
                )]));
            }
            self.program
                .definition_overrides
                .insert(source_index, target_index);
        }
        Ok(())
    }

    fn apply_global_values(&mut self, global_values: HashMap<String, ConfigValueKind>) {
        for (symbol_name, assigned) in global_values {
            let Some(root_symbol) = self.program.root_symbols.get(&symbol_name).copied() else {
                continue;
            };
            match root_symbol {
                RootSymbol::Constant(index) => {
                    self.program.constants[index].assignment = Some(match assigned {
                        ConfigValueKind::Value(value) => ConstantAssignment::Value(value),
                        ConfigValueKind::Table(table) => ConstantAssignment::OperatorTable(table),
                    });
                }
                RootSymbol::Definition(index) | RootSymbol::Function(index) => {
                    let synthetic =
                        self.synthesize_config_definition(&symbol_name, index, assigned);
                    self.program.definition_overrides.insert(index, synthetic);
                }
                RootSymbol::Variable(_) => {}
            }
        }
    }

    fn apply_global_overrides(&mut self) -> Lowered<()> {
        for override_entry in &self.config.overrides {
            if override_entry.module.is_some() {
                continue;
            }
            let Some(source) = self.program.root_symbols.get(&override_entry.name).copied() else {
                return Err(Refusal::Tlc(vec![format!(
                    "Error: In the configuration file, the identifier {} does not appear in the specification.",
                    override_entry.name
                )]));
            };
            let Some(source_shape) = self.symbol_shape(source) else {
                return Err(Refusal::Tlc(vec![format!(
                    "Error: In the configuration file, the identifier {} does not appear in the specification.",
                    override_entry.name
                )]));
            };
            let Some((target, target_shape)) =
                self.override_target(override_entry, Some(source), source_shape)?
            else {
                continue;
            };
            if source_shape.incompatible_with(target_shape) {
                return Err(Refusal::Tlc(vec![format!(
                    "Error: The configuration file substitutes for {} with {} of different number of arguments.",
                    override_entry.name, override_entry.with
                )]));
            }
            match source {
                RootSymbol::Constant(index) => {
                    self.program.constants[index].override_definition = Some(target);
                }
                RootSymbol::Definition(index) | RootSymbol::Function(index) => {
                    self.program.definition_overrides.insert(index, target);
                }
                RootSymbol::Variable(_) => {}
            }
        }
        Ok(())
    }

    fn insert_config_value<Key: Eq + std::hash::Hash>(
        map: &mut HashMap<Key, ConfigValueKind>,
        key: Key,
        name: &str,
        arguments: Vec<Value>,
        value: Value,
    ) -> Lowered<()> {
        if arguments.is_empty() {
            if let Some(ConfigValueKind::Table(_)) = map.get(&key) {
                return Err(Refusal::Tlc(vec![format!(
                    "Error: The arity of the operator {name} is inconsistent in the configuration file."
                )]));
            }
            map.insert(key, ConfigValueKind::Value(value));
            return Ok(());
        }
        match map.get_mut(&key) {
            None => {
                map.insert(
                    key,
                    ConfigValueKind::Table(OperatorTable {
                        arity: arguments.len(),
                        entries: vec![(arguments, value)],
                    }),
                );
            }
            Some(ConfigValueKind::Value(_)) => {
                return Err(Refusal::Tlc(vec![format!(
                    "Error: The arity of the operator {name} is inconsistent in the configuration file."
                )]));
            }
            Some(ConfigValueKind::Table(table)) => {
                if table.arity != arguments.len() {
                    return Err(Refusal::Tlc(vec![format!(
                        "Error: The arity of the operator {name} is inconsistent in the configuration file."
                    )]));
                }
                table.entries.push((arguments, value));
            }
        }
        Ok(())
    }

    fn apply_config_value_to_symbol(
        &mut self,
        symbol: &Symbol,
        name: &str,
        assigned: ConfigValueKind,
    ) {
        let index = match symbol {
            Symbol::Definition { index, .. } | Symbol::Function { index, .. } => *index,
            _ => return,
        };
        let synthetic = self.synthesize_config_definition(name, index, assigned);
        self.program.definition_overrides.insert(index, synthetic);
    }

    fn synthesize_config_definition(
        &mut self,
        name: &str,
        original_index: usize,
        assigned: ConfigValueKind,
    ) -> usize {
        let parameters = self.program.definitions[original_index].parameters.clone();
        let body = match assigned {
            ConfigValueKind::Value(value) => DefinitionBody::ConstantValue(value),
            ConfigValueKind::Table(table) => DefinitionBody::OperatorTable(table),
        };
        self.program.definitions.push(DefinitionNode {
            name: name.to_owned(),
            signature: format_arity_signature(name, parameters.len()),
            parameters,
            body,
            constant: true,
        });
        self.program.definitions.len() - 1
    }

    fn module_override_source(&self, symbol: &Symbol) -> Option<(usize, SymbolShape)> {
        match symbol {
            Symbol::Definition { index, .. } => {
                let definition = &self.program.definitions[*index];
                let shape = if matches!(definition.body, DefinitionBody::Function { .. }) {
                    SymbolShape::Function
                } else {
                    SymbolShape::Operator {
                        arity: definition.parameters.len(),
                    }
                };
                Some((*index, shape))
            }
            Symbol::Function { index, .. } => Some((*index, SymbolShape::Function)),
            Symbol::Constant { .. }
            | Symbol::Variable(_)
            | Symbol::Parameter { .. }
            | Symbol::Instance(_) => None,
        }
    }

    fn symbol_shape(&self, symbol: RootSymbol) -> Option<SymbolShape> {
        match symbol {
            RootSymbol::Constant(index) => Some(SymbolShape::Operator {
                arity: self.program.constants[index].arity,
            }),
            RootSymbol::Definition(index) => {
                let definition = &self.program.definitions[index];
                if matches!(definition.body, DefinitionBody::Function { .. }) {
                    Some(SymbolShape::Function)
                } else {
                    Some(SymbolShape::Operator {
                        arity: definition.parameters.len(),
                    })
                }
            }
            RootSymbol::Function(_) => Some(SymbolShape::Function),
            RootSymbol::Variable(_) => None,
        }
    }

    fn override_target(
        &mut self,
        override_entry: &earnest_tla_syntax::Override,
        source: Option<RootSymbol>,
        source_shape: SymbolShape,
    ) -> Lowered<Option<(usize, SymbolShape)>> {
        match self.program.root_symbols.get(&override_entry.with).copied() {
            Some(RootSymbol::Definition(index) | RootSymbol::Function(index)) => {
                let definition = &self.program.definitions[index];
                let shape = if matches!(definition.body, DefinitionBody::Function { .. }) {
                    SymbolShape::Function
                } else {
                    SymbolShape::Operator {
                        arity: definition.parameters.len(),
                    }
                };
                Ok(Some((index, shape)))
            }
            Some(RootSymbol::Constant(target_constant)) => {
                let target_shape = SymbolShape::Operator {
                    arity: self.program.constants[target_constant].arity,
                };
                if source_shape.incompatible_with(target_shape) {
                    return Err(Refusal::Tlc(vec![format!(
                        "Error: The configuration file substitutes for {} with {} of different number of arguments.",
                        override_entry.name, override_entry.with
                    )]));
                }
                if matches!(
                    source,
                    Some(RootSymbol::Constant(source_constant)) if source_constant == target_constant
                ) {
                    return Ok(None);
                }
                let arity = self.program.constants[target_constant].arity;
                let node = constant_override_node(target_constant, arity, override_entry.place);
                self.program.definitions.push(DefinitionNode {
                    name: override_entry.name.clone(),
                    signature: format_arity_signature(&override_entry.name, arity),
                    parameters: vec![0; arity],
                    body: DefinitionBody::Expression(node),
                    constant: true,
                });
                Ok(Some((self.program.definitions.len() - 1, target_shape)))
            }
            Some(RootSymbol::Variable(_)) => Err(Refusal::Tlc(vec![format!(
                "Error: The configuration file substitutes for {} with the undefined identifier {}.",
                override_entry.name, override_entry.with
            )])),
            None => {
                let Some(built_in) = BuiltIn::of_language(&override_entry.with) else {
                    return Err(Refusal::Tlc(vec![format!(
                        "Error: The configuration file substitutes for {} with the undefined identifier {}.",
                        override_entry.name, override_entry.with
                    )]));
                };
                let arity = built_in_arity(built_in);
                self.program.definitions.push(DefinitionNode {
                    name: override_entry.name.clone(),
                    signature: format_arity_signature(&override_entry.name, arity),
                    parameters: vec![0; arity],
                    body: DefinitionBody::BuiltIn(built_in),
                    constant: true,
                });
                Ok(Some((
                    self.program.definitions.len() - 1,
                    SymbolShape::Operator { arity },
                )))
            }
        }
    }

    fn unit(&mut self, unit: &Unit, module: &Module, builder: &mut ModuleBuilder) -> Lowered<()> {
        match unit {
            Unit::Constants(declared) => self.unit_constants(declared, builder),
            Unit::Variables(names) => self.unit_variables(names, builder)?,
            Unit::Recursive(declared) => {
                for operator in declared {
                    let index = self.reserve();
                    let symbol = Symbol::Definition {
                        index,
                        parameters: vec![0; operator.arity],
                        prefix_steps: Vec::new(),
                    };
                    builder.context.insert(operator.name.text.clone(), symbol);
                }
            }
            Unit::Definition(definition) => {
                let symbol = self.definition(
                    definition,
                    module,
                    builder.module_index,
                    builder.root_flag,
                    &builder.context,
                )?;
                if let Some(symbol) = symbol {
                    builder
                        .context
                        .insert(definition.name.text.clone(), symbol.clone());
                    if !definition.local {
                        builder
                            .exported
                            .insert(definition.name.text.clone(), symbol);
                    }
                }
            }
            Unit::Instance(instance) => {
                let imported =
                    self.unnamed_instance(instance, builder.module_index, &builder.context)?;
                for (symbol_name, symbol) in imported {
                    builder.context.insert(symbol_name.clone(), symbol.clone());
                    if !instance.local {
                        builder.exported.insert(symbol_name, symbol);
                    }
                }
            }
            Unit::Theorem(theorem) => self.unit_theorem(theorem, module, builder)?,
            Unit::Assume(assumption) if !assumption.axiom => {
                let mut scope = Scope {
                    context: &builder.context,
                    module: builder.module_index,
                    locals: Vec::new(),
                };
                let body = match self.expression(&mut scope, &assumption.body) {
                    Ok(body) => body,
                    Err(Refusal::Unsupported(message)) => Node {
                        kind: NodeKind::Unsupported(message),
                        place: assumption.body.place,
                        module: builder.module_index,
                    },
                    Err(refusal) => return Err(refusal),
                };
                let end = module
                    .spans
                    .get(&assumption.body.place)
                    .copied()
                    .unwrap_or(body.place);
                let node = AssumptionNode { end, body };
                builder.assumptions.push(node.clone());
                if builder.mode == ModuleMode::RootOrExtended {
                    self.program.assumptions.push(node);
                }
            }
            Unit::Module(inner) => {
                let submodule_template = self.lower_submodule(inner, &builder.context)?;
                if let Some(scope) = self.nested_templates.last_mut() {
                    scope.insert(inner.name.text.clone(), submodule_template);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn unit_theorem(
        &mut self,
        theorem: &earnest_tla_syntax::Theorem,
        module: &Module,
        builder: &mut ModuleBuilder,
    ) -> Lowered<()> {
        let Some(name) = &theorem.name else {
            return Ok(());
        };
        let symbol = if let earnest_tla_syntax::Statement::Formula(body) = &theorem.body {
            self.operator_definition(
                &name.text,
                &[],
                body,
                module,
                builder.module_index,
                &builder.context,
            )?
        } else {
            let index = self.reserve();
            self.program.definitions[index].name.clone_from(&name.text);
            self.program.definitions[index].body =
                DefinitionBody::Unsupported("ASSUME PROVE theorem".to_owned());
            Some(Symbol::Definition {
                index,
                parameters: Vec::new(),
                prefix_steps: Vec::new(),
            })
        };
        if let Some(symbol @ Symbol::Definition { index, .. }) = symbol {
            self.program.theorems.insert(index);
            builder.context.insert(name.text.clone(), symbol.clone());
            builder.exported.insert(name.text.clone(), symbol);
        }

        Ok(())
    }

    fn unit_constants(&mut self, declared: &[Declared], builder: &mut ModuleBuilder) {
        for constant in declared {
            let constant_index = match builder.mode {
                ModuleMode::RootOrExtended => {
                    Some(self.ensure_root_constant(&constant.name.text, constant.arity))
                }
                ModuleMode::Instanced => None,
            };
            let fallback = constant_index.map(RootFallback::Constant);
            let identity =
                self.allocate_parameter(&constant.name.text, ParameterKind::Constant, fallback);
            builder.record_parameter(
                &constant.name.text,
                constant.arity,
                ParameterKind::Constant,
                &[identity],
            );
            let symbol = match (builder.root_flag, constant_index) {
                (RootFlag::Root, Some(index)) => Symbol::Constant {
                    index,
                    parameters: vec![0; constant.arity],
                },
                _ => Symbol::Parameter {
                    identity,
                    arity: constant.arity,
                },
            };
            builder
                .context
                .insert(constant.name.text.clone(), symbol.clone());
            builder.exported.insert(constant.name.text.clone(), symbol);
        }
    }

    fn unit_variables(&mut self, names: &[Name], builder: &mut ModuleBuilder) -> Lowered<()> {
        for name in names {
            let variable_index = match builder.mode {
                ModuleMode::RootOrExtended => Some(self.ensure_root_variable(&name.text)?),
                ModuleMode::Instanced => None,
            };
            if let Some(index) = variable_index {
                self.program
                    .variable_locations
                    .insert(index, (builder.module_index, name.place));
            }
            let fallback = variable_index.map(RootFallback::Variable);
            let identity = self.allocate_parameter(&name.text, ParameterKind::Variable, fallback);
            builder.record_parameter(&name.text, 0, ParameterKind::Variable, &[identity]);
            let symbol = match (builder.root_flag, variable_index) {
                (RootFlag::Root, Some(index)) => Symbol::Variable(index),
                _ => Symbol::Parameter { identity, arity: 0 },
            };
            builder.context.insert(name.text.clone(), symbol.clone());
            builder.exported.insert(name.text.clone(), symbol);
        }
        Ok(())
    }

    fn instance_substitutions(
        &mut self,
        scope: &mut Scope<'_>,
        instance: &Instance,
        template: &ModuleTemplate,
    ) -> Lowered<Vec<(usize, Argument)>> {
        let mut explicit = HashMap::with_capacity(instance.substitutions.len());
        for (name, expression) in &instance.substitutions {
            let Some(parameter) = template
                .parameters
                .iter()
                .find(|candidate| candidate.name == name.text)
            else {
                return unsupported(
                    &format!("INSTANCE substitution for {}", name.text),
                    name.place,
                );
            };
            let argument = if parameter.arity == 0 {
                Argument::Value(self.expression(scope, expression)?)
            } else {
                Argument::Operator(self.operator_reference(scope, expression, parameter.arity)?)
            };
            explicit.insert(name.text.as_str(), argument);
        }
        let mut substitutions = Vec::new();
        for parameter in &template.parameters {
            let argument = match explicit.get(parameter.name.as_str()) {
                Some(argument) => argument.clone(),
                None => self.implicit_substitution(
                    scope,
                    &parameter.name,
                    parameter.arity,
                    instance.module.place,
                )?,
            };
            for &identity in &parameter.identities {
                substitutions.push((identity, argument.clone()));
            }
        }
        Ok(substitutions)
    }

    fn implicit_substitution(
        &mut self,
        scope: &mut Scope<'_>,
        name: &str,
        arity: usize,
        place: Place,
    ) -> Lowered<Argument> {
        if arity == 0 {
            let synthetic_name = Name {
                text: name.to_owned(),
                place,
            };
            return Ok(Argument::Value(self.name(
                scope,
                &synthetic_name,
                &[],
                place,
            )?));
        }
        let reference = Self::single_segment_operator_reference(scope, name, place)?;
        Ok(Argument::Operator(reference))
    }

    fn unnamed_instance(
        &mut self,
        instance: &Instance,
        module_index: usize,
        context: &Context,
    ) -> Lowered<Vec<(String, Symbol)>> {
        let template = self.lookup_template(&instance.module.text, ModuleMode::Instanced)?;
        let mut scope = Scope {
            context,
            module: module_index,
            locals: Vec::new(),
        };
        let substitutions = self.instance_substitutions(&mut scope, instance, &template)?;
        let template_index = self.program.instance_templates.len();
        self.program
            .instance_templates
            .push(InstanceTemplate { substitutions });
        let step = InstanceStep {
            source: InstanceSource::Static(template_index),
            arguments: Vec::new(),
        };
        let mut imported = Vec::with_capacity(template.exported.len());
        for (name, symbol) in &template.exported {
            let wrapped = match symbol {
                Symbol::Definition {
                    index,
                    parameters,
                    prefix_steps,
                } => {
                    let mut steps = Vec::with_capacity(1 + prefix_steps.len());
                    steps.push(step.clone());
                    steps.extend(prefix_steps.iter().cloned());
                    Symbol::Definition {
                        index: *index,
                        parameters: parameters.clone(),
                        prefix_steps: steps,
                    }
                }
                Symbol::Function {
                    index,
                    prefix_steps,
                } => {
                    let mut steps = Vec::with_capacity(1 + prefix_steps.len());
                    steps.push(step.clone());
                    steps.extend(prefix_steps.iter().cloned());
                    Symbol::Function {
                        index: *index,
                        prefix_steps: steps,
                    }
                }
                Symbol::Instance(nested) => {
                    let mut updated = (**nested).clone();
                    let mut steps = Vec::with_capacity(1 + updated.prefix_steps.len());
                    steps.push(step.clone());
                    steps.extend(updated.prefix_steps);
                    updated.prefix_steps = steps;
                    updated.root_wrappers.clear();
                    Symbol::Instance(Rc::new(updated))
                }
                Symbol::Constant { .. } | Symbol::Variable(_) | Symbol::Parameter { .. } => {
                    continue;
                }
            };
            imported.push((name.clone(), wrapped));
        }
        Ok(imported)
    }

    fn reserve(&mut self) -> usize {
        self.program.definitions.push(DefinitionNode {
            name: String::new(),
            signature: String::new(),
            parameters: Vec::new(),
            body: DefinitionBody::BuiltIn(BuiltIn::True),
            constant: true,
        });
        self.program.definitions.len() - 1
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
        root_flag: RootFlag,
        context: &Context,
    ) -> Lowered<Option<Symbol>> {
        let name = &definition.name.text;
        match &definition.body {
            Defined::Operator { parameters, body } => {
                self.operator_definition(name, parameters, body, module, module_index, context)
            }
            Defined::Function { bounds, body } => {
                self.function_definition_symbol(name, bounds, body, module_index, context)
            }
            Defined::Instance {
                parameters,
                instance,
            } => self.instance_definition(
                name,
                parameters,
                instance,
                module_index,
                root_flag,
                context,
            ),
            _ => unsupported("this definition", definition.name.place),
        }
    }

    fn operator_definition(
        &mut self,
        name: &str,
        parameters: &[Declared],
        body: &Expression,
        module: &Module,
        module_index: usize,
        context: &Context,
    ) -> Lowered<Option<Symbol>> {
        let arities: Vec<usize> = parameters.iter().map(|parameter| parameter.arity).collect();
        let reserved = match context.get(name) {
            Some(Symbol::Definition { index, .. }) if self.is_reserved(*index) => Some(*index),
            _ => None,
        };
        let lowered_body = if let Some(built_in) = BuiltIn::of_module(&module.name.text, name) {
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
            name: name.to_owned(),
            signature: definition_signature(name, parameters),
            parameters: arities.clone(),
            body: lowered_body,
            constant: true,
        };
        let index = if let Some(index) = reserved {
            self.program.definitions[index] = lowered;
            index
        } else {
            self.program.definitions.push(lowered);
            self.program.definitions.len() - 1
        };
        let mut source = body;
        while let ExpressionKind::Parens(inner) = &source.kind {
            source = inner;
        }
        if self.capture_actions
            && let Some(&end) = module.spans.get(&source.place)
        {
            self.program.action_sources.insert(
                index,
                crate::program::ActionSource {
                    start: source.place,
                    end,
                    parameters: parameters
                        .iter()
                        .map(|parameter| parameter.name.text.clone())
                        .collect(),
                },
            );
        }
        Ok(Some(Symbol::Definition {
            index,
            parameters: arities,
            prefix_steps: Vec::new(),
        }))
    }

    fn function_definition_symbol(
        &mut self,
        name: &str,
        bounds: &[Bound],
        body: &Expression,
        module_index: usize,
        context: &Context,
    ) -> Lowered<Option<Symbol>> {
        let reserved = match context.get(name) {
            Some(Symbol::Definition { index, .. }) if self.is_reserved(*index) => Some(*index),
            _ => None,
        };
        let index = reserved.unwrap_or_else(|| self.reserve());
        let mut own_context = context.clone();
        own_context.insert(
            name.to_owned(),
            Symbol::Function {
                index,
                prefix_steps: Vec::new(),
            },
        );
        let mut scope = Scope {
            context: &own_context,
            module: module_index,
            locals: Vec::new(),
        };
        let lowered = self.function_definition(&mut scope, bounds, body);
        let lowered_body = match lowered {
            Ok((bounds, body)) => {
                let kind = if reserved.is_some() || references_definition(&body, index) {
                    FunctionKind::Recursive
                } else {
                    FunctionKind::Plain
                };
                DefinitionBody::Function { kind, bounds, body }
            }
            Err(Refusal::Unsupported(message)) => DefinitionBody::Unsupported(message),
            Err(refusal) => return Err(refusal),
        };
        self.program.definitions[index] = DefinitionNode {
            name: name.to_owned(),
            signature: name.to_owned(),
            parameters: Vec::new(),
            body: lowered_body,
            constant: true,
        };
        Ok(Some(Symbol::Function {
            index,
            prefix_steps: Vec::new(),
        }))
    }

    fn named_exports(
        &mut self,
        template: &ModuleTemplate,
        placement: InstancePlacement,
    ) -> Rc<Context> {
        let bodies = match placement {
            InstancePlacement::Module => &mut self.qualified_bodies,
            InstancePlacement::Let => &mut self.let_bodies,
        };
        let mut exports = template.exported.clone();
        for name in self
            .config
            .overrides
            .iter()
            .filter(|entry| placement == InstancePlacement::Let || entry.module.is_none())
            .map(|entry| &entry.name)
            .chain(
                self.config
                    .constants
                    .iter()
                    .filter(|entry| placement == InstancePlacement::Let || entry.module.is_none())
                    .map(|entry| &entry.name),
            )
            .collect::<std::collections::BTreeSet<_>>()
        {
            let Some(Symbol::Definition { index, .. } | Symbol::Function { index, .. }) =
                exports.get_mut(name)
            else {
                continue;
            };
            let original = *index;
            *index = *bodies.entry(original).or_insert_with(|| {
                let qualified = self.program.definitions.len();
                self.program
                    .definitions
                    .push(self.program.definitions[original].clone());
                if let Some(source) = self.program.action_sources.get(&original).cloned() {
                    self.program.action_sources.insert(qualified, source);
                }
                if self.program.theorems.contains(&original) {
                    self.program.theorems.insert(qualified);
                }
                qualified
            });
        }
        Rc::new(exports)
    }

    fn instance_definition(
        &mut self,
        name: &str,
        parameters: &[Declared],
        instance: &earnest_tla_syntax::Instance,
        module_index: usize,
        root_flag: RootFlag,
        context: &Context,
    ) -> Lowered<Option<Symbol>> {
        let template = self.lookup_template(&instance.module.text, ModuleMode::Instanced)?;
        let mut scope = Scope {
            context,
            module: module_index,
            locals: Vec::new(),
        };
        for parameter in parameters {
            scope.push(&parameter.name.text, vec![0; parameter.arity]);
        }
        let substitutions = self.instance_substitutions(&mut scope, instance, &template)?;
        let template_index = self.program.instance_templates.len();
        self.program
            .instance_templates
            .push(InstanceTemplate { substitutions });
        let arities: Vec<usize> = parameters.iter().map(|parameter| parameter.arity).collect();
        let source = InstanceSource::Static(template_index);
        let exports = self.named_exports(&template, InstancePlacement::Module);
        let mut root_wrappers = HashMap::new();
        if root_flag == RootFlag::Root && arities.is_empty() {
            let base_steps = [InstanceStep {
                source,
                arguments: Vec::new(),
            }];
            self.create_root_wrappers(
                name,
                &base_steps,
                &exports,
                module_index,
                instance.module.place,
                &mut root_wrappers,
            );
        }
        Ok(Some(Symbol::Instance(Rc::new(InstanceSymbol {
            parameters: arities,
            source,
            prefix_steps: Vec::new(),
            exports,
            root_wrappers,
        }))))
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
        if let ExpressionKind::Function(_, body) | ExpressionKind::Filter(_, body) =
            &expression.kind
            && let Some(name) = self.program.module_names.get(scope.module)
            && let Some(module) = self.modules.get(name.as_str())
            && let Some(&end) = module.spans.get(&body.place)
        {
            self.program
                .bound_ends
                .insert((scope.module, body.place), end);
        }
        let kind = match &expression.kind {
            ExpressionKind::Name(segments) => return self.qualified_name(scope, segments, place),
            ExpressionKind::Number(text) => NodeKind::Number {
                value: number(text)?,
                written: text.clone(),
            },
            ExpressionKind::Text(text) => NodeKind::Literal(Value::String(self.table.intern(text))),
            ExpressionKind::Old => match scope.local_operator("@") {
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
                if bounds.iter().any(|bound| bound.set.is_none()) {
                    NodeKind::UnboundedQuantified { junction }
                } else {
                    let (bounds, count) = self.bounds(scope, bounds)?;
                    let body = self.boxed(scope, body)?;
                    scope.pop(count);
                    NodeKind::Quantified {
                        junction,
                        bounds,
                        body,
                    }
                }
            }
            ExpressionKind::Choose(bound, body) => {
                if bound.set.is_none() {
                    NodeKind::UnboundedChoose
                } else {
                    let (mut bounds, count) = self.bounds(scope, std::slice::from_ref(bound))?;
                    let body = self.boxed(scope, body)?;
                    scope.pop(count);
                    NodeKind::Choose {
                        bound: Box::new(bounds.remove(0)),
                        body,
                    }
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
            ExpressionKind::Postfix(operator, operand) => {
                if operator.text == "'" {
                    NodeKind::Prime(self.boxed(scope, operand)?)
                } else {
                    return self.operator_call(scope, &operator.text, &[operand], place);
                }
            }
            ExpressionKind::Square(action, subscript) => NodeKind::Square {
                action: self.boxed(scope, action)?,
                subscript: self.boxed(scope, subscript)?,
            },
            ExpressionKind::Angle(action, subscript) => NodeKind::Angle {
                action: self.boxed(scope, action)?,
                subscript: self.boxed(scope, subscript)?,
            },
            ExpressionKind::Fair(strong, subscript, action) => NodeKind::Fairness {
                kind: if *strong {
                    FairnessKind::Strong
                } else {
                    FairnessKind::Weak
                },
                subscript: self.boxed(scope, subscript)?,
                action: self.boxed(scope, action)?,
            },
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
                    .map_or_else(Place::default, |name| name.place);
                return unsupported("an unbounded quantifier", place);
            };
            lowered.push(BoundNode {
                names: bound.names.iter().map(|name| name.text.clone()).collect(),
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

    fn recursive_group(
        &mut self,
        scope: &mut Scope<'_>,
        declarations: &[Declared],
        remaining: &mut std::slice::Iter<'_, Unit>,
        place: Place,
    ) -> Lowered<LetDefinition> {
        for declaration in declarations {
            scope.push(&declaration.name.text, vec![0; declaration.arity]);
        }

        let mut group = Vec::new();
        for declaration in declarations {
            let Some(Unit::Definition(definition)) = remaining.next() else {
                return unsupported("a nonadjacent recursive LET declaration", place);
            };
            let Defined::Operator {
                parameters,
                body: expression,
            } = &definition.body
            else {
                return unsupported("a recursive LET declaration without an operator", place);
            };
            if definition.name.text != declaration.name.text
                || parameters.len() != declaration.arity
            {
                return unsupported("a reordered recursive LET declaration", place);
            }
            for parameter in parameters {
                scope.push(&parameter.name.text, vec![0; parameter.arity]);
            }
            let lowered = self.expression(scope, expression);
            scope.pop(parameters.len());
            group.push(lowered?);
        }
        Ok(LetDefinition {
            body: LetBody::Recursive(group),
        })
    }

    fn let_in(
        &mut self,
        scope: &mut Scope<'_>,
        units: &[Unit],
        body: &Expression,
    ) -> Lowered<NodeKind> {
        let mut definitions = Vec::new();
        let mut remaining = units.iter();
        let mut bindings = 0;
        while let Some(unit) = remaining.next() {
            if let Unit::Recursive(declarations) = unit {
                bindings += declarations.len();
                definitions.push(self.recursive_group(
                    scope,
                    declarations,
                    &mut remaining,
                    body.place,
                )?);
                continue;
            }
            bindings += 1;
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
                Defined::Instance {
                    parameters,
                    instance,
                } => {
                    let template =
                        self.lookup_template(&instance.module.text, ModuleMode::Instanced)?;
                    for parameter in parameters {
                        scope.push(&parameter.name.text, vec![0; parameter.arity]);
                    }
                    let substitutions = self.instance_substitutions(scope, instance, &template);
                    scope.pop(parameters.len());
                    definitions.push(LetDefinition {
                        body: LetBody::Instance {
                            substitutions: substitutions?,
                        },
                    });
                    let arities = parameters.iter().map(|parameter| parameter.arity).collect();
                    scope.push_instance(
                        &definition.name.text,
                        Rc::new(InstanceSymbol {
                            parameters: arities,
                            source: InstanceSource::Local(0),
                            prefix_steps: Vec::new(),
                            exports: self.named_exports(&template, InstancePlacement::Let),
                            root_wrappers: HashMap::new(),
                        }),
                    );
                }
                _ => return unsupported("this definition inside LET", body.place),
            }
        }
        let lowered_body = self.boxed(scope, body);
        scope.pop(bindings);
        Ok(NodeKind::Let {
            definitions,
            body: lowered_body?,
        })
    }

    fn prepare_simulation_actions(&mut self) {
        use crate::program::SimulationActions;
        let config = &self.config;
        if crate::program::uses_history(&self.program, None)
            || config
                .overrides
                .iter()
                .any(|item| matches!(item.with.as_str(), "TLCGet" | "TLCGetOrDefault"))
        {
            self.program.simulation_actions = SimulationActions::Records;
        }
        if config.postconditions.is_empty()
            && self.program.simulation_actions == SimulationActions::None
        {
            self.program.action_sources.clear();
        }
        if self.program.action_sources.is_empty() {
            return;
        }
        for (index, name) in self.program.module_names.iter().enumerate() {
            if let Some(module) = self.modules.get(name.as_str()) {
                self.program.action_ends.extend(
                    module
                        .spans
                        .iter()
                        .chain(&module.disjunct_ends)
                        .map(|(&place, &end)| ((index, place), end)),
                );
            }
        }
    }

    fn observe_register(&mut self, segments: &[Segment]) {
        use crate::program::SimulationActions;
        let Some(segment) = segments.last() else {
            return;
        };
        if !matches!(segment.name.text.as_str(), "TLCGet" | "TLCGetOrDefault") {
            return;
        }
        match segment.arguments.first().map(|expression| &expression.kind) {
            Some(ExpressionKind::Text(key)) if key == "spec" => {
                self.program.reads_specification = true;
            }
            Some(ExpressionKind::Text(key)) if key == "action" => {
                self.program.simulation_actions = SimulationActions::Records;
            }
            Some(ExpressionKind::Text(key))
                if matches!(key.as_str(), "stats" | "diameter")
                    && self.program.simulation_actions == SimulationActions::None =>
            {
                self.program.simulation_actions = SimulationActions::Names;
            }
            Some(ExpressionKind::Text(_) | ExpressionKind::Number(_)) => {}
            _ => {
                self.program.reads_specification = true;
                self.program.simulation_actions = SimulationActions::Records;
            }
        }
    }

    fn qualified_name(
        &mut self,
        scope: &mut Scope<'_>,
        segments: &[Segment],
        place: Place,
    ) -> Lowered<Node> {
        self.observe_register(segments);
        let Some((first, rest)) = segments.split_first() else {
            return unsupported("an empty name", place);
        };
        if rest.is_empty() {
            return self.name(scope, &first.name, &first.arguments, place);
        }
        let (first_source, first_instance) = Self::qualified_first_instance(scope, first, place)?;
        if let Some(node) =
            self.qualified_root_wrapper(scope, &first_instance, first, rest, place)?
        {
            return Ok(node);
        }
        let mut steps = Vec::new();
        steps.extend(first_instance.prefix_steps.iter().cloned());
        let first_arguments =
            self.arguments(scope, &first_instance.parameters, &first.arguments)?;
        steps.push(InstanceStep {
            source: first_source,
            arguments: first_arguments,
        });
        let mut current_exports = Rc::clone(&first_instance.exports);
        for (position, segment) in rest.iter().enumerate() {
            let symbol = Self::lookup_export(&current_exports, &segment.name.text);
            if position + 1 == rest.len() {
                return self.qualified_target(scope, steps, symbol, segment, place);
            }
            let Some(Symbol::Instance(next_instance)) = symbol else {
                return unsupported("a name through an instance", segment.name.place);
            };
            steps.extend(next_instance.prefix_steps.iter().cloned());
            let step_arguments =
                self.arguments(scope, &next_instance.parameters, &segment.arguments)?;
            steps.push(InstanceStep {
                source: next_instance.source,
                arguments: step_arguments,
            });
            current_exports = Rc::clone(&next_instance.exports);
        }
        unsupported("a name through an instance", place)
    }

    fn qualified_first_instance(
        scope: &Scope<'_>,
        first: &Segment,
        place: Place,
    ) -> Lowered<(InstanceSource, Rc<InstanceSymbol>)> {
        match scope.local(&first.name.text) {
            Some((depth, LocalKind::Instance(instance))) => {
                Ok((InstanceSource::Local(depth), instance))
            }
            Some((_, LocalKind::Operator { .. })) => {
                unsupported("a name through an instance", place)
            }
            None => match scope.context.get(&first.name.text) {
                Some(Symbol::Instance(instance)) => Ok((instance.source, Rc::clone(instance))),
                _ => unsupported("a name through an instance", place),
            },
        }
    }

    fn qualified_root_wrapper(
        &mut self,
        scope: &mut Scope<'_>,
        first_instance: &InstanceSymbol,
        first: &Segment,
        rest: &[Segment],
        place: Place,
    ) -> Lowered<Option<Node>> {
        if first_instance.root_wrappers.is_empty()
            || !first.arguments.is_empty()
            || !rest[..rest.len() - 1]
                .iter()
                .all(|segment| segment.arguments.is_empty())
        {
            return Ok(None);
        }
        let relative_key = rest
            .iter()
            .map(|segment| segment.name.text.as_str())
            .collect::<Vec<_>>()
            .join("!");
        let Some(&wrapper_index) = first_instance.root_wrappers.get(&relative_key) else {
            return Ok(None);
        };
        let Some(target_symbol) = Self::walk_instance_exports(&first_instance.exports, rest) else {
            return Ok(None);
        };
        let arguments = match target_symbol {
            Symbol::Definition { parameters, .. } => {
                let last_arguments = &rest[rest.len() - 1].arguments;
                self.arguments(scope, &parameters, last_arguments)?
            }
            _ => Vec::new(),
        };
        Ok(Some(Self::node(
            scope,
            NodeKind::Call {
                callee: Callee::Definition(wrapper_index),
                arguments,
            },
            place,
        )))
    }

    fn qualified_target(
        &mut self,
        scope: &mut Scope<'_>,
        mut steps: Vec<InstanceStep>,
        symbol: Option<Symbol>,
        segment: &Segment,
        place: Place,
    ) -> Lowered<Node> {
        match symbol {
            Some(Symbol::Definition {
                index,
                parameters,
                prefix_steps,
            }) => {
                steps.extend(prefix_steps);
                let arguments = self.arguments(scope, &parameters, &segment.arguments)?;
                Ok(Self::node(
                    scope,
                    NodeKind::Instance {
                        steps,
                        target: InstanceTarget::Call {
                            callee: Callee::Definition(index),
                            arguments,
                        },
                    },
                    place,
                ))
            }
            Some(Symbol::Function {
                index,
                prefix_steps,
            }) => {
                steps.extend(prefix_steps);
                Ok(Self::node(
                    scope,
                    NodeKind::Instance {
                        steps,
                        target: InstanceTarget::DefinedFunction(index),
                    },
                    place,
                ))
            }
            _ => unsupported("a name through an instance", segment.name.place),
        }
    }

    fn lookup_export(exports: &Context, name: &str) -> Option<Symbol> {
        exports
            .get(name)
            .or_else(|| exports.get(synonym(name)))
            .cloned()
    }

    fn walk_instance_exports(exports: &Context, segments: &[Segment]) -> Option<Symbol> {
        let (first, rest) = segments.split_first()?;
        let symbol = Self::lookup_export(exports, &first.name.text)?;
        if rest.is_empty() {
            return Some(symbol);
        }
        let Symbol::Instance(next_instance) = symbol else {
            return None;
        };
        Self::walk_instance_exports(&next_instance.exports, rest)
    }

    fn name(
        &mut self,
        scope: &mut Scope<'_>,
        name: &Name,
        arguments: &[Expression],
        place: Place,
    ) -> Lowered<Node> {
        if let Some((depth, parameters)) = scope.local_operator(&name.text) {
            if parameters.is_empty() && arguments.is_empty() {
                return Ok(Self::node(scope, NodeKind::Local(depth), place));
            }
            let arguments = self.arguments(scope, &parameters, arguments)?;
            self.program
                .local_calls
                .insert((scope.module, place), name.text.clone());
            let kind = NodeKind::Call {
                callee: Callee::Local(depth),
                arguments,
            };
            return Ok(Self::node(scope, kind, place));
        }
        let symbol = scope.context.get(&name.text).cloned();
        match symbol {
            Some(Symbol::Definition {
                index,
                parameters,
                prefix_steps,
            }) => {
                let arguments = self.arguments(scope, &parameters, arguments)?;
                let kind = if prefix_steps.is_empty() {
                    NodeKind::Call {
                        callee: Callee::Definition(index),
                        arguments,
                    }
                } else {
                    NodeKind::Instance {
                        steps: prefix_steps,
                        target: InstanceTarget::Call {
                            callee: Callee::Definition(index),
                            arguments,
                        },
                    }
                };
                Ok(Self::node(scope, kind, place))
            }
            Some(Symbol::Function {
                index,
                prefix_steps,
            }) => {
                let kind = if prefix_steps.is_empty() {
                    NodeKind::DefinedFunction(index)
                } else {
                    NodeKind::Instance {
                        steps: prefix_steps,
                        target: InstanceTarget::DefinedFunction(index),
                    }
                };
                Ok(Self::node(scope, kind, place))
            }
            Some(Symbol::Constant { index, parameters }) => {
                if arguments.is_empty() && parameters.is_empty() {
                    return Ok(Self::node(scope, NodeKind::Constant(index), place));
                }
                let arguments = self.arguments(scope, &parameters, arguments)?;
                let kind = NodeKind::Call {
                    callee: Callee::Constant(index),
                    arguments,
                };
                Ok(Self::node(scope, kind, place))
            }
            Some(Symbol::Parameter { identity, arity }) => {
                if arguments.is_empty() && arity == 0 {
                    return Ok(Self::node(scope, NodeKind::Parameter(identity), place));
                }
                let parameter_arities = vec![0; arity];
                let arguments = self.arguments(scope, &parameter_arities, arguments)?;
                let kind = NodeKind::Call {
                    callee: Callee::Parameter(identity),
                    arguments,
                };
                Ok(Self::node(scope, kind, place))
            }
            Some(Symbol::Variable(index)) => {
                Ok(Self::node(scope, NodeKind::Variable(index), place))
            }
            Some(Symbol::Instance(_)) => unsupported("an instance without a name after !", place),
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
                    self.operator_reference(scope, argument, *arity)?,
                ));
            }
        }
        Ok(lowered)
    }

    fn single_segment_operator_reference(
        scope: &Scope<'_>,
        text: &str,
        place: Place,
    ) -> Lowered<OperatorReference> {
        let text = synonym(text);
        if let Some((depth, _)) = scope.local_operator(text) {
            return Ok(OperatorReference::Callee(Callee::Local(depth)));
        }
        let unary: Option<fn(Box<Node>) -> NodeKind> = match text {
            "ENABLED" => Some(NodeKind::Enabled),
            "UNCHANGED" => Some(NodeKind::Unchanged),
            "[]" => Some(NodeKind::Always),
            "<>" => Some(NodeKind::Eventually),
            "'" => Some(NodeKind::Prime),
            _ => None,
        };
        if let Some(operator) = unary {
            let operand = Self::node(scope, NodeKind::Local(0), place);
            let body = Self::node(scope, operator(Box::new(operand)), place);
            return Ok(OperatorReference::Lambda(Box::new(body)));
        }
        if let Some(operator) = binary_operator(text) {
            let left = Self::node(scope, NodeKind::Local(1), place);
            let right = Self::node(scope, NodeKind::Local(0), place);
            let body = Self::node(scope, operator(Box::new(left), Box::new(right)), place);
            return Ok(OperatorReference::Lambda(Box::new(body)));
        }
        match scope.context.get(text) {
            Some(Symbol::Definition {
                index,
                prefix_steps,
                ..
            }) => {
                if prefix_steps.is_empty() {
                    Ok(OperatorReference::Callee(Callee::Definition(*index)))
                } else {
                    Ok(OperatorReference::Substituted {
                        steps: prefix_steps.clone(),
                        inner: Box::new(OperatorReference::Callee(Callee::Definition(*index))),
                        display_name: text.to_owned(),
                    })
                }
            }
            Some(Symbol::Constant { index, .. }) => {
                Ok(OperatorReference::Callee(Callee::Constant(*index)))
            }
            Some(Symbol::Parameter { identity, .. }) => {
                Ok(OperatorReference::Callee(Callee::Parameter(*identity)))
            }
            _ => match BuiltIn::of_language(text) {
                Some(built_in) => Ok(OperatorReference::Callee(Callee::BuiltIn(built_in))),
                None => unsupported("this operator argument", place),
            },
        }
    }

    fn forwarded_arguments(
        scope: &Scope<'_>,
        remaining: usize,
        count: usize,
        place: Place,
    ) -> Vec<Argument> {
        (remaining - count..remaining)
            .rev()
            .map(|depth| Argument::Value(Self::node(scope, NodeKind::Local(depth), place)))
            .collect()
    }

    fn instance_operator_arguments(
        &mut self,
        scope: &mut Scope<'_>,
        parameters: &[usize],
        segment: &Segment,
        remaining: &mut Option<usize>,
    ) -> Lowered<Vec<Argument>> {
        let Some(count) = remaining else {
            return self.arguments(scope, parameters, &segment.arguments);
        };
        if *count < parameters.len() {
            return unsupported("instance operator arity", segment.name.place);
        }
        let arguments =
            Self::forwarded_arguments(scope, *count, parameters.len(), segment.name.place);
        *count -= parameters.len();
        Ok(arguments)
    }

    fn forward_operator(
        scope: &Scope<'_>,
        steps: Vec<InstanceStep>,
        index: usize,
        count: usize,
        place: Place,
    ) -> OperatorReference {
        let arguments = Self::forwarded_arguments(scope, count, count, place);
        let body = Self::node(
            scope,
            NodeKind::Instance {
                steps,
                target: InstanceTarget::Call {
                    callee: Callee::Definition(index),
                    arguments,
                },
            },
            place,
        );
        OperatorReference::Lambda(Box::new(body))
    }

    fn operator_reference(
        &mut self,
        scope: &mut Scope<'_>,
        argument: &Expression,
        arity: usize,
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
                self.observe_register(segments);
                let Some((first, rest)) = segments.split_first() else {
                    return unsupported("this operator argument", argument.place);
                };
                if rest.is_empty() {
                    return Self::single_segment_operator_reference(
                        scope,
                        &first.name.text,
                        argument.place,
                    );
                }
                self.qualified_operator(scope, first, rest, argument.place, arity)
            }
            _ => unsupported("this operator argument", argument.place),
        }
    }

    fn qualified_operator(
        &mut self,
        scope: &mut Scope<'_>,
        first: &Segment,
        rest: &[Segment],
        place: Place,
        arity: usize,
    ) -> Lowered<OperatorReference> {
        let (first_source, first_instance) = Self::qualified_first_instance(scope, first, place)?;
        let mut remaining = (first.arguments.is_empty()
            && rest.iter().all(|segment| segment.arguments.is_empty()))
        .then_some(arity);
        if !first_instance.root_wrappers.is_empty() && remaining.is_some() {
            let relative_key = rest
                .iter()
                .map(|segment| segment.name.text.as_str())
                .collect::<Vec<_>>()
                .join("!");
            if let Some(&wrapper_index) = first_instance.root_wrappers.get(&relative_key) {
                return Ok(OperatorReference::Callee(Callee::Definition(wrapper_index)));
            }
        }
        let mut steps = Vec::new();
        steps.extend(first_instance.prefix_steps.iter().cloned());
        let first_arguments = self.instance_operator_arguments(
            scope,
            &first_instance.parameters,
            first,
            &mut remaining,
        )?;
        let first_step = steps.len();
        steps.push(InstanceStep {
            source: first_source,
            arguments: first_arguments,
        });
        let mut current_exports = Rc::clone(&first_instance.exports);
        for (position, segment) in rest.iter().enumerate() {
            let is_last = position + 1 == rest.len();
            let symbol = Self::lookup_export(&current_exports, &segment.name.text);
            if is_last {
                let Some(Symbol::Definition {
                    index,
                    prefix_steps,
                    parameters,
                }) = symbol
                else {
                    return unsupported("an operator through an instance", place);
                };
                steps.extend(prefix_steps);
                if let Some(count) = remaining
                    && count != arity
                {
                    if count != parameters.len() {
                        return unsupported("qualified operator arity", place);
                    }
                    if let InstanceSource::Local(depth) = &mut steps[first_step].source {
                        *depth += arity;
                    }
                    return Ok(Self::forward_operator(scope, steps, index, count, place));
                }
                let display_name = std::iter::once(first)
                    .chain(rest)
                    .map(|part| part.name.text.as_str())
                    .collect::<Vec<_>>()
                    .join("!");
                return Ok(OperatorReference::Substituted {
                    steps,
                    inner: Box::new(OperatorReference::Callee(Callee::Definition(index))),
                    display_name,
                });
            }
            let Some(Symbol::Instance(next_instance)) = symbol else {
                return unsupported("an operator through an instance", place);
            };
            steps.extend(next_instance.prefix_steps.iter().cloned());
            let step_arguments = self.instance_operator_arguments(
                scope,
                &next_instance.parameters,
                segment,
                &mut remaining,
            )?;
            steps.push(InstanceStep {
                source: next_instance.source,
                arguments: step_arguments,
            });
            current_exports = Rc::clone(&next_instance.exports);
        }
        unsupported("an operator through an instance", place)
    }

    fn operator_call(
        &mut self,
        scope: &mut Scope<'_>,
        symbol: &str,
        operands: &[&Expression],
        place: Place,
    ) -> Lowered<Node> {
        let owned: Vec<Expression> = operands.iter().map(|operand| (*operand).clone()).collect();
        let name = Name {
            text: symbol.to_owned(),
            place,
        };
        self.name(scope, &name, &owned, place)
    }

    fn prefix(
        &mut self,
        scope: &mut Scope<'_>,
        operator: &Name,
        operand: &Expression,
        place: Place,
    ) -> Lowered<Node> {
        let kind = match synonym(&operator.text) {
            "UNCHANGED" => NodeKind::Unchanged(self.boxed(scope, operand)?),
            "ENABLED" => NodeKind::Enabled(self.boxed(scope, operand)?),
            "[]" => NodeKind::Always(self.boxed(scope, operand)?),
            "<>" => NodeKind::Eventually(self.boxed(scope, operand)?),
            symbol => {
                let symbol = if symbol == "-" { "-." } else { symbol };
                return self.operator_call(scope, symbol, &[operand], place);
            }
        };
        Ok(Self::node(scope, kind, place))
    }

    fn infix(
        &mut self,
        scope: &mut Scope<'_>,
        operator: &Name,
        left: &Expression,
        right: &Expression,
        place: Place,
    ) -> Lowered<Node> {
        let symbol = synonym(&operator.text);
        let Some(operator) = binary_operator(symbol) else {
            return self.operator_call(scope, symbol, &[left, right], place);
        };
        let kind = operator(self.boxed(scope, left)?, self.boxed(scope, right)?);
        Ok(Self::node(scope, kind, place))
    }
}

impl InstanceSymbol {
    fn all_steps(&self) -> Vec<InstanceStep> {
        let mut steps = Vec::with_capacity(self.prefix_steps.len() + 1);
        steps.extend(self.prefix_steps.iter().cloned());
        steps.push(InstanceStep {
            source: self.source,
            arguments: Vec::new(),
        });
        steps
    }
}

/// The one spelling of an operator SANY gives several, as the standard modules define it.
type BinaryOperator = fn(Box<Node>, Box<Node>) -> NodeKind;

fn binary_operator(symbol: &str) -> Option<BinaryOperator> {
    match symbol {
        "/\\" => Some(NodeKind::And),
        "\\/" => Some(NodeKind::Or),
        "=>" => Some(NodeKind::Implies),
        "~>" => Some(NodeKind::LeadsTo),
        "\\cdot" => Some(NodeKind::ActionComposition),
        _ => None,
    }
}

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

pub(crate) fn number(text: &str) -> Lowered<i32> {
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
        return Err(Refusal::Tlc(vec![
            "Error: TLC can't handle real numbers.".to_owned(),
            text.to_owned(),
        ]));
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

fn built_in_arity(built_in: BuiltIn) -> usize {
    match built_in {
        BuiltIn::True | BuiltIn::False | BuiltIn::Booleans | BuiltIn::Strings => 0,
        BuiltIn::Not | BuiltIn::PowerSet | BuiltIn::BigUnion | BuiltIn::Domain => 1,
        _ => 2,
    }
}

#[derive(Clone, Copy)]
enum SymbolShape {
    Operator { arity: usize },
    Function,
}

impl SymbolShape {
    fn incompatible_with(self, target: SymbolShape) -> bool {
        match (self, target) {
            (
                SymbolShape::Operator { arity: source },
                SymbolShape::Operator {
                    arity: target_arity,
                },
            ) => source != target_arity,
            (SymbolShape::Operator { arity }, SymbolShape::Function)
            | (SymbolShape::Function, SymbolShape::Operator { arity }) => arity != 0,
            (SymbolShape::Function, SymbolShape::Function) => false,
        }
    }
}

fn constant_override_node(target_constant: usize, arity: usize, place: Place) -> Node {
    if arity == 0 {
        return Node {
            kind: NodeKind::Constant(target_constant),
            place,
            module: 0,
        };
    }
    let arguments = (0..arity)
        .rev()
        .map(|depth| {
            Argument::Value(Node {
                kind: NodeKind::Local(depth),
                place,
                module: 0,
            })
        })
        .collect();
    Node {
        kind: NodeKind::Call {
            callee: Callee::Constant(target_constant),
            arguments,
        },
        place,
        module: 0,
    }
}

fn definition_signature(name: &str, parameters: &[Declared]) -> String {
    if parameters.is_empty() {
        return name.to_owned();
    }
    let formatted: Vec<String> = parameters
        .iter()
        .map(|parameter| format_arity_signature(&parameter.name.text, parameter.arity))
        .collect();
    format!("{name}({})", formatted.join(", "))
}

fn format_arity_signature(name: &str, arity: usize) -> String {
    if arity == 0 {
        name.to_owned()
    } else {
        let blanks = vec!["_"; arity].join(", ");
        format!("{name}({blanks})")
    }
}
