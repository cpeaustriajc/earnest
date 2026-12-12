use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use crate::levels::{
    ACTION_LEVEL, Application, CONSTANT_LEVEL, Levels, OperatorLevels, STATE_LEVEL, Substitution,
    TEMPORAL_LEVEL, apply, apply_parameter, built_in_operator, level_error,
};
use crate::{
    Assumed, Bound, Change, Defined, Definition, Expression, ExpressionKind, Instance, Module,
    Name, Place, Problem, Proof, ProofStep, Quantifier, Segment, Selector, Statement, StepBody,
    Unit, Usage,
};

type Resolved<T> = Result<T, Problem>;
#[derive(Clone, Copy, PartialEq, Eq)]
enum StatementScope {
    TopLevel,
    Nested,
}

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
    ("_Possible", include_str!("../modules/_Possible.tla")),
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
    /// Every other top-level module reached through `EXTENDS` or `INSTANCE`, in the order first
    /// reached.
    pub modules: Vec<Module>,
    levels: HashMap<String, u8>,
    argument_levels: HashMap<Place, u8>,
}

impl Specification {
    /// Semantic levels of root value arguments by position, excluding parentheses.
    /// An argument can still depend on formal parameters or locally bound names.
    #[must_use]
    pub fn argument_levels(&self) -> &HashMap<Place, u8> {
        &self.argument_levels
    }

    /// Semantic level of a root operator, from 0 (constant) through 3 (temporal).
    #[must_use]
    pub fn operator_level(&self, name: &str) -> Option<u8> {
        self.levels.get(name).copied()
    }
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
    levels: Rc<OperatorLevels>,
}

#[derive(Clone, Copy)]
enum Merge {
    Extends,
    Instance,
}

impl Symbol {
    fn declared_level(&self) -> u8 {
        match self.kind {
            Kind::Variable => STATE_LEVEL,
            _ => CONSTANT_LEVEL,
        }
    }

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
    formals: Vec<usize>,
    symbols: HashMap<String, Symbol>,
    constant_module: bool,
    constraints: BTreeMap<usize, u8>,
}

impl Exports {
    fn substituted(
        &self,
        formals: Vec<usize>,
        substitution: &Substitution,
        place: Place,
        cache: &mut HashMap<*const Self, Rc<Self>>,
    ) -> Resolved<Rc<Self>> {
        let mut symbols = HashMap::new();
        for (name, symbol) in self.definitions() {
            let mut instanced = symbol.clone();
            instanced.levels = Rc::new(symbol.levels.substituted(substitution, name, place)?);
            if let Kind::Instance(inner) = &symbol.kind {
                let key = Rc::as_ptr(inner);
                let nested = if let Some(known) = cache.get(&key) {
                    Rc::clone(known)
                } else {
                    let nested =
                        inner.substituted(inner.formals.clone(), substitution, place, cache)?;
                    cache.insert(key, Rc::clone(&nested));
                    nested
                };
                instanced.kind = Kind::Instance(nested);
            }
            symbols.insert(name.clone(), instanced);
        }
        Ok(Rc::new(Self {
            formals,
            symbols,
            constant_module: self.constant_module,
            constraints: BTreeMap::new(),
        }))
    }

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
/// Gives the first [`Problem`]: a module that can't be parsed, can't be found or names itself
/// through others, or a name that SANY refuses.
pub fn read(text: &str, load: &dyn Fn(&str) -> Option<String>) -> Result<Specification, Problem> {
    let mut modules = crate::parse(text)?;
    let mut root = modules.remove(0);
    let mut resolver = Resolver {
        load,
        written_beside: modules
            .into_iter()
            .map(|module| (module.name.text.clone(), module))
            .collect(),
        finished: HashMap::new(),
        expanded: HashSet::new(),
        reached: Vec::new(),
        argument_levels: HashMap::new(),
        in_progress: HashSet::new(),
        nested: Vec::new(),
        context: HashMap::new(),
        locals: Vec::new(),
        next_origin: 0,
        recursive_level_steps: 0,
        facts: Levels::default(),
        constant_identities: HashSet::new(),
        old_values: Vec::new(),
        labels_restricted: false,
    };
    resolver.in_progress.insert(root.name.text.clone());
    resolver.context = resolver.built_in_context();
    if text.contains('!') {
        crate::selectors::expand(&mut root, &mut resolver);
    }
    resolver.expand_dependencies(&root);
    let exports = resolver
        .module(&root)
        .map_err(|problem| problem.in_module(&root.name.text))?;
    Ok(Specification {
        root,
        modules: resolver.reached,
        argument_levels: resolver.argument_levels,
        levels: exports
            .symbols
            .iter()
            .map(|(name, symbol)| {
                (
                    name.clone(),
                    symbol.levels.level.max(symbol.declared_level()),
                )
            })
            .collect(),
    })
}

struct Resolver<'load> {
    load: &'load dyn Fn(&str) -> Option<String>,
    written_beside: HashMap<String, Module>,
    finished: HashMap<String, Rc<Exports>>,
    expanded: HashSet<String>,
    reached: Vec<Module>,
    argument_levels: HashMap<Place, u8>,
    in_progress: HashSet<String>,
    nested: Vec<HashMap<String, Rc<Exports>>>,
    context: HashMap<String, Symbol>,
    locals: Vec<(String, Symbol)>,
    next_origin: usize,
    recursive_level_steps: usize,
    facts: Levels,
    constant_identities: HashSet<usize>,
    old_values: Vec<Levels>,
    labels_restricted: bool,
}

impl Resolver<'_> {
    fn origin(&mut self) -> usize {
        self.next_origin += 1;
        self.next_origin
    }

    fn built_in_context(&mut self) -> HashMap<String, Symbol> {
        let mut context = HashMap::new();
        for (name, arity) in BUILT_IN {
            let levels =
                built_in_operator(name, *arity).unwrap_or_else(|| OperatorLevels::constant(*arity));
            let symbol = Symbol {
                kind: Kind::BuiltIn,
                parameters: vec![0; *arity],
                origin: self.origin(),
                local: true,
                levels: Rc::new(levels),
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
        let saved_facts = std::mem::take(&mut self.facts);
        let restricted = std::mem::take(&mut self.labels_restricted);
        let resolved = self.units(&module.units);
        self.labels_restricted = restricted;
        let facts = std::mem::replace(&mut self.facts, saved_facts);
        self.nested.pop();
        resolved?;
        let constant_module = self.is_constant_module(&facts);
        let mut module_levels = Levels::default();
        module_levels.add_constraints(&facts);
        for symbol in self.context.values() {
            match symbol.kind {
                Kind::Constant if !constant_module => {
                    module_levels.constrain(symbol.origin, CONSTANT_LEVEL);
                }
                Kind::Definition | Kind::Recursive => {
                    module_levels.add_constraints(&symbol.levels.as_argument());
                }
                _ => {}
            }
        }
        let symbols = self
            .context
            .iter()
            .filter(|(_, symbol)| !symbol.local)
            .map(|(name, symbol)| (name.clone(), symbol.clone()))
            .collect();
        Ok(Rc::new(Exports {
            formals: Vec::new(),
            symbols,
            constant_module,
            constraints: module_levels.constraints,
        }))
    }

    fn is_constant_module(&self, facts: &Levels) -> bool {
        if facts.level != CONSTANT_LEVEL {
            return false;
        }
        for symbol in self.context.values() {
            match symbol.kind {
                Kind::Variable => return false,
                Kind::Definition | Kind::Recursive if symbol.levels.level != CONSTANT_LEVEL => {
                    return false;
                }
                _ => {}
            }
        }
        true
    }

    fn record_assumption(&mut self, levels: &Levels) {
        self.facts.level = self.facts.level.max(levels.level);
        for identity in &levels.parameters {
            if self.constant_identities.contains(identity) {
                self.facts.constrain(*identity, ACTION_LEVEL);
            }
        }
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
                    let identity =
                        self.declare_in_module(&constant.name, Kind::Constant, parameters)?;
                    self.constant_identities.insert(identity);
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
                let exports = self.instance(instance, Vec::new())?;
                for (name, symbol) in exports.definitions() {
                    let imported = Symbol {
                        local: instance.local,
                        ..symbol.clone()
                    };
                    self.import(name, imported, instance.module.place, Merge::Instance)?;
                }
            }
            Unit::Assume(assumption) => {
                let levels = self.expression(&assumption.body)?;
                if levels.level != CONSTANT_LEVEL {
                    return Err(level_error(
                        &format!(
                            "an assumption must be a constant formula, and this one has level {}",
                            levels.level
                        ),
                        assumption.body.place,
                    ));
                }
                self.record_assumption(&levels);
                if let Some(name) = &assumption.name {
                    self.declare_in_module(name, Kind::Fact, Vec::new())?;
                }
            }
            Unit::Theorem(theorem) => {
                let levels = self.scoped(|resolver| resolver.statement(&theorem.body))?;
                self.facts.level = self.facts.level.max(levels.level);
                if let Some(name) = &theorem.name {
                    self.declare_in_module(name, Kind::Fact, Vec::new())?;
                    if let Some(symbol) = self.context.get_mut(&name.text) {
                        symbol.levels = Rc::new(OperatorLevels::of_definition(&levels, &[]));
                    }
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

    fn expand_dependencies(&mut self, root: &Module) {
        let mut pending = crate::selectors::dependencies(root);
        while let Some(name) = pending.pop() {
            if self.in_progress.contains(&name.text) || !self.expanded.insert(name.text.clone()) {
                continue;
            }
            let Some(mut module) = self
                .written_beside
                .remove(&name.text)
                .or_else(|| self.load_module(&name).ok())
            else {
                self.expanded.remove(&name.text);
                continue;
            };
            self.in_progress.insert(name.text.clone());
            crate::selectors::expand(&mut module, self);
            self.in_progress.remove(&name.text);
            pending.extend(crate::selectors::dependencies(&module));
            self.written_beside.insert(name.text, module);
        }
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
        let mut module = match self.written_beside.remove(&name.text) {
            Some(module) => module,
            None => self.load_module(name)?,
        };
        let saved_context = std::mem::take(&mut self.context);
        let saved_locals = std::mem::take(&mut self.locals);
        let saved_nested = std::mem::take(&mut self.nested);
        self.context = self.built_in_context();
        self.in_progress.insert(name.text.clone());
        if !self.expanded.contains(&name.text) {
            crate::selectors::expand(&mut module, self);
        }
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

    fn instance(&mut self, instance: &Instance, formals: Vec<usize>) -> Resolved<Rc<Exports>> {
        let exports = self.module_named(&instance.module)?;
        let mut substitution = Substitution {
            constant_module: exports.constant_module,
            ..Substitution::default()
        };
        let mut substituted = HashSet::new();
        for (name, value) in &instance.substitutions {
            let parameter = exports.symbols.get(&name.text);
            let Some(parameter) = parameter.filter(|parameter| parameter.is_parameter_of_module())
            else {
                return Err(Problem::at(
                    format!(
                        "`{}` is not a constant or variable of module `{}`",
                        name.text, instance.module.text
                    ),
                    name.place,
                ));
            };
            let levels = self.argument(value, parameter.parameters.len())?;
            Self::check_substitution(instance, &exports, &name.text, parameter, &levels)?;
            substitution.replace(parameter.origin, parameter.declared_level(), levels);
            substituted.insert(name.text.clone());
        }
        for (name, parameter) in exports.parameters() {
            if substituted.contains(name) {
                continue;
            }
            let found = match self.lookup(name) {
                Some(found) if found.parameters.len() == parameter.parameters.len() => {
                    found.clone()
                }
                _ => {
                    return Err(Problem::at(
                        format!(
                            "`INSTANCE {}` gives no value to its `{name}`",
                            instance.module.text
                        ),
                        instance.module.place,
                    ));
                }
            };
            let levels = Self::symbol_as_argument(&found);
            Self::check_substitution(instance, &exports, name, parameter, &levels)?;
            substitution.replace(parameter.origin, parameter.declared_level(), levels);
        }
        exports.substituted(
            formals,
            &substitution,
            instance.module.place,
            &mut HashMap::new(),
        )
    }

    fn check_substitution(
        instance: &Instance,
        exports: &Exports,
        name: &str,
        parameter: &Symbol,
        levels: &Levels,
    ) -> Resolved<()> {
        if !parameter.parameters.is_empty() && !levels.is_leibniz() {
            return Err(level_error(
                &format!("A non-Leibniz operator substituted for '{name}'."),
                instance.module.place,
            ));
        }
        let mut most = parameter.declared_level();
        if exports.constant_module {
            most = TEMPORAL_LEVEL;
        }
        if let Some(constraint) = exports.constraints.get(&parameter.origin) {
            most = most.min(*constraint);
        }
        if levels.level > most {
            return Err(level_error(
                &format!(
                    "the value given to `{name}` in `INSTANCE {}` may have level {most} at most, and has level {}",
                    instance.module.text, levels.level
                ),
                instance.module.place,
            ));
        }
        Ok(())
    }

    fn symbol_as_argument(symbol: &Symbol) -> Levels {
        match symbol.kind {
            Kind::Constant | Kind::Variable | Kind::Bound => {
                Levels::of_parameter(symbol.origin, symbol.declared_level())
            }
            _ => symbol.levels.as_argument(),
        }
    }

    fn definition(&mut self, definition: &Definition) -> Resolved<Symbol> {
        let mark = self.locals.len();
        let resolved = self.definition_body(definition);
        self.locals.truncate(mark);
        let (kind, parameters, levels) = resolved?;
        Ok(Symbol {
            kind,
            parameters,
            origin: self.origin(),
            local: definition.local,
            levels: Rc::new(levels),
        })
    }

    fn definition_body(
        &mut self,
        definition: &Definition,
    ) -> Resolved<(Kind, Vec<usize>, OperatorLevels)> {
        match &definition.body {
            Defined::Operator { parameters, body } => {
                let mut identities = Vec::new();
                for parameter in parameters {
                    let identity = self.bind(&parameter.name, vec![0; parameter.arity])?;
                    identities.push(identity);
                }
                let body_levels = self.expression(body)?;
                let levels = OperatorLevels::of_definition(&body_levels, &identities);
                let arities = parameters.iter().map(|parameter| parameter.arity).collect();
                Ok((Kind::Definition, arities, levels))
            }
            Defined::Function { bounds, body } => {
                let itself = match self.lookup(&definition.name.text) {
                    Some(symbol)
                        if matches!(symbol.kind, Kind::Recursive)
                            && symbol.parameters.is_empty() =>
                    {
                        symbol.origin
                    }
                    _ => self.bind(&definition.name, Vec::new())?,
                };
                let (ranges, bound) = self.bounds(bounds)?;
                let body_levels = self.expression(body)?;
                let mut function_levels = Self::built_in_application(
                    "$Function",
                    std::slice::from_ref(&body_levels),
                    &ranges,
                    &bound,
                    body.place,
                )?;
                function_levels.forget(&[itself]);
                let levels = OperatorLevels::of_definition(&function_levels, &[]);
                Ok((Kind::Definition, Vec::new(), levels))
            }
            Defined::Instance {
                parameters,
                instance,
            } => {
                let mut identities = Vec::new();
                for parameter in parameters {
                    identities.push(self.bind(&parameter.name, vec![0; parameter.arity])?);
                }
                let exports = self.instance(instance, identities)?;
                let arities: Vec<usize> =
                    parameters.iter().map(|parameter| parameter.arity).collect();
                let levels = OperatorLevels::constant(arities.len());
                Ok((Kind::Instance(exports), arities, levels))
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

    fn check_recursive_parameters(name: &Name, symbol: &Symbol) -> Resolved<()> {
        for (index, most) in symbol.levels.most.iter().enumerate() {
            if *most < ACTION_LEVEL {
                return Err(level_error(
                    &format!(
                        "argument {} of the recursive operator `{}` is primed",
                        index + 1,
                        name.text
                    ),
                    name.place,
                ));
            }
        }
        Ok(())
    }

    fn defined_twice(name: &Name) -> Problem {
        Problem::at(format!("`{}` is defined twice", name.text), name.place)
    }

    fn bind(&mut self, name: &Name, parameters: Vec<usize>) -> Resolved<usize> {
        if self.lookup(&name.text).is_some() {
            return Err(Self::defined_twice(name));
        }
        let arity = parameters.len();
        let origin = self.origin();
        let symbol = Symbol {
            kind: Kind::Bound,
            parameters,
            origin,
            local: true,
            levels: Rc::new(OperatorLevels::constant(arity)),
        };
        self.locals.push((name.text.clone(), symbol));
        Ok(origin)
    }

    fn declare_in_module(
        &mut self,
        name: &Name,
        kind: Kind,
        parameters: Vec<usize>,
    ) -> Resolved<usize> {
        let levels = match kind {
            Kind::Recursive => OperatorLevels::recursive(parameters.len()),
            _ => OperatorLevels::constant(parameters.len()),
        };
        let origin = self.origin();
        let symbol = Symbol {
            kind,
            parameters,
            origin,
            local: false,
            levels: Rc::new(levels),
        };
        self.define_in_module(name, symbol)?;
        Ok(origin)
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
            Self::check_recursive_parameters(name, &symbol)?;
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
                Self::check_recursive_parameters(name, &symbol)?;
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

    fn bounds(&mut self, bounds: &[Bound]) -> Resolved<(Vec<Levels>, Vec<usize>)> {
        let mut ranges = Vec::new();
        for bound in bounds {
            if let Some(set) = &bound.set {
                ranges.push(self.expression(set)?);
            }
        }
        let mut identities = Vec::new();
        for bound in bounds {
            for name in &bound.names {
                identities.push(self.bind(name, Vec::new())?);
            }
        }
        Ok((ranges, identities))
    }

    fn scoped<Value>(
        &mut self,
        resolve: impl FnOnce(&mut Self) -> Resolved<Value>,
    ) -> Resolved<Value> {
        let mark = self.locals.len();
        let resolved = resolve(self);
        self.locals.truncate(mark);
        resolved
    }

    fn operator(&self, name: &Name, arguments: usize) -> Resolved<Symbol> {
        let Some(symbol) = self.lookup(&name.text) else {
            return Err(Problem::at(
                format!("`{}` is not defined", name.text),
                name.place,
            ));
        };
        if symbol.parameters.len() != arguments {
            return Err(Self::wrong_arguments(name, symbol.parameters.len()));
        }
        Ok(symbol.clone())
    }

    fn built_in_application(
        name: &str,
        operands: &[Levels],
        ranges: &[Levels],
        bound: &[usize],
        place: Place,
    ) -> Resolved<Levels> {
        let operator = built_in_operator(name, operands.len())
            .unwrap_or_else(|| OperatorLevels::constant(operands.len()));
        let application = Application {
            name,
            operands,
            ranges,
            bound,
            place,
        };
        apply(&operator, &application)
    }

    fn symbol_application(
        symbol: &Symbol,
        name: &str,
        operands: &[Levels],
        place: Place,
    ) -> Resolved<Levels> {
        match symbol.kind {
            Kind::Constant | Kind::Variable | Kind::Bound => Ok(apply_parameter(
                symbol.origin,
                symbol.declared_level(),
                operands,
            )),
            _ => {
                let application = Application {
                    name,
                    operands,
                    ranges: &[],
                    bound: &[],
                    place,
                };
                apply(&symbol.levels, &application)
            }
        }
    }

    fn operator_application(
        &mut self,
        name: &Name,
        operands: &[&Expression],
        place: Place,
    ) -> Resolved<Levels> {
        let symbol = self.operator(name, operands.len())?;
        let mut operand_levels = Vec::new();
        for operand in operands {
            operand_levels.push(self.expression(operand)?);
        }
        if matches!(symbol.kind, Kind::BuiltIn) {
            Self::temporal_rules(&name.text, operands, &operand_levels, place)?;
        }
        Self::symbol_application(&symbol, &name.text, &operand_levels, place)
    }

    fn temporal_rules(
        name: &str,
        operands: &[&Expression],
        operand_levels: &[Levels],
        place: Place,
    ) -> Resolved<()> {
        match name {
            "[]" => {
                let is_square = matches!(
                    Self::without_parentheses(operands[0]).kind,
                    ExpressionKind::Square(..)
                );
                let applies_an_operator = Self::applies_an_operator(operands[0]);
                if operand_levels[0].level == ACTION_LEVEL && applies_an_operator && !is_square {
                    return Err(level_error(
                        "[] followed by an action not of the form [A]_v",
                        place,
                    ));
                }
            }
            "<>" => {
                let is_angle = matches!(
                    Self::without_parentheses(operands[0]).kind,
                    ExpressionKind::Angle(..)
                );
                let applies_an_operator = Self::applies_an_operator(operands[0]);
                if operand_levels[0].level == ACTION_LEVEL && applies_an_operator && !is_angle {
                    return Err(level_error(
                        "<> followed by an action not of the form <<A>>_v",
                        place,
                    ));
                }
            }
            "~>" | "-+->" => {
                let has_action = operand_levels
                    .iter()
                    .any(|levels| levels.level == ACTION_LEVEL);
                if has_action {
                    return Err(level_error(
                        "an action used where only a temporal formula or a state predicate is allowed",
                        place,
                    ));
                }
            }
            "/\\" | "\\/" | "=>" | "<=>" => Self::mixed_rule(name, operand_levels, place)?,
            _ => {}
        }
        Ok(())
    }

    fn mixed_rule(name: &str, operand_levels: &[Levels], place: Place) -> Resolved<()> {
        let has_temporal = operand_levels
            .iter()
            .any(|levels| levels.level == TEMPORAL_LEVEL);
        let has_action = operand_levels
            .iter()
            .any(|levels| levels.level == ACTION_LEVEL);
        if has_temporal && has_action {
            return Err(level_error(
                &format!("`{name}` has both a temporal formula and an action as arguments"),
                place,
            ));
        }
        Ok(())
    }

    fn without_parentheses(expression: &Expression) -> &Expression {
        match &expression.kind {
            ExpressionKind::Parens(inner) => Self::without_parentheses(inner),
            _ => expression,
        }
    }

    fn applies_an_operator(expression: &Expression) -> bool {
        let inner = Self::without_parentheses(expression);
        !matches!(
            inner.kind,
            ExpressionKind::Let(..)
                | ExpressionKind::Label(..)
                | ExpressionKind::Number(_)
                | ExpressionKind::Text(_)
                | ExpressionKind::Old
        )
    }

    fn wrong_arguments(name: &Name, wanted: usize) -> Problem {
        Problem::at(
            format!("`{}` takes {wanted} arguments", name.text),
            name.place,
        )
    }

    fn expression(&mut self, expression: &Expression) -> Resolved<Levels> {
        let place = expression.place;
        match &expression.kind {
            ExpressionKind::Name(segments) => self.name(segments, place),
            ExpressionKind::Parens(inner) => self.expression(inner),
            ExpressionKind::Prefix(name, operand) | ExpressionKind::Postfix(name, operand) => {
                self.operator_application(name, &[operand], place)
            }
            ExpressionKind::Infix(name, left, right) => {
                self.operator_application(name, &[left, right], place)
            }
            ExpressionKind::Product(items) => self.listed("$Product", items, place),
            ExpressionKind::Bullets(conjunction, items) => {
                let levels = self.expressions(items)?;
                let name = if *conjunction {
                    "conjunction list"
                } else {
                    "disjunction list"
                };
                Self::mixed_rule(name, &levels, place)?;
                Self::built_in_application("$Bullets", &levels, &[], &[], place)
            }
            ExpressionKind::SetOf(items) => self.listed("$SetOf", items, place),
            ExpressionKind::Tuple(items) => self.listed("$Tuple", items, place),
            ExpressionKind::If(condition, then, otherwise) => {
                let levels = vec![
                    self.expression(condition)?,
                    self.expression(then)?,
                    self.expression(otherwise)?,
                ];
                Self::built_in_application("$If", &levels, &[], &[], place)
            }
            ExpressionKind::Case(arms, other) => self.case(arms, other.as_deref(), place),
            ExpressionKind::Let(units, body) => self.let_in(units, body),
            ExpressionKind::Quantified(quantifier, bounds, body) => {
                self.quantified(*quantifier, bounds, body, place)
            }
            ExpressionKind::Function(bounds, body) => {
                self.bound_application("$Function", bounds, body, place)
            }
            ExpressionKind::Choose(bound, body) => {
                self.bound_application("$Choose", std::slice::from_ref(bound), body, place)
            }
            ExpressionKind::Filter(bound, body) => {
                self.bound_application("$Filter", std::slice::from_ref(bound), body, place)
            }
            ExpressionKind::Image(value, bounds) => {
                self.bound_application("$Image", bounds, value, place)
            }
            ExpressionKind::Functions(domain, range) => {
                self.two_operands("$Functions", domain, range, place)
            }
            ExpressionKind::Record(fields) => {
                let levels = self.field_values(fields)?;
                Self::built_in_application("$Record", &levels, &[], &[], place)
            }
            ExpressionKind::Records(fields) => {
                let levels = self.field_values(fields)?;
                Self::built_in_application("$Records", &levels, &[], &[], place)
            }
            ExpressionKind::Except(function, changes) => self.except(function, changes, place),
            ExpressionKind::Apply(function, arguments) => {
                let mut levels = vec![self.expression(function)?];
                levels.extend(self.expressions(arguments)?);
                Self::built_in_application("$Apply", &levels, &[], &[], place)
            }
            ExpressionKind::Field(record, _) => {
                let levels = vec![self.expression(record)?, Levels::default()];
                Self::built_in_application("$Field", &levels, &[], &[], place)
            }
            ExpressionKind::Square(action, subscript) => {
                self.two_operands("$Square", action, subscript, place)
            }
            ExpressionKind::Angle(action, subscript) => {
                self.two_operands("$Angle", action, subscript, place)
            }
            ExpressionKind::Fair(_, subscript, action) => {
                self.two_operands("$Fair", subscript, action, place)
            }
            ExpressionKind::Lambda(names, body) => self.scoped(|resolver| {
                let mut identities = Vec::new();
                for name in names {
                    identities.push(resolver.bind(name, Vec::new())?);
                }
                let body_levels = resolver.expression(body)?;
                let levels = OperatorLevels::of_definition(&body_levels, &identities);
                Ok(levels.as_argument())
            }),
            ExpressionKind::Label(name, _, _) if self.labels_restricted => Err(Problem::at(
                "Label not allowed within scope of declaration in nested ASSUME/PROVE.",
                name.place,
            )),
            ExpressionKind::Label(_, _, body) => self.expression(body),
            ExpressionKind::Old => Ok(self.old_values.last().cloned().unwrap_or_default()),
            ExpressionKind::StepName { selectors, .. } => self.subexpression_arguments(selectors),
            ExpressionKind::Number(_) | ExpressionKind::Text(_) | ExpressionKind::ModuleName(_) => {
                Ok(Levels::default())
            }
        }
    }

    fn case(
        &mut self,
        arms: &[(Expression, Expression)],
        other: Option<&Expression>,
        place: Place,
    ) -> Resolved<Levels> {
        let mut pairs = Vec::new();
        for (condition, value) in arms {
            let mut pair = self.expression(condition)?;
            pair.join(&self.expression(value)?);
            pairs.push(pair);
        }
        if let Some(other) = other {
            pairs.push(self.expression(other)?);
        }
        Self::built_in_application("$Case", &pairs, &[], &[], place)
    }

    fn local_recursive_levels(
        &mut self,
        mark: usize,
        members: &[Unit],
        definitions: &mut Levels,
        place: Place,
    ) -> Resolved<()> {
        let origin = self.next_origin;
        while self.recursive_level_steps < 65536 {
            self.recursive_level_steps += 1;
            self.next_origin = origin;
            let mut changed = false;
            for (position, member) in members.iter().enumerate() {
                let Unit::Definition(definition) = member else {
                    unreachable!()
                };
                let symbol = self.definition(definition)?;
                Self::check_recursive_parameters(&definition.name, &symbol)?;
                let entry = &mut self.locals[mark + position].1;
                changed |= entry.levels != symbol.levels;
                *entry = symbol;
            }
            if !changed {
                for (_, symbol) in &self.locals[mark..] {
                    definitions.add_constraints(&symbol.levels.as_argument());
                }
                return Ok(());
            }
        }
        Err(level_error("recursive LET levels did not converge", place))
    }

    fn let_in(&mut self, units: &[Unit], body: &Expression) -> Resolved<Levels> {
        self.scoped(|resolver| {
            let mut definitions = Levels::default();
            let mut remaining = units;
            while let Some((unit, rest)) = remaining.split_first() {
                remaining = rest;
                let mark = resolver.locals.len();
                let unit_levels = resolver.let_unit(unit)?;
                definitions.add_constraints(&unit_levels);
                if let Unit::Recursive(group) = unit
                    && let Some((members, tail)) = rest.split_at_checked(group.len())
                    && members.iter().zip(group).all(|(member, declaration)| {
                        let Unit::Definition(definition) = member else {
                            return false;
                        };
                        definition.name.text == declaration.name.text
                            && matches!(definition.body, Defined::Operator { .. })
                    })
                {
                    resolver.local_recursive_levels(mark, members, &mut definitions, body.place)?;
                    remaining = tail;
                }
            }
            let mut levels = resolver.expression(body)?;
            levels.add_constraints(&definitions);
            Ok(levels)
        })
    }

    fn quantified(
        &mut self,
        quantifier: Quantifier,
        bounds: &[Bound],
        body: &Expression,
        place: Place,
    ) -> Resolved<Levels> {
        self.scoped(|resolver| {
            let (ranges, bound) = resolver.bounds(bounds)?;
            let body_levels = resolver.expression(body)?;
            let operands = std::slice::from_ref(&body_levels);
            if matches!(
                quantifier,
                Quantifier::TemporalForall | Quantifier::TemporalExists
            ) {
                return Self::built_in_application(
                    "$TemporalQuantified",
                    operands,
                    &ranges,
                    &bound,
                    place,
                );
            }
            let levels =
                Self::built_in_application("$Quantified", operands, &ranges, &bound, place)?;
            let action_range = ranges.iter().any(|range| range.level == ACTION_LEVEL);
            if levels.level == TEMPORAL_LEVEL && action_range {
                return Err(level_error(
                    "a quantified temporal formula has an action as a bound",
                    place,
                ));
            }
            Ok(levels)
        })
    }

    fn two_operands(
        &mut self,
        name: &str,
        first: &Expression,
        second: &Expression,
        place: Place,
    ) -> Resolved<Levels> {
        let levels = vec![self.expression(first)?, self.expression(second)?];
        Self::built_in_application(name, &levels, &[], &[], place)
    }

    fn listed(&mut self, name: &str, items: &[Expression], place: Place) -> Resolved<Levels> {
        let levels = self.expressions(items)?;
        Self::built_in_application(name, &levels, &[], &[], place)
    }

    fn bound_application(
        &mut self,
        name: &str,
        bounds: &[Bound],
        body: &Expression,
        place: Place,
    ) -> Resolved<Levels> {
        self.scoped(|resolver| {
            let (ranges, bound) = resolver.bounds(bounds)?;
            let body_levels = resolver.expression(body)?;
            Self::built_in_application(
                name,
                std::slice::from_ref(&body_levels),
                &ranges,
                &bound,
                place,
            )
        })
    }

    fn field_values(&mut self, fields: &[(Name, Expression)]) -> Resolved<Vec<Levels>> {
        let mut levels = Vec::new();
        let mut names = HashSet::with_capacity(fields.len());
        for (name, value) in fields {
            if !names.insert(&name.text) {
                return Err(Problem::at("Non-unique fields in constructor.", name.place));
            }
            levels.push(self.expression(value)?);
        }
        Ok(levels)
    }

    fn except(
        &mut self,
        function: &Expression,
        changes: &[Change],
        place: Place,
    ) -> Resolved<Levels> {
        let function_levels = self.expression(function)?;
        let mut operands = vec![function_levels.clone()];
        let mut before = function_levels;
        for change in changes {
            let mut pair = Levels::default();
            for selector in &change.path {
                if let Selector::Index(indexes) = selector {
                    for index in self.expressions(indexes)? {
                        pair.join(&index);
                    }
                }
            }
            self.old_values.push(before.clone());
            let value = self.expression(&change.value);
            self.old_values.pop();
            pair.join(&value?);
            before.join(&pair);
            operands.push(pair);
        }
        Self::built_in_application("$Except", &operands, &[], &[], place)
    }

    fn expressions(&mut self, expressions: &[Expression]) -> Resolved<Vec<Levels>> {
        let mut levels = Vec::new();
        for expression in expressions {
            levels.push(self.expression(expression)?);
        }
        Ok(levels)
    }

    fn let_unit(&mut self, unit: &Unit) -> Resolved<Levels> {
        match unit {
            Unit::Recursive(declared) => {
                for operator in declared {
                    let symbol = Symbol {
                        kind: Kind::Recursive,
                        parameters: vec![0; operator.arity],
                        origin: self.origin(),
                        local: true,
                        levels: Rc::new(OperatorLevels::recursive(operator.arity)),
                    };
                    self.define_locally(&operator.name, symbol)?;
                }
                Ok(Levels::default())
            }
            Unit::Definition(definition) => {
                let symbol = self.definition(definition)?;
                let levels = symbol.levels.as_argument();
                self.define_locally(&definition.name, symbol)?;
                Ok(levels)
            }
            _ => Ok(Levels::default()),
        }
    }

    fn name(&mut self, segments: &[Segment], place: Place) -> Resolved<Levels> {
        let first = &segments[0];
        let Some(mut symbol) = self.lookup(&first.name.text).cloned() else {
            return Err(Problem::at(
                format!("`{}` is not defined", first.name.text),
                first.name.place,
            ));
        };
        let mut formals = Vec::new();
        let mut instance_arguments = Vec::new();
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
            let operands = self.arguments(&symbol, segment)?;
            if !is_last && let Kind::Instance(exports) = &symbol.kind {
                formals.extend_from_slice(&exports.formals);
                instance_arguments.extend(operands);
                continue;
            }
            let mut levels =
                Self::symbol_application(&symbol, &segment.name.text, &operands, place)?;
            levels.instantiate(&formals, &instance_arguments, &segment.name.text, place)?;
            if !is_last {
                levels.join(&self.subexpression_arguments(&segments[index + 1..])?);
            }
            return Ok(levels);
        }
        unreachable!("a qualified name has a final segment")
    }

    fn subexpression_arguments(&mut self, segments: &[Segment]) -> Resolved<Levels> {
        let mut levels = Levels::default();
        for segment in segments {
            for argument in self.expressions(&segment.arguments)? {
                levels.join(&argument);
            }
        }
        Ok(levels)
    }

    fn arguments(&mut self, symbol: &Symbol, segment: &Segment) -> Resolved<Vec<Levels>> {
        if segment.arguments.len() != symbol.parameters.len() {
            return Err(Self::wrong_arguments(
                &segment.name,
                symbol.parameters.len(),
            ));
        }
        let mut levels = Vec::new();
        for (argument, arity) in segment.arguments.iter().zip(&symbol.parameters) {
            let operand = self.argument(argument, *arity)?;
            if *arity == 0 && self.in_progress.len() == 1 && self.nested.len() == 1 {
                self.argument_levels
                    .insert(Self::without_parentheses(argument).place, operand.level);
            }
            levels.push(operand);
        }
        Ok(levels)
    }

    fn argument(&mut self, argument: &Expression, arity: usize) -> Resolved<Levels> {
        if arity == 0 {
            return self.expression(argument);
        }
        match &argument.kind {
            ExpressionKind::Lambda(names, _) => {
                if names.len() != arity {
                    return Err(Problem::at(
                        format!("this LAMBDA must take {arity} arguments"),
                        argument.place,
                    ));
                }
                self.expression(argument)
            }
            ExpressionKind::Name(segments) => self.operator_named(segments, arity),
            _ => Err(Problem::at(
                format!("expected an operator of {arity} arguments"),
                argument.place,
            )),
        }
    }

    fn operator_named(&mut self, segments: &[Segment], arity: usize) -> Resolved<Levels> {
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
        let mut formals = Vec::new();
        let mut instance_arguments = Vec::new();
        let unapplied = segments.iter().all(|segment| segment.arguments.is_empty());
        for (prefix, segment) in segments.iter().zip(&segments[1..]) {
            let Kind::Instance(exports) = &symbol.kind else {
                return Ok(Levels::default());
            };
            formals.extend_from_slice(&exports.formals);
            if unapplied {
                if symbol.parameters.iter().any(|arity| *arity != 0) {
                    return Err(Problem::at(
                        "Instance needs an operator argument",
                        prefix.name.place,
                    ));
                }
            } else {
                instance_arguments.extend(self.arguments(&symbol, prefix)?);
            }
            let Some(next) = exports.symbols.get(&segment.name.text).cloned() else {
                return Err(Problem::at(
                    format!("`{}` is not defined in that instance", segment.name.text),
                    segment.name.place,
                ));
            };
            symbol = next;
        }
        let expected = symbol.parameters.len() + if unapplied { formals.len() } else { 0 };
        if expected != arity {
            return Err(Self::wrong_arguments(&last.name, expected));
        }
        if formals.is_empty() {
            return Ok(Self::symbol_as_argument(&symbol));
        }
        if unapplied {
            return Ok(symbol.levels.qualified_argument(&formals));
        }
        let result = symbol.levels.instantiated(
            &formals,
            &instance_arguments,
            &last.name.text,
            last.name.place,
        )?;
        Ok(result.as_argument())
    }

    fn statement(&mut self, statement: &Statement) -> Resolved<Levels> {
        self.statement_in_scope(statement, StatementScope::TopLevel)
    }

    fn statement_in_scope(
        &mut self,
        statement: &Statement,
        scope: StatementScope,
    ) -> Resolved<Levels> {
        match statement {
            Statement::Formula(formula) => self.expression(formula),
            Statement::AssumeProve { assumptions, goal } => {
                let mut levels = Levels::default();
                let restricted = self.labels_restricted;
                for assumed in assumptions {
                    levels.join(&self.assumed(assumed)?);
                    if scope == StatementScope::Nested && matches!(assumed, Assumed::New { .. }) {
                        self.labels_restricted = true;
                    }
                }
                levels.join(&self.expression(goal)?);
                self.labels_restricted = restricted;
                Ok(levels)
            }
        }
    }

    fn assumed(&mut self, assumed: &Assumed) -> Resolved<Levels> {
        match assumed {
            Assumed::Statement(statement) => self
                .scoped(|resolver| resolver.statement_in_scope(statement, StatementScope::Nested)),
            Assumed::New { declared, set } => {
                if let Some(set) = set {
                    let set_levels = self.expression(set)?;
                    if set_levels.level == TEMPORAL_LEVEL {
                        return Err(level_error("a temporal formula used as a set", set.place));
                    }
                }
                self.bind(&declared.name, vec![0; declared.arity])?;
                Ok(Levels::default())
            }
            Assumed::Definition(definition) => {
                let symbol = self.definition(definition)?;
                self.define_locally(&definition.name, symbol)?;
                Ok(Levels::default())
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
        if let StepBody::Suffices(statement) = &step.body {
            if let Some(proof) = &step.proof {
                self.proof(proof)?;
            }
            self.statement(statement)?;
            return Ok(());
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
                self.statement(statement)?;
            }
            StepBody::Case(expression) | StepBody::Have(expression) => {
                self.expression(expression)?;
            }
            StepBody::Pick { bounds, body } => self.pick(bounds, body, None)?,
            StepBody::Take(bounds) => {
                self.bounds(bounds)?;
            }
            StepBody::Witness(expressions) => {
                self.expressions(expressions)?;
            }
            StepBody::Define(definitions) => {
                for definition in definitions {
                    let symbol = self.definition(definition)?;
                    self.define_locally(&definition.name, symbol)?;
                }
            }
            StepBody::Use(usage) => self.usage(usage)?,
            StepBody::Instance(instance) => {
                let exports = self.instance(instance, Vec::new())?;
                for (name, symbol) in exports.definitions() {
                    if self.lookup(name).is_none() {
                        self.locals.push((name.clone(), symbol.clone()));
                    }
                }
            }
            StepBody::Qed => {}
        }
        Ok(())
    }

    fn usage(&mut self, usage: &Usage) -> Resolved<()> {
        for fact in &usage.facts {
            self.fact(fact)?;
            if usage.hide
                && let ExpressionKind::Name(segments) = &fact.kind
                && let [segment] = segments.as_slice()
                && !self.lookup(&segment.name.text).is_some_and(Symbol::is_fact)
            {
                return Err(Problem::at(
                    "HIDE expects the name of a theorem, assumption, or step.",
                    fact.place,
                ));
            }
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
        self.expression(fact)?;
        Ok(())
    }
}

impl crate::selectors::Library for Resolver<'_> {
    fn module_source(&mut self, name: &Name) -> Option<&mut Module> {
        if self.finished.contains_key(&name.text)
            || self.in_progress.contains(&name.text)
            || self
                .nested
                .iter()
                .any(|scope| scope.contains_key(&name.text))
        {
            return None;
        }
        if !self.written_beside.contains_key(&name.text) {
            let module = self.load_module(name).ok()?;
            self.written_beside.insert(name.text.clone(), module);
        }
        self.written_beside.get_mut(&name.text)
    }
}
