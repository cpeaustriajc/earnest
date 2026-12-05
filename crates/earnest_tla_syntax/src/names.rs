use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::{
    Assumed, Bound, Defined, Definition, Expression, ExpressionKind, Instance, Module, Name, Place,
    Problem, Proof, ProofStep, Segment, Selector, Statement, StepBody, Unit, Usage,
};

type Resolved<T> = Result<T, Problem>;

const BUILT_IN: &[(&str, usize)] = &[
    ("TRUE", 0),
    ("FALSE", 0),
    ("BOOLEAN", 0),
    ("STRING", 0),
    ("=", 2),
    ("/=", 2),
    ("\\in", 2),
    ("\\notin", 2),
    ("/\\", 2),
    ("\\/", 2),
    ("~", 1),
    ("=>", 2),
    ("<=>", 2),
    ("\\subseteq", 2),
    ("\\cup", 2),
    ("\\cap", 2),
    ("\\", 2),
    ("SUBSET", 1),
    ("UNION", 1),
    ("DOMAIN", 1),
    ("'", 1),
    ("UNCHANGED", 1),
    ("ENABLED", 1),
    ("[]", 1),
    ("<>", 1),
    ("~>", 2),
    ("-+->", 2),
    ("\\cdot", 2),
];

const STANDARD_MODULES: &[(&str, &str)] = &[
    ("Bags", include_str!("../modules/Bags.tla")),
    ("FiniteSets", include_str!("../modules/FiniteSets.tla")),
    ("Integers", include_str!("../modules/Integers.tla")),
    ("Json", include_str!("../modules/Json.tla")),
    ("Naturals", include_str!("../modules/Naturals.tla")),
    (
        "Randomization",
        include_str!("../modules/Randomization.tla"),
    ),
    ("RealTime", include_str!("../modules/RealTime.tla")),
    ("Reals", include_str!("../modules/Reals.tla")),
    ("Sequences", include_str!("../modules/Sequences.tla")),
    ("TLC", include_str!("../modules/TLC.tla")),
    ("TLCExt", include_str!("../modules/TLCExt.tla")),
    ("Toolbox", include_str!("../modules/Toolbox.tla")),
];

/// The text of one of TLC's standard modules, such as `Naturals` or `TLC`, as TLC 1.8.0 ships it.
pub fn standard_module(name: &str) -> Option<&'static str> {
    STANDARD_MODULES
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, text)| *text)
}

/// A spec read with every module it names, each name resolved as SANY resolves it.
#[derive(Clone, Debug, PartialEq)]
pub struct Specification {
    /// The module the spec starts from: the first module of the file read.
    pub root: Module,
    /// Every other module the spec reaches through `EXTENDS` and `INSTANCE`, written at the top of
    /// a file, in the order each was first reached. Modules written inside another module are in
    /// that module's units.
    pub modules: Vec<Module>,
}

#[derive(Clone, Debug)]
enum Kind {
    BuiltIn,
    Constant,
    Variable,
    Definition,
    Recursive,
    Bound,
    Fact,
    Instance(Rc<Exports>),
}

#[derive(Clone, Debug)]
struct Symbol {
    kind: Kind,
    parameters: Vec<usize>,
    origin: usize,
    local: bool,
}

#[derive(Clone, Copy)]
enum Merge {
    Extends,
    Instance,
}

impl Symbol {
    fn is_parameter_of_module(&self) -> bool {
        matches!(self.kind, Kind::Constant | Kind::Variable)
    }

    fn is_operator_definition(&self) -> bool {
        matches!(
            self.kind,
            Kind::Definition | Kind::Recursive | Kind::Instance(_)
        )
    }

    fn is_fact(&self) -> bool {
        matches!(self.kind, Kind::Fact)
    }

    fn may_stand_beside(&self, imported: &Self, merge: Merge) -> bool {
        match merge {
            Merge::Extends => self.is_operator_definition() == imported.is_operator_definition(),
            Merge::Instance => {
                let same_operator = self.is_operator_definition()
                    && imported.is_operator_definition()
                    && self.parameters.len() == imported.parameters.len();
                let both_facts = self.is_fact() && imported.is_fact();
                same_operator || both_facts
            }
        }
    }
}

#[derive(Debug, Default)]
struct Exports {
    symbols: HashMap<String, Symbol>,
}

impl Exports {
    fn definitions(&self) -> impl Iterator<Item = (&String, &Symbol)> {
        self.symbols
            .iter()
            .filter(|(_, symbol)| !symbol.is_parameter_of_module())
    }

    fn parameters(&self) -> impl Iterator<Item = (&String, &Symbol)> {
        self.symbols
            .iter()
            .filter(|(_, symbol)| symbol.is_parameter_of_module())
    }
}

/// Reads a spec: the modules of `text`, every module they name, and the meaning of every name.
///
/// `load` gives the text of the file `<name>.tla` for a module name, from the spec's folder and
/// the library path, as SANY looks there first. A module it doesn't give is taken from TLC's
/// standard modules ([`standard_module`]).
///
/// # Errors
///
/// Gives the first [`Problem`]: a module that can't be parsed, a module that can't be found or
/// that names itself through others, a name used and never defined, a name defined twice, an
/// operator given the wrong number of arguments, or an `INSTANCE` that leaves a constant or
/// variable of its module without a value.
pub fn read(text: &str, load: &dyn Fn(&str) -> Option<String>) -> Result<Specification, Problem> {
    let mut modules = crate::parse(text)?;
    let root = modules.remove(0);
    let mut resolver = Resolver {
        load,
        written_beside: modules
            .into_iter()
            .map(|module| (module.name.text.clone(), module))
            .collect(),
        finished: HashMap::new(),
        reached: Vec::new(),
        in_progress: HashSet::new(),
        nested: Vec::new(),
        context: HashMap::new(),
        locals: Vec::new(),
        next_origin: 0,
    };
    resolver.in_progress.insert(root.name.text.clone());
    resolver.context = resolver.built_in_context();
    resolver
        .module(&root)
        .map_err(|problem| problem.in_module(&root.name.text))?;
    Ok(Specification {
        root,
        modules: resolver.reached,
    })
}

struct Resolver<'load> {
    load: &'load dyn Fn(&str) -> Option<String>,
    written_beside: HashMap<String, Module>,
    finished: HashMap<String, Rc<Exports>>,
    reached: Vec<Module>,
    in_progress: HashSet<String>,
    nested: Vec<HashMap<String, Rc<Exports>>>,
    context: HashMap<String, Symbol>,
    locals: Vec<(String, Symbol)>,
    next_origin: usize,
}

impl Resolver<'_> {
    fn origin(&mut self) -> usize {
        self.next_origin += 1;
        self.next_origin
    }

    fn built_in_context(&mut self) -> HashMap<String, Symbol> {
        let mut context = HashMap::new();
        for (name, arity) in BUILT_IN {
            let symbol = Symbol {
                kind: Kind::BuiltIn,
                parameters: vec![0; *arity],
                origin: self.origin(),
                local: true,
            };
            context.insert((*name).to_owned(), symbol);
        }
        context
    }

    fn module(&mut self, module: &Module) -> Resolved<Rc<Exports>> {
        for extended in &module.extends {
            let exports = self.module_named(extended)?;
            for (name, symbol) in &exports.symbols {
                let imported = Symbol {
                    local: false,
                    ..symbol.clone()
                };
                self.import(name, imported, extended.place, Merge::Extends)?;
            }
        }
        self.nested.push(HashMap::new());
        let resolved = self.units(&module.units);
        self.nested.pop();
        resolved?;
        let symbols = self
            .context
            .iter()
            .filter(|(_, symbol)| !symbol.local)
            .map(|(name, symbol)| (name.clone(), symbol.clone()))
            .collect();
        Ok(Rc::new(Exports { symbols }))
    }

    fn units(&mut self, units: &[Unit]) -> Resolved<()> {
        for unit in units {
            self.unit(unit)?;
        }
        Ok(())
    }

    fn unit(&mut self, unit: &Unit) -> Resolved<()> {
        match unit {
            Unit::Variables(names) => {
                for name in names {
                    self.declare_in_module(name, Kind::Variable, Vec::new())?;
                }
            }
            Unit::Constants(declared) => {
                for constant in declared {
                    let parameters = vec![0; constant.arity];
                    self.declare_in_module(&constant.name, Kind::Constant, parameters)?;
                }
            }
            Unit::Recursive(declared) => {
                for operator in declared {
                    let parameters = vec![0; operator.arity];
                    self.declare_in_module(&operator.name, Kind::Recursive, parameters)?;
                }
            }
            Unit::Definition(definition) => {
                let symbol = self.definition(definition)?;
                self.define_in_module(&definition.name, symbol)?;
            }
            Unit::Instance(instance) => {
                let exports = self.instance(instance)?;
                for (name, symbol) in exports.definitions() {
                    let imported = Symbol {
                        local: instance.local,
                        ..symbol.clone()
                    };
                    self.import(name, imported, instance.module.place, Merge::Instance)?;
                }
            }
            Unit::Assume(assumption) => {
                self.expression(&assumption.body)?;
                if let Some(name) = &assumption.name {
                    self.declare_in_module(name, Kind::Fact, Vec::new())?;
                }
            }
            Unit::Theorem(theorem) => {
                self.scoped(|resolver| resolver.statement(&theorem.body))?;
                if let Some(name) = &theorem.name {
                    self.declare_in_module(name, Kind::Fact, Vec::new())?;
                }
                if let Some(proof) = &theorem.proof {
                    self.scoped(|resolver| {
                        resolver.statement(&theorem.body)?;
                        resolver.proof(proof)
                    })?;
                }
            }
            Unit::Use(usage) => self.usage(usage)?,
            Unit::Module(inner) => {
                let saved_context = self.context.clone();
                self.in_progress.insert(inner.name.text.clone());
                let resolved = self.module(inner);
                self.in_progress.remove(&inner.name.text);
                self.context = saved_context;
                let exports = resolved.map_err(|problem| problem.in_module(&inner.name.text))?;
                if let Some(innermost) = self.nested.last_mut() {
                    innermost.insert(inner.name.text.clone(), exports);
                }
            }
        }
        Ok(())
    }

    fn module_named(&mut self, name: &Name) -> Resolved<Rc<Exports>> {
        for scope in self.nested.iter().rev() {
            if let Some(exports) = scope.get(&name.text) {
                return Ok(Rc::clone(exports));
            }
        }
        if let Some(exports) = self.finished.get(&name.text) {
            return Ok(Rc::clone(exports));
        }
        if self.in_progress.contains(&name.text) {
            return Err(Problem::at(
                format!(
                    "module `{}` names itself through the modules it names",
                    name.text
                ),
                name.place,
            ));
        }
        let module = match self.written_beside.remove(&name.text) {
            Some(module) => module,
            None => self.load_module(name)?,
        };
        let saved_context = std::mem::take(&mut self.context);
        let saved_locals = std::mem::take(&mut self.locals);
        let saved_nested = std::mem::take(&mut self.nested);
        self.context = self.built_in_context();
        self.in_progress.insert(name.text.clone());
        let resolved = self.module(&module);
        self.in_progress.remove(&name.text);
        self.context = saved_context;
        self.locals = saved_locals;
        self.nested = saved_nested;
        let exports = resolved.map_err(|problem| problem.in_module(&name.text))?;
        self.finished.insert(name.text.clone(), Rc::clone(&exports));
        self.reached.push(module);
        Ok(exports)
    }

    fn load_module(&mut self, name: &Name) -> Resolved<Module> {
        let text = match (self.load)(&name.text) {
            Some(text) => text,
            None => match standard_module(&name.text) {
                Some(text) => text.to_owned(),
                None => {
                    return Err(Problem::at(
                        format!("no file holds module `{}`", name.text),
                        name.place,
                    ));
                }
            },
        };
        let mut modules = crate::parse(&text).map_err(|problem| problem.in_module(&name.text))?;
        let module = modules.remove(0);
        if module.name.text != name.text {
            return Err(Problem::at(
                format!(
                    "the file of module `{}` holds module `{}`",
                    name.text, module.name.text
                ),
                name.place,
            ));
        }
        for sibling in modules {
            self.written_beside
                .entry(sibling.name.text.clone())
                .or_insert(sibling);
        }
        Ok(module)
    }

    fn instance(&mut self, instance: &Instance) -> Resolved<Rc<Exports>> {
        let exports = self.module_named(&instance.module)?;
        let mut substituted = HashSet::new();
        for (name, value) in &instance.substitutions {
            let Some(parameter) = exports.symbols.get(&name.text) else {
                return Err(Problem::at(
                    format!(
                        "`{}` is not a constant or variable of module `{}`",
                        name.text, instance.module.text
                    ),
                    name.place,
                ));
            };
            if !parameter.is_parameter_of_module() {
                return Err(Problem::at(
                    format!(
                        "`{}` is not a constant or variable of module `{}`",
                        name.text, instance.module.text
                    ),
                    name.place,
                ));
            }
            self.argument(value, parameter.parameters.len())?;
            substituted.insert(name.text.clone());
        }
        for (name, parameter) in exports.parameters() {
            if substituted.contains(name) {
                continue;
            }
            match self.lookup(name) {
                Some(found) if found.parameters.len() == parameter.parameters.len() => {}
                _ => {
                    return Err(Problem::at(
                        format!(
                            "`INSTANCE {}` gives no value to its `{name}`",
                            instance.module.text
                        ),
                        instance.module.place,
                    ));
                }
            }
        }
        let symbols = exports
            .definitions()
            .map(|(name, symbol)| (name.clone(), symbol.clone()))
            .collect();
        Ok(Rc::new(Exports { symbols }))
    }

    fn definition(&mut self, definition: &Definition) -> Resolved<Symbol> {
        let mark = self.locals.len();
        let resolved = self.definition_body(definition);
        self.locals.truncate(mark);
        let (kind, parameters) = resolved?;
        Ok(Symbol {
            kind,
            parameters,
            origin: self.origin(),
            local: definition.local,
        })
    }

    fn definition_body(&mut self, definition: &Definition) -> Resolved<(Kind, Vec<usize>)> {
        match &definition.body {
            Defined::Operator { parameters, body } => {
                for parameter in parameters {
                    self.bind(&parameter.name, vec![0; parameter.arity])?;
                }
                self.expression(body)?;
                let arities = parameters.iter().map(|parameter| parameter.arity).collect();
                Ok((Kind::Definition, arities))
            }
            Defined::Function { bounds, body } => {
                self.bind(&definition.name, Vec::new())?;
                self.bounds(bounds)?;
                self.expression(body)?;
                Ok((Kind::Definition, Vec::new()))
            }
            Defined::Instance {
                parameters,
                instance,
            } => {
                for parameter in parameters {
                    self.bind(&parameter.name, vec![0; parameter.arity])?;
                }
                let exports = self.instance(instance)?;
                let arities = parameters.iter().map(|parameter| parameter.arity).collect();
                Ok((Kind::Instance(exports), arities))
            }
        }
    }

    fn lookup(&self, name: &str) -> Option<&Symbol> {
        let local = self
            .locals
            .iter()
            .rev()
            .find(|(known, _)| known == name)
            .map(|(_, symbol)| symbol);
        local.or_else(|| self.context.get(name))
    }

    fn defined_twice(name: &Name) -> Problem {
        Problem::at(format!("`{}` is defined twice", name.text), name.place)
    }

    fn bind(&mut self, name: &Name, parameters: Vec<usize>) -> Resolved<()> {
        if self.lookup(&name.text).is_some() {
            return Err(Self::defined_twice(name));
        }
        let symbol = Symbol {
            kind: Kind::Bound,
            parameters,
            origin: self.origin(),
            local: true,
        };
        self.locals.push((name.text.clone(), symbol));
        Ok(())
    }

    fn declare_in_module(
        &mut self,
        name: &Name,
        kind: Kind,
        parameters: Vec<usize>,
    ) -> Resolved<()> {
        let symbol = Symbol {
            kind,
            parameters,
            origin: self.origin(),
            local: false,
        };
        self.define_in_module(name, symbol)
    }

    fn define_in_module(&mut self, name: &Name, symbol: Symbol) -> Resolved<()> {
        if !self.locals.is_empty() {
            return self.define_locally(name, symbol);
        }
        if let Some(existing) = self.context.get(&name.text) {
            let names_a_fact_again = existing.is_fact() && symbol.is_fact();
            if names_a_fact_again {
                return Ok(());
            }
            let fills_recursive = matches!(existing.kind, Kind::Recursive)
                && existing.parameters.len() == symbol.parameters.len();
            if !fills_recursive {
                return Err(Self::defined_twice(name));
            }
        }
        self.context.insert(name.text.clone(), symbol);
        Ok(())
    }

    fn define_locally(&mut self, name: &Name, symbol: Symbol) -> Resolved<()> {
        let existing_local = self
            .locals
            .iter()
            .rposition(|(known, _)| *known == name.text);
        if let Some(position) = existing_local {
            let fills_recursive = matches!(self.locals[position].1.kind, Kind::Recursive);
            if fills_recursive {
                self.locals[position].1 = symbol;
                return Ok(());
            }
            return Err(Self::defined_twice(name));
        }
        if self.context.contains_key(&name.text) {
            return Err(Self::defined_twice(name));
        }
        self.locals.push((name.text.clone(), symbol));
        Ok(())
    }

    fn import(&mut self, name: &str, symbol: Symbol, place: Place, merge: Merge) -> Resolved<()> {
        if let Some(existing) = self.context.get(name) {
            let same_origin = existing.origin == symbol.origin;
            if same_origin || existing.may_stand_beside(&symbol, merge) {
                return Ok(());
            }
            return Err(Problem::at(
                format!("`{name}` is defined twice, once by the module named here"),
                place,
            ));
        }
        self.context.insert(name.to_owned(), symbol);
        Ok(())
    }

    fn bounds(&mut self, bounds: &[Bound]) -> Resolved<()> {
        for bound in bounds {
            if let Some(set) = &bound.set {
                self.expression(set)?;
            }
        }
        for bound in bounds {
            for name in &bound.names {
                self.bind(name, Vec::new())?;
            }
        }
        Ok(())
    }

    fn scoped(&mut self, resolve: impl FnOnce(&mut Self) -> Resolved<()>) -> Resolved<()> {
        let mark = self.locals.len();
        let resolved = resolve(self);
        self.locals.truncate(mark);
        resolved
    }

    fn operator(&self, name: &Name, arguments: usize) -> Resolved<()> {
        let Some(symbol) = self.lookup(&name.text) else {
            return Err(Problem::at(
                format!("`{}` is not defined", name.text),
                name.place,
            ));
        };
        if symbol.parameters.len() != arguments {
            return Err(Self::wrong_arguments(name, symbol.parameters.len()));
        }
        Ok(())
    }

    fn wrong_arguments(name: &Name, wanted: usize) -> Problem {
        Problem::at(
            format!("`{}` takes {wanted} arguments", name.text),
            name.place,
        )
    }

    fn expression(&mut self, expression: &Expression) -> Resolved<()> {
        match &expression.kind {
            ExpressionKind::Name(segments) => self.name(segments),
            ExpressionKind::Parens(inner) => self.expression(inner),
            ExpressionKind::Prefix(name, operand) | ExpressionKind::Postfix(name, operand) => {
                self.operator(name, 1)?;
                self.expression(operand)
            }
            ExpressionKind::Infix(name, left, right) => {
                self.operator(name, 2)?;
                self.expression(left)?;
                self.expression(right)
            }
            ExpressionKind::Product(items)
            | ExpressionKind::Bullets(_, items)
            | ExpressionKind::SetOf(items)
            | ExpressionKind::Tuple(items) => self.expressions(items),
            ExpressionKind::If(condition, then, otherwise) => {
                self.expression(condition)?;
                self.expression(then)?;
                self.expression(otherwise)
            }
            ExpressionKind::Case(arms, other) => {
                for (condition, value) in arms {
                    self.expression(condition)?;
                    self.expression(value)?;
                }
                match other {
                    Some(other) => self.expression(other),
                    None => Ok(()),
                }
            }
            ExpressionKind::Let(units, body) => self.scoped(|resolver| {
                for unit in units {
                    resolver.let_unit(unit)?;
                }
                resolver.expression(body)
            }),
            ExpressionKind::Quantified(_, bounds, body)
            | ExpressionKind::Function(bounds, body) => self.scoped(|resolver| {
                resolver.bounds(bounds)?;
                resolver.expression(body)
            }),
            ExpressionKind::Choose(bound, body) | ExpressionKind::Filter(bound, body) => self
                .scoped(|resolver| {
                    resolver.bounds(std::slice::from_ref(bound))?;
                    resolver.expression(body)
                }),
            ExpressionKind::Image(value, bounds) => self.scoped(|resolver| {
                resolver.bounds(bounds)?;
                resolver.expression(value)
            }),
            ExpressionKind::Functions(domain, range) => {
                self.expression(domain)?;
                self.expression(range)
            }
            ExpressionKind::Record(fields) | ExpressionKind::Records(fields) => {
                for (_, value) in fields {
                    self.expression(value)?;
                }
                Ok(())
            }
            ExpressionKind::Except(function, changes) => {
                self.expression(function)?;
                for change in changes {
                    for selector in &change.path {
                        if let Selector::Index(indexes) = selector {
                            self.expressions(indexes)?;
                        }
                    }
                    self.expression(&change.value)?;
                }
                Ok(())
            }
            ExpressionKind::Apply(function, arguments) => {
                self.expression(function)?;
                self.expressions(arguments)
            }
            ExpressionKind::Field(record, _) => self.expression(record),
            ExpressionKind::Square(action, subscript)
            | ExpressionKind::Angle(action, subscript)
            | ExpressionKind::Fair(_, subscript, action) => {
                self.expression(action)?;
                self.expression(subscript)
            }
            ExpressionKind::Lambda(names, body) => self.scoped(|resolver| {
                for name in names {
                    resolver.bind(name, Vec::new())?;
                }
                resolver.expression(body)
            }),
            ExpressionKind::Label(_, _, body) => self.expression(body),
            _ => Ok(()),
        }
    }

    fn expressions(&mut self, expressions: &[Expression]) -> Resolved<()> {
        for expression in expressions {
            self.expression(expression)?;
        }
        Ok(())
    }

    fn let_unit(&mut self, unit: &Unit) -> Resolved<()> {
        match unit {
            Unit::Recursive(declared) => {
                for operator in declared {
                    let symbol = Symbol {
                        kind: Kind::Recursive,
                        parameters: vec![0; operator.arity],
                        origin: self.origin(),
                        local: true,
                    };
                    self.define_locally(&operator.name, symbol)?;
                }
                Ok(())
            }
            Unit::Definition(definition) => {
                let symbol = self.definition(definition)?;
                self.define_locally(&definition.name, symbol)
            }
            _ => Ok(()),
        }
    }

    fn name(&mut self, segments: &[Segment]) -> Resolved<()> {
        let first = &segments[0];
        let Some(mut symbol) = self.lookup(&first.name.text).cloned() else {
            return Err(Problem::at(
                format!("`{}` is not defined", first.name.text),
                first.name.place,
            ));
        };
        for (index, segment) in segments.iter().enumerate() {
            if index > 0 {
                let Kind::Instance(exports) = &symbol.kind else {
                    return self.subexpression_arguments(&segments[index..]);
                };
                let Some(next) = exports.symbols.get(&segment.name.text).cloned() else {
                    return Err(Problem::at(
                        format!("`{}` is not defined in that instance", segment.name.text),
                        segment.name.place,
                    ));
                };
                symbol = next;
            }
            let is_last = index + 1 == segments.len();
            let instance_with_more = matches!(symbol.kind, Kind::Instance(_)) && !is_last;
            if !is_last && !instance_with_more {
                self.arguments(&symbol, segment)?;
                return self.subexpression_arguments(&segments[index + 1..]);
            }
            self.arguments(&symbol, segment)?;
        }
        Ok(())
    }

    fn subexpression_arguments(&mut self, segments: &[Segment]) -> Resolved<()> {
        for segment in segments {
            self.expressions(&segment.arguments)?;
        }
        Ok(())
    }

    fn arguments(&mut self, symbol: &Symbol, segment: &Segment) -> Resolved<()> {
        if segment.arguments.len() != symbol.parameters.len() {
            return Err(Self::wrong_arguments(
                &segment.name,
                symbol.parameters.len(),
            ));
        }
        for (argument, arity) in segment.arguments.iter().zip(&symbol.parameters) {
            self.argument(argument, *arity)?;
        }
        Ok(())
    }

    fn argument(&mut self, argument: &Expression, arity: usize) -> Resolved<()> {
        if arity == 0 {
            return self.expression(argument);
        }
        match &argument.kind {
            ExpressionKind::Lambda(names, body) => {
                if names.len() != arity {
                    return Err(Problem::at(
                        format!("this LAMBDA must take {arity} arguments"),
                        argument.place,
                    ));
                }
                self.expression(&Expression {
                    kind: ExpressionKind::Lambda(names.clone(), body.clone()),
                    place: argument.place,
                })
            }
            ExpressionKind::Name(segments) => self.operator_named(segments, arity),
            _ => Err(Problem::at(
                format!("expected an operator of {arity} arguments"),
                argument.place,
            )),
        }
    }

    fn operator_named(&mut self, segments: &[Segment], arity: usize) -> Resolved<()> {
        let last = &segments[segments.len() - 1];
        if !last.arguments.is_empty() {
            return Err(Problem::at(
                format!("expected an operator of {arity} arguments"),
                last.name.place,
            ));
        }
        let first = &segments[0];
        let Some(mut symbol) = self.lookup(&first.name.text).cloned() else {
            return Err(Problem::at(
                format!("`{}` is not defined", first.name.text),
                first.name.place,
            ));
        };
        for segment in &segments[1..] {
            let Kind::Instance(exports) = &symbol.kind else {
                return Ok(());
            };
            let Some(next) = exports.symbols.get(&segment.name.text).cloned() else {
                return Err(Problem::at(
                    format!("`{}` is not defined in that instance", segment.name.text),
                    segment.name.place,
                ));
            };
            symbol = next;
        }
        if symbol.parameters.len() != arity {
            return Err(Self::wrong_arguments(&last.name, symbol.parameters.len()));
        }
        Ok(())
    }

    fn statement(&mut self, statement: &Statement) -> Resolved<()> {
        match statement {
            Statement::Formula(formula) => self.expression(formula),
            Statement::AssumeProve { assumptions, goal } => {
                for assumed in assumptions {
                    self.assumed(assumed)?;
                }
                self.expression(goal)
            }
        }
    }

    fn assumed(&mut self, assumed: &Assumed) -> Resolved<()> {
        match assumed {
            Assumed::Statement(statement) => self.scoped(|resolver| resolver.statement(statement)),
            Assumed::New { declared, set } => {
                if let Some(set) = set {
                    self.expression(set)?;
                }
                self.bind(&declared.name, vec![0; declared.arity])
            }
            Assumed::Definition(definition) => {
                let symbol = self.definition(definition)?;
                self.define_locally(&definition.name, symbol)
            }
        }
    }

    fn proof(&mut self, proof: &Proof) -> Resolved<()> {
        match proof {
            Proof::By(usage) => self.usage(usage),
            Proof::Steps(steps) => self.scoped(|resolver| {
                for step in steps {
                    resolver.step(step)?;
                }
                Ok(())
            }),
            Proof::Obvious | Proof::Omitted => Ok(()),
        }
    }

    fn step(&mut self, step: &ProofStep) -> Resolved<()> {
        if let StepBody::Assert(statement) = &step.body {
            return self.scoped(|resolver| {
                resolver.statement(statement)?;
                match &step.proof {
                    Some(inner) => resolver.proof(inner),
                    None => Ok(()),
                }
            });
        }
        if let StepBody::Pick { bounds, body } = &step.body {
            return self.pick(bounds, body, step.proof.as_ref());
        }
        self.step_body(&step.body)?;
        match &step.proof {
            Some(inner) => self.proof(inner),
            None => Ok(()),
        }
    }

    fn pick(&mut self, bounds: &[Bound], body: &Expression, proof: Option<&Proof>) -> Resolved<()> {
        self.scoped(|resolver| {
            resolver.bounds(bounds)?;
            resolver.expression(body)
        })?;
        if let Some(proof) = proof {
            self.proof(proof)?;
        }
        for bound in bounds {
            for name in &bound.names {
                self.bind(name, Vec::new())?;
            }
        }
        Ok(())
    }

    fn step_body(&mut self, body: &StepBody) -> Resolved<()> {
        match body {
            StepBody::Assert(statement) | StepBody::Suffices(statement) => {
                self.statement(statement)
            }
            StepBody::Case(expression) | StepBody::Have(expression) => self.expression(expression),
            StepBody::Pick { bounds, body } => self.pick(bounds, body, None),
            StepBody::Take(bounds) => self.bounds(bounds),
            StepBody::Witness(expressions) => self.expressions(expressions),
            StepBody::Define(definitions) => {
                for definition in definitions {
                    let symbol = self.definition(definition)?;
                    self.define_locally(&definition.name, symbol)?;
                }
                Ok(())
            }
            StepBody::Use(usage) => self.usage(usage),
            StepBody::Instance(instance) => {
                let exports = self.instance(instance)?;
                for (name, symbol) in exports.definitions() {
                    if self.lookup(name).is_none() {
                        self.locals.push((name.clone(), symbol.clone()));
                    }
                }
                Ok(())
            }
            StepBody::Qed => Ok(()),
        }
    }

    fn usage(&mut self, usage: &Usage) -> Resolved<()> {
        for fact in &usage.facts {
            self.fact(fact)?;
        }
        for definition in &usage.definitions {
            self.fact(definition)?;
        }
        Ok(())
    }

    fn fact(&mut self, fact: &Expression) -> Resolved<()> {
        if let ExpressionKind::Name(segments) = &fact.kind {
            let all_bare = segments.iter().all(|segment| segment.arguments.is_empty());
            if all_bare {
                let first = &segments[0];
                if self.lookup(&first.name.text).is_none() {
                    return Err(Problem::at(
                        format!("`{}` is not defined", first.name.text),
                        first.name.place,
                    ));
                }
                return Ok(());
            }
        }
        self.expression(fact)
    }
}
