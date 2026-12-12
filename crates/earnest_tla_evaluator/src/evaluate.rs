mod deferred;
pub(crate) use deferred::DeferredAction;
mod membership;
mod projection;

use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;

use earnest_tla_values::{
    Fingerprint, FunctionDomain, FunctionValue, InternTable, LazySet, ModelValue, RecordValue,
    SetValue, Text, Value,
};

use crate::built_in::{self, BuiltIn, Surroundings};
use crate::error::{ErrorKind, EvaluationError};
use crate::program::{
    Argument, BoundNode, Callee, ChangeNode, ConstantAssignment, DefinitionBody, FunctionKind,
    InstanceSource, InstanceStep, InstanceTarget, Junction, LetBody, Node, NodeKind,
    OperatorReference, OverrideStatus, Program, RootFallback, RootSymbol, SelectorNode,
};
use crate::sets;

pub(crate) type Evaluated = Result<Value, EvaluationError>;

/// The names and instance substitutions bound around an expression.
#[derive(Clone, Default)]
pub(crate) struct Environment<'program> {
    pub(crate) locals: Option<Rc<Frame<'program>>>,
    pub(crate) substitutions: Option<Rc<SubstitutionFrame<'program>>>,
}

impl<'program> Environment<'program> {
    pub(crate) fn empty() -> Self {
        Self {
            locals: None,
            substitutions: None,
        }
    }

    pub(crate) fn with_substitutions(
        substitutions: Option<Rc<SubstitutionFrame<'program>>>,
    ) -> Self {
        Self {
            locals: None,
            substitutions,
        }
    }

    pub(crate) fn enabled_slot(
        &self,
        program: &Program,
        identity: usize,
        scope: &[Rc<()>],
    ) -> Option<usize> {
        if scope.is_empty() || !program.parameters[identity].variable {
            return None;
        }
        let mut cursor = self.substitutions.as_deref();
        while let Some(current) = cursor {
            if current
                .entries
                .iter()
                .any(|(parameter, _)| *parameter == identity)
            {
                return scope
                    .iter()
                    .any(|token| Rc::ptr_eq(token, &current.token))
                    .then_some(program.variables.len() + identity);
            }
            cursor = current.parent.as_deref();
        }
        None
    }

    pub(crate) fn substitution(&self, identity: usize) -> Option<&Binding<'program>> {
        let mut cursor = self.substitutions.as_deref();
        while let Some(current) = cursor {
            for (parameter_identity, binding) in &current.entries {
                if *parameter_identity == identity {
                    return Some(binding);
                }
            }
            cursor = current.parent.as_deref();
        }
        None
    }
}

pub(crate) struct Frame<'program> {
    pub(crate) binding: Binding<'program>,
    pub(crate) parent: Option<Rc<Frame<'program>>>,
}

pub(crate) struct SubstitutionFrame<'program> {
    pub(crate) token: Rc<()>,
    pub(crate) entries: Vec<(usize, Binding<'program>)>,
    pub(crate) parent: Option<Rc<SubstitutionFrame<'program>>>,
}

#[derive(Clone)]
pub(crate) enum Binding<'program> {
    Projected(Rc<projection::CapturedFunction<'program>>),
    Value(Value),
    Lazy(Rc<Lazy<'program>>),
    Operator(Rc<Closure<'program>>),
    Definition {
        index: usize,
        substitutions: Option<Rc<SubstitutionFrame<'program>>>,
    },
    Constant(usize),
    Parameter {
        identity: usize,
        substitutions: Option<Rc<SubstitutionFrame<'program>>>,
    },
    BuiltIn(BuiltIn),
    Function {
        bounds: &'program [BoundNode],
        body: &'program Node,
    },
    Instance {
        substitutions: &'program [(usize, Argument)],
        environment: Environment<'program>,
    },
    SubstitutedOperator(Rc<SubstitutedClosure<'program>>),
}

pub(crate) struct SubstitutedClosure<'program> {
    pub(crate) steps: &'program [InstanceStep],
    pub(crate) inner: &'program OperatorReference,
    pub(crate) environment: Environment<'program>,
    pub(crate) display_name: &'program str,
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
    recursive: Option<(&'program [Node], usize)>,
    constant: Option<Rc<OnceCell<Value>>>,
    pub(crate) body: &'program Node,
    pub(crate) environment: Environment<'program>,
}

pub(crate) struct Relation<'program> {
    body: &'program Node,
    bound: Environment<'program>,
    replacement: Option<usize>,
}

impl<'program> Relation<'program> {
    pub(crate) fn expand<'cache, Output>(
        self,
        evaluator: &mut Evaluator<'program, 'cache>,
        run: impl FnOnce(
            &mut Evaluator<'program, 'cache>,
            &'program Node,
            Environment<'program>,
        ) -> Result<Output, EvaluationError>,
    ) -> Result<Output, EvaluationError> {
        if let Some(target) = self.replacement {
            evaluator.expand_override(target, |engine| run(engine, self.body, self.bound))
        } else {
            run(evaluator, self.body, self.bound)
        }
    }
}

impl<'program> Binding<'program> {
    fn direct_expression(&self) -> Option<(&'program Node, &Environment<'program>)> {
        match self {
            Self::Lazy(lazy) => Some((lazy.node, &lazy.environment)),
            Self::Operator(closure) if closure.recursive.is_none() => {
                Some((closure.body, &closure.environment))
            }
            _ => None,
        }
    }
}

impl<'program> Closure<'program> {
    pub(crate) fn scope(&self) -> Result<Environment<'program>, EvaluationError> {
        let Some((group, depth)) = self.recursive else {
            return Ok(self.environment.clone());
        };
        if depth >= crate::state::EXPANSION_LIMIT {
            return Err(EvaluationError::unsupported(
                "Recursive LET expansion limit exceeded".to_owned(),
            ));
        }
        Ok(Self::group_scope(&self.environment, group, depth + 1))
    }

    fn group_scope(
        parent: &Environment<'program>,
        group: &'program [Node],
        depth: usize,
    ) -> Environment<'program> {
        let mut scope = parent.clone();
        for body in group {
            scope = bind(
                &scope,
                Binding::Operator(Rc::new(Self {
                    constant: None,
                    body,
                    environment: parent.clone(),
                    recursive: Some((group, depth)),
                })),
            );
        }
        scope
    }
}

pub(crate) fn bind<'program>(
    environment: &Environment<'program>,
    binding: Binding<'program>,
) -> Environment<'program> {
    Environment {
        locals: Some(Rc::new(Frame {
            binding,
            parent: environment.locals.as_ref().map(Rc::clone),
        })),
        substitutions: environment.substitutions.as_ref().map(Rc::clone),
    }
}

pub(crate) fn frame<'environment, 'program>(
    environment: &'environment Environment<'program>,
    depth: usize,
) -> Result<&'environment Rc<Frame<'program>>, EvaluationError> {
    let mut current = &environment.locals;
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
    elements: sets::Domain,
    pub(crate) parts: Option<usize>,
}

#[derive(Clone, Copy)]
pub(crate) enum StateFrame<'state> {
    None,
    Full(&'state [Value]),
    Partial(&'state [Option<Value>]),
    Successor(&'state [Option<Value>], &'state [Rc<()>]),
}

impl<'state> StateFrame<'state> {
    pub(crate) fn lookup(&self, index: usize) -> Option<&'state Value> {
        match self {
            StateFrame::None => None,
            StateFrame::Full(values) => values.get(index),
            StateFrame::Partial(values) | StateFrame::Successor(values, _) => {
                values.get(index).and_then(Option::as_ref)
            }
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

    pub(crate) fn transition(
        current: StateFrame<'state>,
        next: &'state [Option<Value>],
        scope: &'state [Rc<()>],
    ) -> Self {
        Self {
            current,
            next: StateFrame::Successor(next, scope),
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

type ArgumentCache = HashMap<(earnest_tla_syntax::Place, Fingerprint), Vec<(Value, Value)>>;

#[derive(Debug)]
pub(crate) struct SearchStatistics {
    pub(crate) started: std::time::Instant,
    pub(crate) initial: usize,
    pub(crate) generated: usize,
    pub(crate) distinct: usize,
    pub(crate) diameter: usize,
    pub(crate) queue: usize,
}

impl SearchStatistics {
    pub(crate) fn new(started: std::time::Instant) -> Self {
        Self {
            started,
            initial: 0,
            generated: 0,
            distinct: 0,
            diameter: 1,
            queue: 0,
        }
    }

    fn get(&self, key: &str, table: &mut InternTable) -> Option<Value> {
        let number = |value: usize| i32::try_from(value).ok().map(Value::Integer);
        let duration = || {
            i32::try_from(self.started.elapsed().as_secs())
                .ok()
                .map(Value::Integer)
        };
        match key {
            "generated" => number(self.generated),
            "distinct" => number(self.distinct),
            "diameter" => number(self.diameter),
            "queue" => number(self.queue),
            "duration" => duration(),
            "stats" => {
                let names = [
                    "queue",
                    "distinct",
                    "initial",
                    "generated",
                    "diameter",
                    "duration",
                    "worker",
                ]
                .into_iter()
                .map(|name| table.intern(name))
                .collect();
                let values = vec![
                    number(self.queue)?,
                    number(self.distinct)?,
                    number(self.initial)?,
                    number(self.generated)?,
                    number(self.diameter)?,
                    duration()?,
                    Value::Integer(0),
                ];
                Some(Value::Record(Rc::new(RecordValue::new(names, values))))
            }
            _ => None,
        }
    }
}

mod simulation;
pub(crate) use simulation::SimulationTrace;

#[derive(Debug, Default)]
pub(crate) struct History {
    pub(crate) states: Vec<HistoryState>,
    pub(crate) tip: Option<usize>,
}

#[derive(Debug)]
pub(crate) struct HistoryState {
    pub(crate) action: Option<Rc<Value>>,
    pub(crate) parent: Option<usize>,
    pub(crate) level: usize,
    pub(crate) values: Box<[Value]>,
}

/// Runtime registers and PRNG state shared across an evaluation session.
#[derive(Debug)]
pub(crate) struct RuntimeState {
    pub(crate) collecting_actions: bool,
    pub(crate) deferred_action: Option<Rc<DeferredAction>>,
    pub(crate) history: Option<History>,
    pub(crate) simulation_trace: Option<SimulationTrace>,
    pub(crate) program: Option<Rc<Program>>,
    pub(crate) polynomial: earnest_tla_values::FingerprintPolynomial,
    pub(crate) memory: crate::memory::MemoryLimit,
    pub(crate) statistics: Option<SearchStatistics>,
    integer_registers: HashMap<i32, Value>,
    cached_arguments: ArgumentCache,
    named_registers: HashMap<String, Value>,
    pub(crate) exit_requested: bool,
    pub(crate) level: usize,
    pub(crate) deadline: Option<std::time::Instant>,
    deferred_depth: Rc<std::cell::Cell<usize>>,
    pub(crate) timed_out: Rc<std::cell::Cell<bool>>,
    pub(crate) configuration: Option<(crate::Strategy, bool)>,
    random_state: u64,
    pub(crate) elements: Option<crate::randomization::ElementRandom>,
}

impl RuntimeState {
    const DEFAULT_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

    pub(crate) fn new() -> Self {
        Self {
            collecting_actions: false,
            deferred_action: None,
            history: None,
            simulation_trace: None,
            program: None,
            polynomial: earnest_tla_values::FingerprintPolynomial::default(),
            memory: crate::memory::MemoryLimit::default(),
            statistics: None,
            integer_registers: HashMap::new(),
            cached_arguments: HashMap::new(),
            named_registers: HashMap::new(),
            exit_requested: false,
            level: 0,
            deadline: None,
            deferred_depth: Rc::default(),
            timed_out: Rc::default(),
            configuration: None,
            random_state: Self::DEFAULT_SEED,
            elements: None,
        }
    }

    fn configuration_record(&mut self, table: &mut InternTable) -> Option<Value> {
        let (strategy, check_deadlock) = self.configuration.take()?;
        let deadlock = Value::Boolean(check_deadlock);
        let installation = std::env::current_exe().map_or_else(
            |_| String::new(),
            |path| path.to_string_lossy().into_owned(),
        );
        let mut string = |text: &str| Value::String(table.intern(text));
        let fields = match strategy.simulation() {
            None => vec![
                ("mode", string("bfs")),
                ("deadlock", deadlock),
                ("worker", Value::Integer(1)),
                (
                    "seed",
                    string(
                        &self
                            .elements
                            .as_ref()
                            .map_or(Self::DEFAULT_SEED, |generator| generator.seed)
                            .cast_signed()
                            .to_string(),
                    ),
                ),
                (
                    "fingerprint",
                    string(&self.polynomial.start().raw().cast_signed().to_string()),
                ),
                ("install", string(&installation)),
            ],
            Some((depth, traces, seed)) => vec![
                ("mode", string("simulate")),
                (
                    "depth",
                    Value::Integer(match i32::try_from(depth).ok()? {
                        i32::MAX => -1,
                        limit => limit,
                    }),
                ),
                (
                    "traces",
                    Value::Integer(if traces == usize::MAX {
                        -1
                    } else {
                        i32::try_from(traces).ok()?
                    }),
                ),
                ("deadlock", deadlock),
                ("seed", string(&seed.cast_signed().to_string())),
                ("aril", string("0")),
                ("worker", Value::Integer(1)),
                ("install", string(&installation)),
                ("sched", string("random")),
            ],
        };

        let (names, values) = fields
            .into_iter()
            .map(|(name, value)| (table.intern(name), value))
            .unzip();
        let result = Value::Record(Rc::new(RecordValue::new(names, values)));
        self.set_statistic("config", result.clone());
        Some(result)
    }

    pub(crate) fn extend_fingerprint(
        &mut self,
        fingerprint: Fingerprint,
        value: &Value,
    ) -> Result<Fingerprint, earnest_tla_values::ValueError> {
        let Some(end) = self.deadline else {
            return self.polynomial.extend_while(fingerprint, value, || true);
        };
        let mut traversed = 0u16;
        self.polynomial.extend_while(fingerprint, value, || {
            traversed = traversed.wrapping_add(1);
            if traversed.is_multiple_of(1024) && std::time::Instant::now() >= end {
                self.timed_out.set(true);
                return false;
            }
            true
        })
    }

    pub(crate) fn seed(&mut self, seed: u64) {
        self.random_state = seed;
        self.elements = Some(crate::randomization::ElementRandom::new(seed));
    }

    pub(crate) fn set_statistic(&mut self, name: &str, value: Value) {
        self.named_registers.insert(name.to_owned(), value);
    }

    fn advance_random(&mut self, count: u64) {
        self.random_state = self
            .random_state
            .wrapping_add(count.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    }

    fn next_random_u64(&mut self) -> u64 {
        self.advance_random(1);
        let mut mixed = self.random_state;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    pub(crate) fn random_index(&mut self, bound: usize) -> usize {
        if bound == 0 {
            return 0;
        }
        let sample = self.next_random_u64();
        usize::try_from(sample % u64::try_from(bound).unwrap_or(1)).unwrap_or(0)
    }

    fn random_unit_float(&mut self) -> f64 {
        let bits = if let Some(generator) = &mut self.elements {
            generator.fraction()
        } else {
            self.next_random_u64() >> 11
        };
        let upper = u32::try_from(bits >> 21).unwrap_or(0);
        let lower = u32::try_from(bits & 0x1F_FFFF).unwrap_or(0);
        (f64::from(upper) * 2_097_152.0 + f64::from(lower)) / 9_007_199_254_740_992.0
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MaterializeGuard {
    Idle,
    Active,
}

/// Evaluates the nodes of a program as TLC evaluates the expressions they come from.
pub(crate) struct Evaluator<'program, 'cache> {
    program: &'program Program,
    table: &'cache mut InternTable,
    printed: &'cache mut Vec<String>,
    definition_values: &'cache mut HashMap<usize, Value>,
    runtime: &'cache mut Box<RuntimeState>,
    pub(crate) observed_runtime: bool,
    materialize_guard: MaterializeGuard,
    active_constants: Vec<usize>,
    state_arguments: ArgumentCache,
    pub(crate) state_guards: Vec<(&'program Node, Environment<'program>)>,
    pub(crate) universal_depth: usize,
    pub(crate) pending: Option<crate::state::Pending<'program>>,
    pub(crate) override_depth: usize,
}

impl Surroundings for Evaluator<'_, '_> {
    fn fingerprint(&mut self, value: &Value) -> Result<Fingerprint, EvaluationError> {
        Ok(self
            .runtime
            .extend_fingerprint(self.runtime.polynomial.start(), value)?)
    }

    fn observe_runtime(&mut self) {
        self.observed_runtime = true;
    }

    fn print(&mut self, line: String) {
        self.printed.push(line);
    }

    fn intern(&mut self, content: &str) -> Value {
        Value::String(self.table.intern(content))
    }

    fn model_value(&mut self, name: &str) -> Value {
        Value::Model(ModelValue::new(self.table.intern(name)))
    }

    fn register_get_integer(&self, key: i32) -> Option<Value> {
        self.runtime.integer_registers.get(&key).cloned()
    }

    fn register_set_integer(&mut self, key: i32, value: Value) {
        self.runtime.integer_registers.insert(key, value);
    }

    fn register_get_named(&mut self, key: &str) -> Option<Value> {
        if let Some(trace) = &self.runtime.simulation_trace {
            match key {
                "diameter" => {
                    return Some(Value::Integer(
                        i32::try_from(trace.traces).unwrap_or(i32::MAX),
                    ));
                }
                "stats" => return Some(trace.statistics(self.runtime.level, self.table)),
                _ => {}
            }
        }
        if key == "action" {
            let incoming = self
                .runtime
                .simulation_trace
                .as_ref()
                .and_then(|trace| trace.incoming(self.runtime.level));
            return Some(
                incoming
                    .cloned()
                    .unwrap_or_else(|| crate::state::search::unknown_action(self.table)),
            );
        }
        if key == "config" && self.runtime.configuration.is_some() {
            return self.runtime.configuration_record(self.table);
        }
        if key == "level" {
            return i32::try_from(self.runtime.level).ok().map(Value::Integer);
        }
        self.runtime
            .named_registers
            .get(key)
            .cloned()
            .or_else(|| self.runtime.statistics.as_ref()?.get(key, self.table))
    }

    fn all_integer(&self) -> Value {
        let mut registers = self.runtime.integer_registers.iter().collect::<Vec<_>>();
        registers.sort_unstable_by_key(|(key, _)| **key);
        let (keys, values) = registers
            .into_iter()
            .map(|(&key, value)| {
                (
                    Value::Integer(key),
                    Value::Tuple(vec![value.clone()].into()),
                )
            })
            .unzip();
        Value::Function(Rc::new(FunctionValue::over_listed(keys, values)))
    }

    fn all_named(&mut self) -> Value {
        let mut registers = self
            .runtime
            .named_registers
            .iter()
            .filter(|(key, _)| key.starts_with("s:"))
            .collect::<Vec<_>>();
        registers.sort_unstable_by_key(|(key, _)| *key);
        let (keys, values) = registers
            .into_iter()
            .map(|(key, value)| {
                (
                    Value::String(self.table.intern(key)),
                    Value::Tuple(vec![value.clone()].into()),
                )
            })
            .unzip();
        Value::Function(Rc::new(FunctionValue::over_listed(keys, values)))
    }

    fn request_exit(&mut self) {
        self.runtime.exit_requested = true;
    }

    fn register_set_named(&mut self, key: &str, value: Value) {
        self.runtime.named_registers.insert(key.to_owned(), value);
    }

    fn reserve_draw(&mut self, values: &mut Vec<Value>) -> Result<(), EvaluationError> {
        self.check_deadline()?;
        self.runtime.memory.grow(values)
    }

    fn element_random(&mut self) -> Option<&mut crate::randomization::ElementRandom> {
        self.runtime.elements.as_mut()
    }

    fn element_index(&mut self, bound: usize) -> usize {
        if let Some(generator) = &mut self.runtime.elements {
            generator.index(bound)
        } else {
            self.runtime.random_index(bound)
        }
    }

    fn random_index(&mut self, bound: usize) -> usize {
        self.runtime.random_index(bound)
    }

    fn skip_draws(&mut self, count: u64) {
        if let Some(generator) = &mut self.runtime.elements {
            generator.skip_fractions(count);
        } else {
            self.runtime.advance_random(count);
        }
    }

    fn random_unit_float(&mut self) -> Result<f64, EvaluationError> {
        self.check_deadline()?;
        Ok(self.runtime.random_unit_float())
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
        runtime: &'cache mut Box<RuntimeState>,
    ) -> Self {
        Self {
            program,
            table,
            printed,
            definition_values,
            runtime,
            observed_runtime: false,
            materialize_guard: MaterializeGuard::Idle,
            active_constants: Vec::new(),
            state_arguments: HashMap::new(),
            state_guards: Vec::new(),
            universal_depth: 0,
            pending: None,
            override_depth: 0,
        }
    }

    pub(crate) fn simulation_trace(&self) -> bool {
        self.runtime.simulation_trace.is_some()
    }

    pub(crate) fn candidate_action(&self) -> Option<Rc<Value>> {
        self.runtime.simulation_trace.as_ref()?.candidate.clone()
    }

    pub(crate) fn enter_action(
        &mut self,
        incoming: Option<&crate::state::IncomingAction>,
    ) -> Result<Option<Rc<Value>>, EvaluationError> {
        let Some(trace) = &mut self.runtime.simulation_trace else {
            return Ok(None);
        };
        let action = incoming
            .map(|incoming| {
                crate::state::search::action_record(self.program, self.table, incoming).map(Rc::new)
            })
            .transpose()
            .map_err(|error| EvaluationError::unsupported(error.to_string()))?;
        Ok(std::mem::replace(&mut trace.candidate, action))
    }

    pub(crate) fn leave_action(&mut self, previous: Option<Rc<Value>>) {
        if let Some(trace) = &mut self.runtime.simulation_trace {
            trace.candidate = previous;
        }
    }

    pub(crate) fn deferred_action(&self) -> Option<Rc<DeferredAction>> {
        self.runtime.deferred_action.clone()
    }

    pub(crate) fn restore_action(&mut self, action: Option<Rc<DeferredAction>>) {
        self.runtime.deferred_action = action;
    }

    pub(crate) fn level(&self) -> usize {
        self.runtime.level
    }

    pub(crate) fn set_level(&mut self, level: usize) {
        self.runtime.level = level;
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
        self.location_span(node, node.place)
    }

    pub(crate) fn location_span(&self, node: &Node, end: earnest_tla_syntax::Place) -> String {
        if let NodeKind::Number { written, .. } = &node.kind {
            return written.clone();
        }
        self.source_span(node, end)
    }

    pub(crate) fn source_location(&self, node: &Node) -> String {
        self.source_span(node, node.place)
    }

    fn source_span(&self, node: &Node, end: earnest_tla_syntax::Place) -> String {
        let module = self
            .program
            .module_names
            .get(node.module)
            .map_or("", String::as_str);
        format!(
            "line {line}, col {column} to line {}, col {} of module {module}",
            end.line,
            end.column,
            line = node.place.line,
            column = node.place.column,
        )
    }

    pub(crate) fn located(&self, message: &str, node: &Node) -> EvaluationError {
        EvaluationError::evaluation(format!("{message}\n{}", self.location(node)))
    }

    fn missing_state(&self, index: usize, node: &Node) -> EvaluationError {
        self.missing_variable(&self.program.variables[index], node)
    }

    fn missing_variable(&self, name: &str, node: &Node) -> EvaluationError {
        let mut error = self.located(
            &format!(
                "In evaluation, the identifier {name} is either undefined or not an operator."
            ),
            node,
        );
        error.kind = ErrorKind::MissingState;
        error
    }

    pub(crate) fn expected_boolean(&self, node: &Node) -> EvaluationError {
        EvaluationError::evaluation(format!(
            "TLC expected a boolean value, but did not find one. {}",
            self.location(node)
        ))
    }

    /// Evaluates an assumption, which TLC requires to be `TRUE` or `FALSE`.
    pub(crate) fn assumption(&mut self, node: &'program Node) -> Result<bool, EvaluationError> {
        match self.evaluate(node, &Environment::empty(), States::empty())? {
            Value::Boolean(holds) => Ok(holds),
            _ => Err(self.expected_boolean(node)),
        }
    }

    pub(crate) fn enter_instance_steps(
        program: &'program Program,
        steps: &'program [InstanceStep],
        caller: &Environment<'program>,
    ) -> Result<Environment<'program>, EvaluationError> {
        let mut current_substitutions = caller.substitutions.as_ref().map(Rc::clone);
        for step in steps {
            let (template_substitutions, step_environment, parent_substitutions) = match step.source
            {
                InstanceSource::Static(template_index) => {
                    let base = Environment::with_substitutions(
                        current_substitutions.as_ref().map(Rc::clone),
                    );
                    let bound = Self::bind_arguments(&step.arguments, caller, &base)?;
                    (
                        program.instance_templates[template_index]
                            .substitutions
                            .as_slice(),
                        bound,
                        current_substitutions,
                    )
                }
                InstanceSource::Local(depth) => {
                    let found = Rc::clone(frame(caller, depth)?);
                    let Binding::Instance {
                        substitutions,
                        environment: captured_environment,
                    } = &found.binding
                    else {
                        return Err(EvaluationError::evaluation(
                            "Attempted to access a non-instance through !.".to_owned(),
                        ));
                    };
                    let bound =
                        Self::bind_arguments(&step.arguments, caller, captured_environment)?;
                    let parent = captured_environment.substitutions.as_ref().map(Rc::clone);
                    (*substitutions, bound, parent)
                }
            };
            let mut entries = Vec::with_capacity(template_substitutions.len());
            for (identity, argument) in template_substitutions {
                let binding = match argument {
                    Argument::Value(node) => Binding::Lazy(Rc::new(Lazy {
                        node,
                        environment: step_environment.clone(),
                        value: OnceCell::new(),
                    })),
                    Argument::Operator(reference) => {
                        Self::operator_binding(reference, &step_environment)?
                    }
                };
                entries.push((*identity, binding));
            }
            current_substitutions = Some(Rc::new(SubstitutionFrame {
                token: Rc::new(()),
                entries,
                parent: parent_substitutions,
            }));
        }
        Ok(Environment::with_substitutions(current_substitutions))
    }

    pub(crate) fn exchange_session(
        &mut self,
        table: &mut InternTable,
        printed: &mut Vec<String>,
        definitions: &mut HashMap<usize, Value>,
        runtime: &mut Box<RuntimeState>,
    ) {
        std::mem::swap(self.table, table);
        std::mem::swap(self.printed, printed);
        std::mem::swap(self.definition_values, definitions);
        std::mem::swap(self.runtime, runtime);
    }

    pub(crate) fn reserve_output<T>(&mut self, output: &mut Vec<T>) -> Result<(), EvaluationError> {
        self.runtime.memory.grow(output)
    }

    pub(crate) fn check_deadline(&mut self) -> Result<(), EvaluationError> {
        if self
            .runtime
            .deadline
            .is_some_and(|end| std::time::Instant::now() >= end)
        {
            self.runtime.timed_out.set(true);
            return Err(EvaluationError::evaluation(
                "Incomplete: time limit reached".to_owned(),
            ));
        }
        Ok(())
    }

    pub(crate) fn evaluate(
        &mut self,
        node: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        self.check_deadline()?;
        match &node.kind {
            NodeKind::Literal(value) => Ok(value.clone()),
            NodeKind::Number { value, .. } => Ok(Value::Integer(*value)),
            NodeKind::Local(depth) => self.local(*depth, environment, node, states),
            NodeKind::Constant(index) => self.constant(*index, states),
            NodeKind::Parameter(identity) => self.parameter(*identity, environment, node, states),
            NodeKind::Variable(index) => match states.current.lookup(*index) {
                Some(value) => Ok(value.clone()),
                None => Err(self.missing_state(*index, node)),
            },
            NodeKind::Call { callee, arguments } => {
                self.call(callee, arguments, environment, environment, node, states)
            }
            NodeKind::Instance { steps, target } => {
                let step_environment = Self::enter_instance_steps(self.program, steps, environment)?;
                match target {
                    InstanceTarget::Call { callee, arguments } => {
                        self.call(callee, arguments, environment, &step_environment, node, states)
                    }
                    InstanceTarget::DefinedFunction(index) => {
                        self.defined_function(*index, step_environment.substitutions, states)
                    }
                }
            }
            NodeKind::DefinedFunction(index) => self.defined_function(
                *index,
                environment.substitutions.as_ref().map(Rc::clone),
                states,
            ),
            NodeKind::Prime(inner) => self.evaluate_primed(inner, environment, states),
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
            NodeKind::UnboundedQuantified { junction } => {
                let symbol = match junction {
                    Junction::Conjunction => "\\A",
                    Junction::Disjunction => "\\E",
                };
                Err(self.located(
                    &format!(
                        "TLC attempted to evaluate an unbounded {symbol}.\nMake sure that the expression is of form {symbol} x \\in S: P(x)."
                    ),
                    node,
                ))
            }
            NodeKind::UnboundedChoose => Err(self.located(
                "TLC attempted to evaluate an unbounded CHOOSE.\nMake sure that the expression is of form CHOOSE x \\in S: P(x).",
                node,
            )),
            _ => self.evaluate_structure(node, environment, states),
        }
    }

    pub(crate) fn evaluate_primed(
        &mut self,
        node: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let source = self.runtime.level;
        self.runtime.level = source + 1;
        let result = self.evaluate(node, environment, states.primed());
        self.runtime.level = source;
        result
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
                let after = self.evaluate_primed(inner, environment, states)?;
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
                        let after = self.evaluate_primed(subscript, environment, states)?;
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
                        let after = self.evaluate_primed(subscript, environment, states)?;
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
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        let found = Rc::clone(frame(environment, depth)?);
        let substitutions = environment.substitutions.as_ref().map(Rc::clone);
        self.evaluate_binding(&found.binding, Some(&found), substitutions, node, states)
    }

    fn evaluate_binding(
        &mut self,
        binding: &Binding<'program>,
        source_frame: Option<&Rc<Frame<'program>>>,
        fallback_substitutions: Option<Rc<SubstitutionFrame<'program>>>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        match binding {
            Binding::Value(value) => Ok(value.clone()),
            Binding::Lazy(lazy) => self.force(lazy, states),
            Binding::Operator(closure) => {
                if let Some(value) = closure.constant.as_ref().and_then(|cache| cache.get()) {
                    return Ok(value.clone());
                }
                let value = self.evaluate(closure.body, &closure.scope()?, states)?;
                if let Some(cache) = &closure.constant {
                    let _ = cache.set(value.clone());
                }
                Ok(value)
            }
            Binding::Definition {
                index,
                substitutions,
            } => self.call_definition(
                *index,
                &[],
                &Environment::empty(),
                substitutions.as_ref().map(Rc::clone),
                states,
            ),
            Binding::Constant(index) => self.constant(*index, states),
            Binding::Parameter {
                identity,
                substitutions,
            } => {
                let target_environment =
                    Environment::with_substitutions(substitutions.as_ref().map(Rc::clone));
                self.parameter(*identity, &target_environment, node, states)
            }
            Binding::Projected(function) => self.materialize_projected(function),
            Binding::BuiltIn(built_in) => built_in::apply(*built_in, &[], self),
            Binding::Function { bounds, body } => {
                let own = Environment {
                    locals: source_frame.map(Rc::clone),
                    substitutions: fallback_substitutions,
                };
                self.function(bounds, body, &own, states)
            }
            Binding::Instance { .. } => Err(self.located(
                "Attempted to evaluate an instance where TLC expects a value.",
                node,
            )),
            Binding::SubstitutedOperator(closure) => {
                let step_environment =
                    Self::enter_instance_steps(self.program, closure.steps, &closure.environment)?;
                self.apply_operator_reference(closure.inner, &[], &step_environment, states)
            }
        }
    }

    pub(crate) fn parameter(
        &mut self,
        identity: usize,
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        if let StateFrame::Successor(next, scope) = states.current
            && let Some(index) = environment.enabled_slot(self.program, identity, scope)
            && let Some(slot) = next.get(index)
        {
            return slot.clone().ok_or_else(|| {
                self.missing_variable(&self.program.parameters[identity].name, node)
            });
        }
        if let Some(binding) = environment.substitution(identity).cloned() {
            return self.evaluate_binding(
                &binding,
                None,
                environment.substitutions.as_ref().map(Rc::clone),
                node,
                states,
            );
        }
        let parameter = &self.program.parameters[identity];
        match parameter.root_fallback {
            Some(RootFallback::Constant(index)) => self.constant(index, states),
            Some(RootFallback::Variable(index)) => match states.current.lookup(index) {
                Some(value) => Ok(value.clone()),
                None => Err(self.missing_state(index, node)),
            },
            None => Err(EvaluationError::evaluation(format!(
                "The constant parameter {} is not assigned a value by the configuration file.",
                parameter.name
            ))),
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
            if self.active_constants.contains(&index) {
                return Err(EvaluationError::evaluation(format!(
                    "Circular substitution for constant {}.",
                    constant.name
                )));
            }
            self.active_constants.push(index);
            let result = self.call_definition(target, &[], &Environment::empty(), None, states);
            self.active_constants.pop();
            return result;
        }
        match &constant.assignment {
            Some(ConstantAssignment::Value(value)) => Ok(value.clone()),
            Some(ConstantAssignment::OperatorTable(table)) => table.apply(&[]),
            None => Err(EvaluationError::evaluation(format!(
                "The constant parameter {} is not assigned a value by the configuration file.",
                constant.name
            ))),
        }
    }

    pub(crate) fn defined_function(
        &mut self,
        index: usize,
        substitutions: Option<Rc<SubstitutionFrame<'program>>>,
        states: States<'_>,
    ) -> Evaluated {
        let (index, resolution) = self.program.resolve_definition_index(index);
        let body_substitutions = match resolution {
            OverrideStatus::Original => substitutions,
            OverrideStatus::Overridden => None,
        };
        let program = self.program;
        let definition = &program.definitions[index];
        if !matches!(definition.body, DefinitionBody::Function { .. }) {
            return self.call_definition(
                index,
                &[],
                &Environment::empty(),
                body_substitutions,
                states,
            );
        }
        if definition.constant
            && body_substitutions.is_none()
            && let Some(value) = self.definition_values.get(&index)
        {
            return Ok(value.clone());
        }
        let DefinitionBody::Function { bounds, body, .. } = &definition.body else {
            return Err(EvaluationError::evaluation(
                "A function definition has no function.".to_owned(),
            ));
        };
        let environment = Environment::with_substitutions(body_substitutions);
        let value = self.function(bounds, body, &environment, states)?;
        if definition.constant && environment.substitutions.is_none() {
            self.definition_values.insert(index, value.clone());
        }
        Ok(value)
    }

    fn call(
        &mut self,
        callee: &Callee,
        arguments: &'program [Argument],
        caller_environment: &Environment<'program>,
        target: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        match callee {
            Callee::BuiltIn(built_in) => {
                self.call_built_in(*built_in, arguments, caller_environment, node, states)
            }
            Callee::Definition(index) => self.call_definition(
                *index,
                arguments,
                caller_environment,
                target.substitutions.as_ref().map(Rc::clone),
                states,
            ),
            Callee::Constant(index) => {
                self.call_constant(*index, arguments, caller_environment, states)
            }
            Callee::Parameter(identity) => {
                if let Some(binding) = target.substitution(*identity).cloned() {
                    return self.call_binding(
                        &binding,
                        arguments,
                        caller_environment,
                        node,
                        states,
                    );
                }
                let parameter = &self.program.parameters[*identity];
                match parameter.root_fallback {
                    Some(RootFallback::Constant(index)) => {
                        self.call_constant(index, arguments, caller_environment, states)
                    }
                    Some(RootFallback::Variable(_)) => {
                        Err(self.located("Attempted to apply a value as an operator.", node))
                    }
                    None => Err(EvaluationError::evaluation(format!(
                        "The constant parameter {} is not assigned a value by the configuration file.",
                        parameter.name
                    ))),
                }
            }
            Callee::Local(depth) => {
                let found = Rc::clone(frame(target, *depth)?);
                self.call_binding(&found.binding, arguments, caller_environment, node, states)
            }
        }
    }

    fn is_evaluation_identity(&self, binding: &Binding<'program>) -> bool {
        match binding {
            Binding::BuiltIn(BuiltIn::TlcEval) => true,
            Binding::Definition { index, .. } => {
                let (resolved, _) = self.program.resolve_definition_index(*index);
                matches!(
                    self.program.definitions[resolved].body,
                    DefinitionBody::BuiltIn(BuiltIn::TlcEval)
                )
            }
            _ => false,
        }
    }

    fn call_binding(
        &mut self,
        binding: &Binding<'program>,
        arguments: &'program [Argument],
        caller_environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        if let [argument] = arguments
            && self.is_evaluation_identity(binding)
        {
            return self.evaluate_value_argument(argument, caller_environment, states);
        }
        match binding {
            Binding::Operator(closure) => {
                let bound = Self::bind_arguments(arguments, caller_environment, &closure.scope()?)?;
                self.evaluate(closure.body, &bound, states)
            }
            Binding::Definition {
                index,
                substitutions,
            } => self.call_definition(
                *index,
                arguments,
                caller_environment,
                substitutions.as_ref().map(Rc::clone),
                states,
            ),
            Binding::Constant(index) => {
                self.call_constant(*index, arguments, caller_environment, states)
            }
            Binding::Parameter {
                identity,
                substitutions,
            } => {
                let target_environment =
                    Environment::with_substitutions(substitutions.as_ref().map(Rc::clone));
                if let Some(inner) = target_environment.substitution(*identity).cloned() {
                    return self.call_binding(&inner, arguments, caller_environment, node, states);
                }
                let parameter = &self.program.parameters[*identity];
                match parameter.root_fallback {
                    Some(RootFallback::Constant(index)) => {
                        self.call_constant(index, arguments, caller_environment, states)
                    }
                    Some(RootFallback::Variable(_)) => {
                        Err(self.located("Attempted to apply a value as an operator.", node))
                    }
                    None => Err(EvaluationError::evaluation(format!(
                        "The constant parameter {} is not assigned a value by the configuration file.",
                        parameter.name
                    ))),
                }
            }
            Binding::BuiltIn(built_in) => {
                self.call_built_in(*built_in, arguments, caller_environment, node, states)
            }
            Binding::SubstitutedOperator(closure) => {
                let step_environment =
                    Self::enter_instance_steps(self.program, closure.steps, &closure.environment)?;
                self.call_operator_reference(
                    closure.inner,
                    arguments,
                    caller_environment,
                    &step_environment,
                    node,
                    states,
                )
            }
            _ => Err(self.located("Attempted to apply a value as an operator.", node)),
        }
    }

    fn call_operator_reference(
        &mut self,
        reference: &'program OperatorReference,
        arguments: &'program [Argument],
        caller_environment: &Environment<'program>,
        target_environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        match reference {
            OperatorReference::Callee(callee) => self.call(
                callee,
                arguments,
                caller_environment,
                target_environment,
                node,
                states,
            ),
            OperatorReference::Lambda(body) => {
                let bound =
                    Self::bind_arguments(arguments, caller_environment, target_environment)?;
                self.evaluate(body, &bound, states)
            }
            OperatorReference::Substituted { steps, inner, .. } => {
                let step_environment =
                    Self::enter_instance_steps(self.program, steps, target_environment)?;
                self.call_operator_reference(
                    inner,
                    arguments,
                    caller_environment,
                    &step_environment,
                    node,
                    states,
                )
            }
        }
    }

    fn call_constant(
        &mut self,
        index: usize,
        arguments: &'program [Argument],
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let constant = &self.program.constants[index];
        if let Some(target) = constant.override_definition {
            return self.call_definition(target, arguments, environment, None, states);
        }
        if arguments.is_empty() {
            return self.constant(index, states);
        }
        match &constant.assignment {
            Some(ConstantAssignment::Value(value)) => Ok(value.clone()),
            Some(ConstantAssignment::OperatorTable(table)) => {
                let values = self.argument_values(arguments, environment, states)?;
                table.apply(&values)
            }
            None => Err(EvaluationError::evaluation(format!(
                "The constant parameter {} is not assigned a value by the configuration file.",
                constant.name
            ))),
        }
    }

    pub(crate) fn expand_override<Output>(
        &mut self,
        target: usize,
        expand: impl FnOnce(&mut Self) -> Result<Output, EvaluationError>,
    ) -> Result<Output, EvaluationError> {
        if self.override_depth >= crate::state::EXPANSION_LIMIT {
            return Err(EvaluationError::unsupported(format!(
                "Recursive or deeply nested configuration override of {}",
                self.program.definitions[target].name
            )));
        }
        self.override_depth += 1;
        let result = expand(self);
        self.override_depth -= 1;
        result
    }

    pub(crate) fn call_definition(
        &mut self,
        index: usize,
        arguments: &'program [Argument],
        caller_environment: &Environment<'program>,
        callee_substitutions: Option<Rc<SubstitutionFrame<'program>>>,
        states: States<'_>,
    ) -> Evaluated {
        let (index, resolution) = self.program.resolve_definition_index(index);
        if resolution == OverrideStatus::Overridden {
            return self.expand_override(index, |evaluator| {
                evaluator.call_definition(index, arguments, caller_environment, None, states)
            });
        }
        let body_substitutions = callee_substitutions;
        let program = self.program;
        let definition = &program.definitions[index];
        match &definition.body {
            DefinitionBody::BuiltIn(built_in) => {
                self.call_built_in_arguments(*built_in, arguments, caller_environment, states)
            }
            DefinitionBody::ConstantValue(value) => Ok(value.clone()),
            DefinitionBody::OperatorTable(table) => {
                let values = self.argument_values(arguments, caller_environment, states)?;
                table.apply(&values)
            }
            DefinitionBody::Expression(body) => {
                let target_environment = Environment::with_substitutions(body_substitutions);
                if arguments.is_empty() {
                    if let Some(checks) = &program.range_checks[index]
                        && target_environment.substitutions.is_none()
                        && let StateFrame::Full(values) = states.current
                        && values.len() == program.variables.len()
                    {
                        for check in checks {
                            if !check.holds(values)? {
                                return Ok(Value::Boolean(false));
                            }
                        }
                        return Ok(Value::Boolean(true));
                    }
                    if definition.constant && target_environment.substitutions.is_none() {
                        if let Some(value) = self.definition_values.get(&index) {
                            return Ok(value.clone());
                        }
                        let value = self.evaluate(body, &target_environment, states)?;
                        self.definition_values.insert(index, value.clone());
                        return Ok(value);
                    }
                    return self.evaluate(body, &target_environment, states);
                }
                let bound =
                    Self::bind_arguments(arguments, caller_environment, &target_environment)?;
                self.evaluate(body, &bound, states)
            }
            DefinitionBody::Function { .. } => {
                self.defined_function(index, body_substitutions, states)
            }
            DefinitionBody::Unsupported(message) => {
                Err(EvaluationError::unsupported(message.clone()))
            }
        }
    }

    fn trace(&mut self, states: States<'_>) -> Evaluated {
        self.observed_runtime = true;
        let variables = &self.program.variables;
        let missing = variables
            .iter()
            .enumerate()
            .filter(|(index, _)| states.current.lookup(*index).is_none())
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            return Err(EvaluationError::evaluation(format!(
                "In evaluating TLCExt!Trace, the state is not completely specified yet (variable{} {} undefined).",
                if missing.len() == 1 { "" } else { "s" },
                missing.join(", ")
            )));
        }
        let unavailable = || {
            EvaluationError::unsupported(
                "Trace needs a predecessor path in this evaluation context".to_owned(),
            )
        };
        let mut count = self.runtime.level.saturating_sub(1);
        let mut index = self.runtime.history.as_ref().ok_or_else(unavailable)?.tip;
        let names: Vec<_> = variables
            .iter()
            .map(|name| self.table.intern(name))
            .collect();
        let simulation = self.runtime.simulation_trace.as_ref();
        let include_action = simulation.is_some();
        let mut names = names;
        if include_action {
            if variables.iter().any(|name| name == "_action") {
                return Err(EvaluationError::unsupported(
                    "Simulation Trace requires a distinct _action field".to_owned(),
                ));
            }
            names.push(self.table.intern("_action"));
        }
        let record = |mut values: Vec<Value>, action: Option<&Value>| {
            if include_action {
                values.push(
                    action
                        .ok_or_else(|| {
                            EvaluationError::unsupported(
                                "Trace needs the incoming simulation action".to_owned(),
                            )
                        })?
                        .clone(),
                );
            }
            Ok::<_, EvaluationError>(Value::Record(Rc::new(RecordValue::new(
                names.clone(),
                values,
            ))))
        };
        let mut current = simulation.and_then(|trace| {
            if self.runtime.level <= 1 {
                trace.initial.clone()
            } else {
                trace.candidate.clone()
            }
        });
        let mut records = Vec::new();
        while count > 0 {
            self.check_deadline()?;
            self.reserve_output(&mut records)?;
            let entry = self
                .runtime
                .history
                .as_ref()
                .and_then(|history| history.states.get(index?))
                .ok_or_else(unavailable)?;
            index = entry.parent;
            if entry.level == self.runtime.level {
                current.clone_from(&entry.action);
            }
            if entry.level > count {
                continue;
            }
            if entry.level != count {
                return Err(unavailable());
            }
            records.push(record(entry.values.to_vec(), entry.action.as_deref())?);
            count -= 1;
        }
        records.reverse();
        let values = (0..variables.len())
            .filter_map(|index| states.current.lookup(index).cloned())
            .collect();
        records.push(record(values, current.as_deref())?);
        Ok(Value::Tuple(records.into()))
    }

    fn call_built_in_arguments(
        &mut self,
        built_in: BuiltIn,
        arguments: &'program [Argument],
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        match (built_in, arguments) {
            (BuiltIn::TlcDefer, [Argument::Value(body)]) => {
                self.observed_runtime = true;
                if self.runtime.collecting_actions && !states.current.is_none() {
                    self.runtime.deferred_action =
                        Some(Rc::new(DeferredAction::capture(body, environment, states)?));
                }
                Ok(Value::Boolean(true))
            }
            (BuiltIn::Trace, []) => self.trace(states),
            (BuiltIn::SelectSeq, [sequence_argument, predicate_argument]) => {
                let sequence =
                    self.evaluate_value_argument(sequence_argument, environment, states)?;
                built_in::wrap_java_method(
                    built_in,
                    self.select_sequence(&sequence, predicate_argument, environment, states),
                )
            }
            (BuiltIn::SortSeq, [sequence_argument, comparator_argument]) => {
                self.sort_sequence(sequence_argument, comparator_argument, environment, states)
            }
            (BuiltIn::BagOfAll, [operator_argument, bag_argument]) => {
                self.bag_of_all(operator_argument, bag_argument, environment, states)
            }
            (BuiltIn::AssertError, [expected_argument, expression_argument]) => {
                self.assert_error(expected_argument, expression_argument, environment, states)
            }
            (BuiltIn::TlcEvalDefinition, [name_argument]) => built_in::wrap_java_method(
                BuiltIn::TlcEvalDefinition,
                self.tlc_eval_definition(name_argument, environment, states),
            ),
            (BuiltIn::TlcEval, [Argument::Value(node)]) => built_in::wrap_java_method(
                built_in,
                self.cached_argument(node, None, environment, states),
            ),
            (BuiltIn::TlcCache, [Argument::Value(node), key]) => {
                self.observe_runtime();
                self.cached_argument(node, Some(key), environment, states)
            }
            (_, [Argument::Value(left), Argument::Value(right)]) => {
                let operands = [
                    self.evaluate(left, environment, states)?,
                    self.evaluate(right, environment, states)?,
                ];
                built_in::apply(built_in, &operands, self)
            }
            _ => {
                let values = self.argument_values(arguments, environment, states)?;
                built_in::apply(built_in, &values, self)
            }
        }
    }

    fn cached_argument(
        &mut self,
        node: &'program Node,
        closure: Option<&'program Argument>,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let level = (node.module == 0 && environment.substitutions.is_none())
            .then(|| self.program.argument_levels.get(&node.place).copied())
            .flatten()
            .filter(|_| {
                self.program.definition_overrides.is_empty()
                    || (environment.locals.is_none() && self.program.is_constant(node))
            });
        let key = match (level, closure) {
            (Some(0), None) if environment.locals.is_none() => Some(Value::Boolean(false)),
            (Some(0), Some(argument)) => {
                Some(self.evaluate_value_argument(argument, environment, states)?)
            }
            (Some(1), Some(argument)) => {
                let key = self.evaluate_value_argument(argument, environment, states.unprimed())?;
                match states.current {
                    StateFrame::Full(values) => Some(Value::Tuple(
                        vec![Value::Tuple(values.to_vec().into()), key].into(),
                    )),
                    _ => None,
                }
            }
            _ => None,
        };
        let cache_key = if let Some(key) = key {
            let bucket = (
                node.place,
                self.runtime
                    .extend_fingerprint(self.runtime.polynomial.start(), &key)?,
            );
            let cache = if level == Some(1) {
                &self.state_arguments
            } else {
                &self.runtime.cached_arguments
            };
            if let Some(entries) = cache.get(&bucket) {
                for (previous, value) in entries {
                    if previous.equals(&key)? {
                        return Ok(value.clone());
                    }
                }
            }
            Some((bucket, key))
        } else {
            None
        };
        let mut value = self.evaluate(node, environment, states)?;
        if closure.is_none() {
            value = built_in::evaluate_tlc_value(&value)?;
        }
        if let Some((bucket, key)) = cache_key {
            let cache = if level == Some(1) {
                &mut self.state_arguments
            } else {
                &mut self.runtime.cached_arguments
            };
            cache.entry(bucket).or_default().push((key, value.clone()));
        }
        Ok(value)
    }

    fn evaluate_value_argument(
        &mut self,
        argument: &'program Argument,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        match argument {
            Argument::Value(node) => self.evaluate(node, environment, states),
            Argument::Operator(_) => Err(EvaluationError::evaluation(
                "An operator was given where TLC computes a value.".to_owned(),
            )),
        }
    }

    fn operator_argument(
        argument: &'program Argument,
    ) -> Result<&'program OperatorReference, EvaluationError> {
        match argument {
            Argument::Operator(reference) => Ok(reference),
            Argument::Value(_) => Err(EvaluationError::evaluation(
                "A value was given where TLC expects an operator.".to_owned(),
            )),
        }
    }

    fn select_sequence(
        &mut self,
        sequence: &Value,
        predicate_argument: &'program Argument,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let Some(elements) = sequence.as_tuple() else {
            return Err(EvaluationError::evaluation(format!(
                "The first argument of SelectSeq should be a sequence, but instead it is:\n{}",
                shown(sequence)?
            )));
        };
        if elements.is_empty() {
            return Ok(Value::Tuple(Rc::from([])));
        }
        let predicate = Self::operator_argument(predicate_argument)?;
        let mut selected = Vec::new();
        for element in elements.iter() {
            let outcome = self.apply_operator_reference(
                predicate,
                std::slice::from_ref(element),
                environment,
                states,
            )?;
            match outcome {
                Value::Boolean(true) => selected.push(element.clone()),
                Value::Boolean(false) => {}
                _ => {
                    let representation = self.operator_display(predicate, environment)?;
                    return Err(EvaluationError::evaluation(format!(
                        "The second argument of SelectSeq should be a boolean-valued operator, but instead it is:\n{representation}"
                    )));
                }
            }
        }
        Ok(Value::Tuple(Rc::from(selected)))
    }

    fn sort_sequence(
        &mut self,
        sequence_argument: &'program Argument,
        comparator_argument: &'program Argument,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let sequence = self.evaluate_value_argument(sequence_argument, environment, states)?;
        let Some(elements) = sequence.as_tuple() else {
            return Err(EvaluationError::evaluation(format!(
                "The first argument of SortSeq should be a natural number, but instead it is:\n{}",
                shown(&sequence)?
            )));
        };
        let comparator = Self::operator_argument(comparator_argument)?;
        if elements.is_empty() {
            return Ok(Value::Tuple(Rc::from([])));
        }
        let mut sorted = elements.to_vec();
        for i in 1..sorted.len() {
            let candidate = sorted[i].clone();
            let mut j = i;
            while j > 0 {
                let ordered = self.apply_operator_reference(
                    comparator,
                    &[candidate.clone(), sorted[j - 1].clone()],
                    environment,
                    states,
                )?;
                let Value::Boolean(precedes) = ordered else {
                    return Err(EvaluationError::evaluation(format!(
                        "The second argument of SortSeq should be a boolean function, but instead it is:\n{}",
                        shown(&ordered)?
                    )));
                };
                if precedes {
                    sorted[j] = sorted[j - 1].clone();
                    j -= 1;
                } else {
                    break;
                }
            }
            sorted[j] = candidate;
        }
        Ok(Value::Tuple(Rc::from(sorted)))
    }

    fn bag_of_all(
        &mut self,
        operator_argument: &'program Argument,
        bag_argument: &'program Argument,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let operator = Self::operator_argument(operator_argument)?;
        let bag = self.evaluate_value_argument(bag_argument, environment, states)?;
        let Some(function) = bag.as_function()? else {
            return Err(EvaluationError::evaluation(format!(
                "The second argument of BagOfAll should be a function with a finite domain, but instead it is:\n{}",
                shown(&bag)?
            )));
        };
        let mut domain: Vec<Value> = Vec::new();
        let mut counts: Vec<Value> = Vec::new();
        for (element, count_value) in built_in::function_domain_values(&function)
            .iter()
            .zip(function.values())
        {
            let mapped = self.apply_operator_reference(
                operator,
                std::slice::from_ref(element),
                environment,
                states,
            )?;
            let mut matched = false;
            for (existing, existing_count) in domain.iter().zip(counts.iter_mut()) {
                if mapped.equals(existing)? {
                    let current = crate::bags::integer_count(existing_count)?;
                    let added = crate::bags::integer_count(count_value)?;
                    *existing_count = Value::Integer(crate::bags::add_counts(current, added)?);
                    matched = true;
                    break;
                }
            }
            if !matched {
                domain.push(mapped);
                counts.push(count_value.clone());
            }
        }
        Ok(Value::Function(Rc::new(FunctionValue::over_listed(
            domain, counts,
        ))))
    }

    fn assert_error(
        &mut self,
        expected_argument: &'program Argument,
        expression_argument: &'program Argument,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let Argument::Value(expression_node) = expression_argument else {
            return Err(EvaluationError::evaluation(
                "An operator was given where TLC computes a value.".to_owned(),
            ));
        };
        let Err(error) = self.evaluate(expression_node, environment, states) else {
            return Ok(Value::Boolean(false));
        };
        if error.kind == ErrorKind::Unsupported {
            return Err(error);
        }
        let expected = self.evaluate_value_argument(expected_argument, environment, states)?;
        let Value::String(text) = expected else {
            return Err(EvaluationError::assertion(format!(
                "The first argument of AssertError should be a string, but instead it is:\n{}",
                shown(&expected)?
            )));
        };
        Ok(Value::Boolean(text.content() == error.message()))
    }

    fn tlc_eval_definition(
        &mut self,
        name_argument: &'program Argument,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let name_value = self.evaluate_value_argument(name_argument, environment, states)?;
        let Value::String(text) = &name_value else {
            return Err(EvaluationError::assertion(format!(
                "The argument of TLCEvalDefinition should be a string, but instead it is:\n{}",
                shown(&name_value)?
            )));
        };
        match self.program.root_symbols.get(text.content()).copied() {
            Some(RootSymbol::Definition(index)) => {
                let (resolved, _) = self.program.resolve_definition_index(index);
                let definition = &self.program.definitions[resolved];
                if !definition.parameters.is_empty() {
                    return Err(EvaluationError::assertion(format!(
                        "The argument of TLCEvalDefinition should be a a zero-arity definition, but instead it is:\n{}",
                        definition.signature
                    )));
                }
                self.call_definition(resolved, &[], &Environment::empty(), None, states)
            }
            Some(RootSymbol::Function(index)) => {
                let (resolved, _) = self.program.resolve_definition_index(index);
                self.call_definition(resolved, &[], &Environment::empty(), None, states)
            }
            _ => Err(EvaluationError::assertion(format!(
                "The argument of TLCEvalDefinition should be a name of a definition reachable from the root module, but instead it is:\n{}",
                shown(&name_value)?
            ))),
        }
    }

    fn apply_operator_reference(
        &mut self,
        reference: &'program OperatorReference,
        values: &[Value],
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        match reference {
            OperatorReference::Callee(Callee::Definition(index)) => self.apply_definition_values(
                *index,
                values,
                environment.substitutions.as_ref().map(Rc::clone),
                states,
            ),
            OperatorReference::Callee(Callee::Constant(index)) => {
                self.apply_constant_values(*index, values, states)
            }
            OperatorReference::Callee(Callee::BuiltIn(built_in)) => {
                built_in::apply(*built_in, values, self)
            }
            OperatorReference::Callee(Callee::Parameter(identity)) => {
                if let Some(binding) = environment.substitution(*identity).cloned() {
                    return self.apply_binding_values(&binding, values, states);
                }
                let parameter = &self.program.parameters[*identity];
                match parameter.root_fallback {
                    Some(RootFallback::Constant(index)) => {
                        self.apply_constant_values(index, values, states)
                    }
                    Some(RootFallback::Variable(_)) => Err(EvaluationError::evaluation(
                        "Attempted to apply a value as an operator.".to_owned(),
                    )),
                    None => Err(EvaluationError::evaluation(format!(
                        "The constant parameter {} is not assigned a value by the configuration file.",
                        parameter.name
                    ))),
                }
            }
            OperatorReference::Callee(Callee::Local(depth)) => {
                let found = Rc::clone(frame(environment, *depth)?);
                self.apply_binding_values(&found.binding, values, states)
            }
            OperatorReference::Lambda(body) => {
                let mut bound = environment.clone();
                for value in values {
                    bound = bind(&bound, Binding::Value(value.clone()));
                }
                self.evaluate(body, &bound, states)
            }
            OperatorReference::Substituted { steps, inner, .. } => {
                let step_environment =
                    Self::enter_instance_steps(self.program, steps, environment)?;
                self.apply_operator_reference(inner, values, &step_environment, states)
            }
        }
    }

    fn apply_binding_values(
        &mut self,
        binding: &Binding<'program>,
        values: &[Value],
        states: States<'_>,
    ) -> Evaluated {
        match binding {
            Binding::Operator(closure) => {
                let mut bound = closure.scope()?;
                for value in values {
                    bound = bind(&bound, Binding::Value(value.clone()));
                }
                self.evaluate(closure.body, &bound, states)
            }
            Binding::Definition {
                index,
                substitutions,
            } => self.apply_definition_values(
                *index,
                values,
                substitutions.as_ref().map(Rc::clone),
                states,
            ),
            Binding::Constant(index) => self.apply_constant_values(*index, values, states),
            Binding::Parameter {
                identity,
                substitutions,
            } => {
                let target_environment =
                    Environment::with_substitutions(substitutions.as_ref().map(Rc::clone));
                if let Some(inner) = target_environment.substitution(*identity).cloned() {
                    return self.apply_binding_values(&inner, values, states);
                }
                let parameter = &self.program.parameters[*identity];
                match parameter.root_fallback {
                    Some(RootFallback::Constant(index)) => {
                        self.apply_constant_values(index, values, states)
                    }
                    Some(RootFallback::Variable(_)) => Err(EvaluationError::evaluation(
                        "Attempted to apply a value as an operator.".to_owned(),
                    )),
                    None => Err(EvaluationError::evaluation(format!(
                        "The constant parameter {} is not assigned a value by the configuration file.",
                        parameter.name
                    ))),
                }
            }
            Binding::BuiltIn(built_in) => built_in::apply(*built_in, values, self),
            Binding::SubstitutedOperator(closure) => {
                let step_environment =
                    Self::enter_instance_steps(self.program, closure.steps, &closure.environment)?;
                self.apply_operator_reference(closure.inner, values, &step_environment, states)
            }
            _ => Err(EvaluationError::evaluation(
                "Attempted to apply a value as an operator.".to_owned(),
            )),
        }
    }

    fn apply_definition_values(
        &mut self,
        index: usize,
        values: &[Value],
        substitutions: Option<Rc<SubstitutionFrame<'program>>>,
        states: States<'_>,
    ) -> Evaluated {
        let (resolved, resolution) = self.program.resolve_definition_index(index);
        if resolution == OverrideStatus::Overridden {
            return self.expand_override(resolved, |evaluator| {
                evaluator.apply_definition_values(resolved, values, None, states)
            });
        }
        let body_substitutions = substitutions;
        let definition = &self.program.definitions[resolved];
        match &definition.body {
            DefinitionBody::BuiltIn(built_in) => built_in::apply(*built_in, values, self),
            DefinitionBody::ConstantValue(value) => Ok(value.clone()),
            DefinitionBody::OperatorTable(table) => table.apply(values),
            DefinitionBody::Expression(body) => {
                let base = Environment::with_substitutions(body_substitutions);
                if values.is_empty() && definition.constant && base.substitutions.is_none() {
                    if let Some(value) = self.definition_values.get(&resolved) {
                        return Ok(value.clone());
                    }
                    let value = self.evaluate(body, &base, states)?;
                    self.definition_values.insert(resolved, value.clone());
                    return Ok(value);
                }
                let mut bound = base;
                for value in values {
                    bound = bind(&bound, Binding::Value(value.clone()));
                }
                self.evaluate(body, &bound, states)
            }
            DefinitionBody::Function { .. } => {
                self.defined_function(resolved, body_substitutions, states)
            }
            DefinitionBody::Unsupported(message) => {
                Err(EvaluationError::unsupported(message.clone()))
            }
        }
    }

    fn apply_constant_values(
        &mut self,
        index: usize,
        values: &[Value],
        states: States<'_>,
    ) -> Evaluated {
        let constant = &self.program.constants[index];
        if let Some(target) = constant.override_definition {
            return self.apply_definition_values(target, values, None, states);
        }
        if values.is_empty() {
            return self.constant(index, states);
        }
        match &constant.assignment {
            Some(ConstantAssignment::Value(value)) => Ok(value.clone()),
            Some(ConstantAssignment::OperatorTable(table)) => table.apply(values),
            None => Err(EvaluationError::evaluation(format!(
                "The constant parameter {} is not assigned a value by the configuration file.",
                constant.name
            ))),
        }
    }

    fn operator_display(
        &self,
        reference: &'program OperatorReference,
        environment: &Environment<'program>,
    ) -> Result<String, EvaluationError> {
        match reference {
            OperatorReference::Callee(Callee::Definition(index)) => {
                self.definition_display(*index, None)
            }
            OperatorReference::Callee(Callee::Constant(index)) => self.constant_display(*index),
            OperatorReference::Callee(Callee::BuiltIn(built_in)) => {
                Ok(format!("<Operator {}>", built_in.symbol()))
            }
            OperatorReference::Callee(Callee::Parameter(identity)) => {
                if let Some(binding) = environment.substitution(*identity) {
                    return self.binding_display(binding, None);
                }
                let parameter = &self.program.parameters[*identity];
                match parameter.root_fallback {
                    Some(RootFallback::Constant(index)) => self.constant_display(index),
                    _ => Ok(format!("<Operator {}>", parameter.name)),
                }
            }
            OperatorReference::Callee(Callee::Local(depth)) => {
                self.binding_display(&frame(environment, *depth)?.binding, None)
            }
            OperatorReference::Lambda(_) => Ok("<Operator LAMBDA>".to_owned()),
            OperatorReference::Substituted {
                steps,
                inner,
                display_name,
            } => {
                let step_environment =
                    Self::enter_instance_steps(self.program, steps, environment)?;
                self.substituted_operator_display(inner, &step_environment, display_name)
            }
        }
    }

    fn substituted_operator_display(
        &self,
        reference: &'program OperatorReference,
        environment: &Environment<'program>,
        fallback_name: &str,
    ) -> Result<String, EvaluationError> {
        match reference {
            OperatorReference::Callee(Callee::Definition(index)) => {
                self.definition_display(*index, Some(fallback_name))
            }
            OperatorReference::Callee(Callee::Constant(index)) => self.constant_display(*index),
            OperatorReference::Callee(Callee::Parameter(identity)) => {
                if let Some(binding) = environment.substitution(*identity) {
                    return self.binding_display(binding, Some(fallback_name));
                }
                Ok(format!("<Operator {fallback_name}>"))
            }
            OperatorReference::Substituted {
                steps,
                inner,
                display_name,
            } => {
                let next_environment =
                    Self::enter_instance_steps(self.program, steps, environment)?;
                self.substituted_operator_display(inner, &next_environment, display_name)
            }
            _ => Ok(format!("<Operator {fallback_name}>")),
        }
    }

    fn definition_display(
        &self,
        index: usize,
        preferred_name: Option<&str>,
    ) -> Result<String, EvaluationError> {
        let (resolved, status) = self.program.resolve_definition_index(index);
        let definition = &self.program.definitions[resolved];
        if let DefinitionBody::OperatorTable(table) = &definition.body {
            return Ok(table.format()?);
        }
        let name = match status {
            OverrideStatus::Original => preferred_name.unwrap_or(definition.name.as_str()),
            OverrideStatus::Overridden => definition.name.as_str(),
        };
        Ok(format!("<Operator {name}>"))
    }

    fn constant_display(&self, index: usize) -> Result<String, EvaluationError> {
        let constant = &self.program.constants[index];
        if let Some(target) = constant.override_definition {
            return self.definition_display(target, None);
        }
        if let Some(ConstantAssignment::OperatorTable(table)) = &constant.assignment {
            return Ok(table.format()?);
        }
        Ok(format!("<Operator {}>", constant.name))
    }

    fn binding_display(
        &self,
        binding: &Binding<'program>,
        preferred_name: Option<&str>,
    ) -> Result<String, EvaluationError> {
        match binding {
            Binding::Definition { index, .. } => self.definition_display(*index, preferred_name),
            Binding::Constant(index) => self.constant_display(*index),
            Binding::BuiltIn(built_in) => Ok(format!("<Operator {}>", built_in.symbol())),
            Binding::Parameter {
                identity,
                substitutions,
            } => {
                let target_environment =
                    Environment::with_substitutions(substitutions.as_ref().map(Rc::clone));
                if let Some(inner) = target_environment.substitution(*identity) {
                    return self.binding_display(inner, preferred_name);
                }
                let parameter = &self.program.parameters[*identity];
                match parameter.root_fallback {
                    Some(RootFallback::Constant(index)) => self.constant_display(index),
                    _ => Ok(format!("<Operator {}>", parameter.name)),
                }
            }
            Binding::SubstitutedOperator(closure) => {
                let step_environment =
                    Self::enter_instance_steps(self.program, closure.steps, &closure.environment)?;
                self.substituted_operator_display(
                    closure.inner,
                    &step_environment,
                    closure.display_name,
                )
            }
            _ => Ok(format!("<Operator {}>", preferred_name.unwrap_or("LAMBDA"))),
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
            bound = bind(&bound, binding);
        }
        Ok(bound)
    }

    fn operator_binding(
        reference: &'program OperatorReference,
        caller: &Environment<'program>,
    ) -> Result<Binding<'program>, EvaluationError> {
        let binding = match reference {
            OperatorReference::Callee(Callee::Definition(index)) => Binding::Definition {
                index: *index,
                substitutions: caller.substitutions.as_ref().map(Rc::clone),
            },
            OperatorReference::Callee(Callee::Constant(index)) => Binding::Constant(*index),
            OperatorReference::Callee(Callee::Parameter(identity)) => Binding::Parameter {
                identity: *identity,
                substitutions: caller.substitutions.as_ref().map(Rc::clone),
            },
            OperatorReference::Callee(Callee::BuiltIn(built_in)) => Binding::BuiltIn(*built_in),
            OperatorReference::Callee(Callee::Local(depth)) => {
                frame(caller, *depth)?.binding.clone()
            }
            OperatorReference::Lambda(body) => Binding::Operator(Rc::new(Closure {
                recursive: None,
                constant: None,
                body,
                environment: caller.clone(),
            })),
            OperatorReference::Substituted {
                steps,
                inner,
                display_name,
            } => Binding::SubstitutedOperator(Rc::new(SubstitutedClosure {
                steps,
                inner,
                environment: caller.clone(),
                display_name,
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
        if built_in == BuiltIn::Domain
            && let [Argument::Value(function)] = arguments
            && let Some(domain) = self.project(function, &[], environment, states)
        {
            return domain;
        }
        if matches!(
            built_in,
            BuiltIn::In
                | BuiltIn::NotIn
                | BuiltIn::Intersection
                | BuiltIn::Difference
                | BuiltIn::SubsetOf
        ) && let [Argument::Value(left), Argument::Value(right)] = arguments
            && let Some((set, scope)) = self.filtered_operand(right, environment)
        {
            let operand = self.evaluate(left, environment, states)?;
            return self.filtered_operation(built_in, operand, set, &scope, states);
        }
        if !matches!(
            built_in,
            BuiltIn::Not | BuiltIn::Equivalent | BuiltIn::Domain | BuiltIn::SubsetOf
        ) {
            return self.call_built_in_arguments(built_in, arguments, environment, states);
        }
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
            (BuiltIn::SubsetOf, [left, _right]) if !left.is_enumerable() => Err(self.located(
                "Attempted to evaluate an expression of form S \\subseteq T, but S was not enumerable.",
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
        Self::let_with_constants(definitions, environment, &mut std::iter::empty())
    }

    pub(crate) fn let_with_constants(
        definitions: &'program [crate::program::LetDefinition],
        environment: &Environment<'program>,
        constants: &mut impl Iterator<Item = Rc<OnceCell<Value>>>,
    ) -> Environment<'program> {
        let mut inner = environment.clone();
        for definition in definitions {
            let binding = match &definition.body {
                LetBody::Recursive(group) => {
                    inner = Closure::group_scope(&inner, group, 0);
                    continue;
                }
                LetBody::Expression(expression) => Binding::Operator(Rc::new(Closure {
                    recursive: None,
                    constant: constants.next(),
                    body: expression,
                    environment: inner.clone(),
                })),
                LetBody::Function { bounds, body } => Binding::Function { bounds, body },
                LetBody::Instance { substitutions } => Binding::Instance {
                    substitutions,
                    environment: inner.clone(),
                },
            };
            inner = bind(&inner, binding);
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
            let elements = sets::Domain::new(&set)?;
            if bound.tuple {
                slots.push(Slot {
                    elements,
                    parts: Some(bound.names.len()),
                });
                continue;
            }
            for _ in 0..bound.names.len() {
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
            bound = Self::bind_element(bound, slot.parts, element)?;
        }
        Ok(bound)
    }

    fn bind_element(
        mut bound: Environment<'program>,
        parts: Option<usize>,
        element: &Value,
    ) -> Result<Environment<'program>, EvaluationError> {
        match parts {
            None => bound = bind(&bound, Binding::Value(element.clone())),
            Some(count) => {
                let parts = Self::tuple_parts(element, count)?;
                for part in parts.iter() {
                    bound = bind(&bound, Binding::Value(part.clone()));
                }
            }
        }
        Ok(bound)
    }

    /// Every choice of one element from each slot, the last slot changing fastest.
    pub(crate) fn choices(slots: &[Slot]) -> impl Iterator<Item = Vec<Value>> {
        Self::positions(slots).map(move |positions| {
            slots
                .iter()
                .zip(positions)
                .map(|(slot, index)| slot.elements.at(index))
                .collect()
        })
    }

    pub(crate) fn choice_count(slots: &[Slot]) -> Option<usize> {
        slots
            .iter()
            .try_fold(1_usize, |size, slot| size.checked_mul(slot.elements.len()))
    }

    pub(crate) fn choice_at(slots: &[Slot], mut position: usize) -> Vec<Value> {
        let mut values = Vec::with_capacity(slots.len());
        for slot in slots {
            let len = slot.elements.len();
            values.push(slot.elements.at(position % len));
            position /= len;
        }
        values
    }

    fn positions(slots: &[Slot]) -> impl Iterator<Item = Vec<usize>> {
        std::iter::successors(Self::first_position(slots), move |previous| {
            Self::advance_position(slots, previous.clone())
        })
    }

    fn tuple_parts(element: &Value, count: usize) -> Result<Rc<[Value]>, EvaluationError> {
        if let Some(tuple) = element.as_tuple().filter(|tuple| tuple.len() == count) {
            return Ok(tuple);
        }
        Err(EvaluationError::evaluation(format!(
            "Attempted to bind the value\n{}\nto a tuple of {count} names.",
            shown(element)?
        )))
    }

    pub(crate) fn validate_patterns(&mut self, slots: &[Slot]) -> Result<(), EvaluationError> {
        for slot in slots {
            if let Some(count) = slot.parts {
                for element in slot.elements.iter() {
                    self.check_deadline()?;
                    Self::tuple_parts(&element, count)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn has_choices(slots: &[Slot]) -> bool {
        slots.iter().all(|slot| slot.elements.len() > 0)
    }

    pub(crate) fn first_position(slots: &[Slot]) -> Option<Vec<usize>> {
        Self::has_choices(slots).then(|| vec![0; slots.len()])
    }

    pub(crate) fn advance_position(
        slots: &[Slot],
        mut positions: Vec<usize>,
    ) -> Option<Vec<usize>> {
        for (position, slot) in positions.iter_mut().zip(slots).rev() {
            *position += 1;
            if *position < slot.elements.len() {
                return Some(positions);
            }
            *position = 0;
        }
        None
    }

    pub(crate) fn bind_position(
        slots: &[Slot],
        positions: &[usize],
        environment: &Environment<'program>,
    ) -> Result<Environment<'program>, EvaluationError> {
        let mut bound = environment.clone();
        for (slot, &index) in slots.iter().zip(positions) {
            bound = Self::bind_element(bound, slot.parts, &slot.elements.at(index))?;
        }
        Ok(bound)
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
        let elements = if matches!(set, Value::Interval(_))
            || matches!(&set, Value::Lazy(lazy) if matches!(lazy.as_ref(), LazySet::PowerSet(_)))
        {
            sets::Domain::new(&set)?
        } else {
            let Some(listed) = set.enumerated()? else {
                return Err(self.located(
                        "Attempted to compute the value of an expression of\nform CHOOSE x \\in S: P, but S was not enumerable.",
                        node,
                    ));
            };
            sets::Domain::Listed(listed.elements().into())
        };
        let slot = Slot {
            elements,
            parts: bound.tuple.then_some(bound.names.len()),
        };
        let slots = [slot];
        for element in slots[0].elements.iter() {
            let bound_environment =
                Self::bind_choice(&slots, std::slice::from_ref(&element), environment)?;
            match self.boolean(body, &bound_environment, states)? {
                Err(_) => return Err(self.expected_boolean(body)),
                Ok(true) => return Ok(element),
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
        if !bound.tuple
            && matches!(
                set,
                Value::Infinite(_)
                    | Value::Sequences(_)
                    | Value::DeferredFilter(_)
                    | Value::Interval(_)
                    | Value::Set(_)
            )
            && let NodeKind::Call {
                callee: Callee::BuiltIn(predicate),
                ..
            } = &body.kind
        {
            match predicate {
                BuiltIn::False => return Ok(Value::Set(Rc::new(SetValue::new(Vec::new())))),
                BuiltIn::True => return Ok(set),
                _ => {}
            }
        }
        if matches!(
            set,
            Value::Infinite(_) | Value::Sequences(_) | Value::DeferredFilter(_)
        ) {
            return self
                .defer(set, bound, body, environment)
                .map(Value::DeferredFilter);
        }
        if !set.is_enumerable() {
            return Err(EvaluationError::evaluation(format!(
                "Attempted to enumerate {{ x \\in S : p(x) }} when S:\n{}\nis not enumerable",
                set.describe()?
            )));
        }
        self.filter_domain(&set, bound, body, environment, states)
    }

    fn filter_domain(
        &mut self,
        set: &Value,
        bound: &'program BoundNode,
        body: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        let mut kept = Vec::new();
        for element in sets::Domain::new(set)?.iter() {
            if self.filter_element(&element, bound, body, environment, states)? {
                self.runtime.memory.grow(&mut kept)?;
                kept.push(element);
            }
        }
        Ok(Value::Set(Rc::new(SetValue::new(kept))))
    }

    fn filter_element(
        &mut self,
        element: &Value,
        bound: &'program BoundNode,
        body: &'program Node,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Result<bool, EvaluationError> {
        let parts = bound.tuple.then_some(bound.names.len());
        let inner = Self::bind_element(environment.clone(), parts, element)?;
        self.boolean(body, &inner, states)?.map_err(|value| self.located(
            &format!("Attempted to evaluate an expression of form {{x \\in S : P(x)}} when P was {}.", kind_string(&value)), body))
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
            self.runtime.memory.grow(&mut values)?;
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
        let (slots, interval) = if let [bound] = bounds
            && (bound.tuple || bound.names.len() == 1)
        {
            let domain = self.evaluate(&bound.set, environment, states)?;
            let parts = bound.tuple.then_some(bound.names.len());
            if matches!(
                domain,
                Value::Infinite(_) | Value::Sequences(_) | Value::DeferredFilter(_)
            ) {
                return self
                    .defer(domain, bound, body, environment)
                    .map(Value::DeferredFunction);
            }
            let interval = match domain {
                Value::Interval(interval) if !bound.tuple => Some(interval),
                _ => None,
            };
            (
                vec![Slot {
                    elements: sets::Domain::new(&domain)?,
                    parts,
                }],
                interval,
            )
        } else {
            (self.slots(bounds, environment, states)?, None)
        };
        let single = slots.len() == 1;
        let mut domain = Vec::new();
        let mut values = Vec::new();
        for choice in Self::choices(&slots) {
            let bound = Self::bind_choice(&slots, &choice, environment)?;
            self.runtime.memory.grow(&mut values)?;
            values.push(self.evaluate(body, &bound, states)?);
            let key = if single {
                choice[0].clone()
            } else {
                Value::Tuple(choice.into())
            };
            self.runtime.memory.grow(&mut domain)?;
            domain.push(key);
        }
        let function = match interval {
            Some(interval) => FunctionValue::over_interval(interval, values),
            None => FunctionValue::over_listed(domain, values),
        };
        Ok(Value::Function(Rc::new(function)))
    }

    fn describe_function_definition(
        &mut self,
        bounds: &'program [BoundNode],
        body: &'program Node,
        environment: &Environment<'program>,
        raw_sets: &[Value],
        states: States<'_>,
    ) -> Result<String, EvaluationError> {
        if self.materialize_guard == MaterializeGuard::Idle
            && raw_sets.iter().all(Value::is_enumerable)
        {
            self.materialize_guard = MaterializeGuard::Active;
            let outcome = self.function(bounds, body, environment, states);
            self.materialize_guard = MaterializeGuard::Idle;
            match outcome {
                Ok(value) => return shown(&value),
                Err(error) if error.kind == ErrorKind::Unsupported => return Err(error),
                Err(_) => {}
            }
        }
        let mut formatted_bounds = Vec::with_capacity(bounds.len());
        for (bound, set) in bounds.iter().zip(raw_sets) {
            let names_text = if bound.tuple {
                format!("<<{}>>", bound.names.join(", "))
            } else {
                bound.names.join(", ")
            };
            formatted_bounds.push(format!("{names_text} \\in {}", set.describe_plain()?));
        }
        Ok(format!(
            "[{} |-> <expression {}>]",
            formatted_bounds.join(", "),
            self.source_location(body)
        ))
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
        let bound = self.bind_function_argument(bounds, body, environment, argument, states)?;
        self.evaluate(body, &bound, states)
    }

    fn bind_function_argument(
        &mut self,
        bounds: &'program [BoundNode],
        body: &'program Node,
        environment: &Environment<'program>,
        argument: &Value,
        states: States<'_>,
    ) -> Result<Environment<'program>, EvaluationError> {
        let mut raw_sets = Vec::with_capacity(bounds.len());
        let mut domain_sets = Vec::new();
        for bound in bounds {
            let set = self.evaluate(&bound.set, environment, states)?;
            raw_sets.push(set.clone());
            let count = if bound.tuple { 1 } else { bound.names.len() };
            for _ in 0..count {
                domain_sets.push((set.clone(), bound.tuple.then_some(bound.names.len())));
            }
        }
        let parts: Vec<Value> = if domain_sets.len() == 1 {
            vec![argument.clone()]
        } else {
            match argument.as_tuple() {
                Some(parts) if parts.len() == domain_sets.len() => parts.to_vec(),
                _ => {
                    let function_shown = self.describe_function_definition(
                        bounds,
                        body,
                        environment,
                        &raw_sets,
                        states,
                    )?;
                    return Err(EvaluationError::evaluation(format!(
                        "In applying the function\n{function_shown},\nthe argument list is:\n{}\nwhich does not match its formal parameter.\n",
                        shown(argument)?
                    )));
                }
            }
        };
        let mut slots = Vec::with_capacity(parts.len());
        for (position, ((set, tuple), part)) in domain_sets.iter().zip(&parts).enumerate() {
            if !sets::member(part, set)? {
                let function_shown = self.describe_function_definition(
                    bounds,
                    body,
                    environment,
                    &raw_sets,
                    states,
                )?;
                if domain_sets.len() == 1 {
                    return Err(EvaluationError::evaluation(format!(
                        "In applying the function\n{function_shown},\nthe first argument is:\n{}\nwhich is not in its domain.\n",
                        shown(part)?
                    )));
                }
                let product_sets: Vec<Value> = domain_sets
                    .iter()
                    .map(|(domain_set, _)| domain_set.clone())
                    .collect();
                let domain_value = Value::Lazy(Rc::new(LazySet::Product(product_sets)));
                return Err(EvaluationError::evaluation(format!(
                    "In applying the function\n{function_shown},\nthe argument number {} is:\n{}\nwhich is not in the function's domain {}.\n",
                    position + 1,
                    shown(part)?,
                    shown(&domain_value)?
                )));
            }
            slots.push(Slot {
                elements: sets::Domain::Listed(Rc::from([])),
                parts: *tuple,
            });
        }
        Self::bind_choice(&slots, &parts, environment)
    }

    fn apply_defined_function(
        &mut self,
        index: usize,
        substitutions: Option<Rc<SubstitutionFrame<'program>>>,
        values: &[Value],
        argument: &Value,
        node: &'program Node,
        states: States<'_>,
    ) -> Evaluated {
        let (resolved, resolution) = self.program.resolve_definition_index(index);
        if resolution == OverrideStatus::Overridden {
            return self.expand_override(resolved, |engine| {
                engine.apply_defined_function(resolved, None, values, argument, node, states)
            });
        }
        let body_substitutions = substitutions;
        let definition = &self.program.definitions[resolved];
        if let DefinitionBody::Function { kind, bounds, body } = &definition.body {
            let function_environment = Environment::with_substitutions(body_substitutions);
            if *kind == FunctionKind::Plain
                && definition.constant
                && function_environment.substitutions.is_none()
            {
                let bound_sets = bounds
                    .iter()
                    .map(|bound| self.evaluate(&bound.set, &function_environment, states))
                    .collect::<Result<Vec<_>, _>>()?;
                if bound_sets.iter().all(Value::is_enumerable) {
                    let function_value = self.defined_function(resolved, None, states)?;
                    return self.apply_value(&function_value, values, argument, node);
                }
            }
            return self.apply_definition(bounds, body, &function_environment, argument, states);
        }
        let function_value = self.call_definition(
            resolved,
            &[],
            &Environment::empty(),
            body_substitutions,
            states,
        )?;
        self.apply_value(&function_value, values, argument, node)
    }

    pub(crate) fn relation_application(
        &mut self,
        function: &'program Node,
        arguments: &'program [Node],
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Result<Option<Relation<'program>>, EvaluationError> {
        let mut replacement = None;
        let (bounds, body, scope) = match &function.kind {
            NodeKind::Function { bounds, body } => (bounds, body.as_ref(), environment.clone()),
            NodeKind::DefinedFunction(index)
            | NodeKind::Instance {
                target: InstanceTarget::DefinedFunction(index),
                ..
            } => {
                let (resolved, resolution) = self.program.resolve_definition_index(*index);
                let definition = &self.program.definitions[resolved];
                let DefinitionBody::Function {
                    kind: FunctionKind::Plain,
                    bounds,
                    body,
                } = &definition.body
                else {
                    return Ok(None);
                };
                let scope = match (&function.kind, resolution) {
                    (_, OverrideStatus::Overridden) => {
                        replacement = Some(resolved);
                        Environment::empty()
                    }
                    (NodeKind::Instance { steps, .. }, _) => {
                        Self::enter_instance_steps(self.program, steps, environment)?
                    }
                    _ => Environment::with_substitutions(environment.substitutions.clone()),
                };
                if definition.constant && scope.substitutions.is_none() {
                    return Ok(None);
                }
                (bounds, body, scope)
            }
            _ => return Ok(None),
        };
        let values = self.evaluate_all(arguments, environment, states)?;
        let argument = if let [single] = values.as_slice() {
            single.clone()
        } else {
            Value::Tuple(values.into())
        };
        let bound = self.bind_function_argument(bounds, body, &scope, &argument, states)?;
        Ok(Some(Relation {
            body,
            bound,
            replacement,
        }))
    }

    fn apply_direct(
        &mut self,
        function: &'program Node,
        values: &[Value],
        argument: &Value,
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Option<Evaluated> {
        let program = self.program;
        match &function.kind {
            NodeKind::DefinedFunction(index) => Some(self.apply_defined_function(
                *index,
                environment.substitutions.as_ref().map(Rc::clone),
                values,
                argument,
                node,
                states,
            )),
            NodeKind::Instance {
                steps,
                target: InstanceTarget::DefinedFunction(index),
            } => {
                let step_environment = match Self::enter_instance_steps(program, steps, environment)
                {
                    Ok(environment) => environment,
                    Err(error) => return Some(Err(error)),
                };
                Some(self.apply_defined_function(
                    *index,
                    step_environment.substitutions,
                    values,
                    argument,
                    node,
                    states,
                ))
            }
            NodeKind::Call {
                callee: Callee::Definition(index),
                arguments: call_arguments,
            } if call_arguments.is_empty() => self.apply_zero_argument_definition(
                *index,
                values,
                argument,
                environment,
                node,
                states,
            ),
            NodeKind::Constant(index) => {
                program.constants[*index].override_definition.map(|target| {
                    self.apply_defined_function(target, None, values, argument, node, states)
                })
            }
            NodeKind::Field(record, field) => {
                self.apply_record_function(record, field, argument, environment, states)
            }
            NodeKind::Except { .. } => self.project(
                function,
                std::slice::from_ref(argument),
                environment,
                states,
            ),
            NodeKind::Function { bounds, body } => {
                Some(self.apply_definition(bounds, body, environment, argument, states))
            }
            NodeKind::Local(depth) => {
                let found = match frame(environment, *depth) {
                    Ok(found) => Rc::clone(found),
                    Err(error) => return Some(Err(error)),
                };
                let expression = found.binding.direct_expression();
                if let Some((body, scope)) = expression
                    && matches!(
                        body.kind,
                        NodeKind::Function { .. } | NodeKind::Except { .. }
                    )
                {
                    return self.apply_direct(body, values, argument, scope, node, states);
                }
                match &found.binding {
                    Binding::Projected(function) => Some(self.apply_projected(function, argument)),
                    Binding::Function { bounds, body } => {
                        let own = Environment {
                            locals: Some(Rc::clone(&found)),
                            substitutions: environment.substitutions.as_ref().map(Rc::clone),
                        };
                        Some(self.apply_definition(bounds, body, &own, argument, states))
                    }
                    Binding::Definition {
                        index,
                        substitutions,
                    } => Some(self.apply_defined_function(
                        *index,
                        substitutions.as_ref().map(Rc::clone),
                        values,
                        argument,
                        node,
                        states,
                    )),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn apply_zero_argument_definition(
        &mut self,
        index: usize,
        values: &[Value],
        argument: &Value,
        environment: &Environment<'program>,
        node: &'program Node,
        states: States<'_>,
    ) -> Option<Evaluated> {
        let (resolved, resolution) = self.program.resolve_definition_index(index);
        let body_substitutions = match resolution {
            OverrideStatus::Original => environment.substitutions.as_ref().map(Rc::clone),
            OverrideStatus::Overridden => None,
        };
        match &self.program.definitions[resolved].body {
            DefinitionBody::Function { .. } => Some(self.apply_defined_function(
                resolved,
                body_substitutions,
                values,
                argument,
                node,
                states,
            )),
            DefinitionBody::Expression(body) => {
                if matches!(
                    body.kind,
                    NodeKind::Function { .. } | NodeKind::Except { .. }
                ) {
                    let wrapper = Environment::with_substitutions(body_substitutions);
                    return self.apply_direct(body, values, argument, &wrapper, node, states);
                }
                if let NodeKind::Instance {
                    steps,
                    target: InstanceTarget::DefinedFunction(inner_index),
                } = &body.kind
                {
                    let wrapper_environment = Environment::with_substitutions(body_substitutions);
                    let step_environment =
                        match Self::enter_instance_steps(self.program, steps, &wrapper_environment)
                        {
                            Ok(environment) => environment,
                            Err(error) => return Some(Err(error)),
                        };
                    return Some(self.apply_defined_function(
                        *inner_index,
                        step_environment.substitutions,
                        values,
                        argument,
                        node,
                        states,
                    ));
                }
                None
            }
            _ => None,
        }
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
        if let Some(outcome) = self
            .apply_nested_function(function, &argument, environment, states)
            .or_else(|| self.apply_direct(function, &values, &argument, environment, node, states))
        {
            return outcome;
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
                let position = usize::try_from(*index)
                    .ok()
                    .filter(|position| (1..=elements.len()).contains(position));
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
            Value::DeferredFunction(function) => function.select(argument)?.ok_or_else(|| EvaluationError::evaluation("Argument outside the deferred function domain".to_owned())),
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

    fn selector_key(
        &mut self,
        selector: &'program SelectorNode,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Evaluated {
        Ok(match selector {
            SelectorNode::Field(name) => Value::String(name.clone()),
            SelectorNode::Index(indices) => {
                let values = self.evaluate_all(indices, environment, states)?;
                if values.len() == 1 {
                    values[0].clone()
                } else {
                    Value::Tuple(values.into())
                }
            }
        })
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
                let key = self.selector_key(selector, environment, states)?;
                path.push(key);
            }
            let Some(old) = select_path(&result, &path)? else {
                continue;
            };
            let with_old = bind(environment, Binding::Value(old));
            let replacement = self.evaluate(&change.value, &with_old, states)?;
            result = replace_path(&result, &path, replacement)?;
        }
        Ok(result)
    }
}

fn is_function(value: &Value) -> bool {
    matches!(
        value,
        Value::Tuple(_) | Value::Record(_) | Value::Function(_) | Value::DeferredFunction(_)
    )
}

fn record_field(record: &RecordValue, name: &Text) -> Option<Value> {
    record
        .names()
        .iter()
        .position(|known| known == name)
        .map(|position| record.values()[position].clone())
}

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
    let FunctionDomain::Listed(domain) = normalized.domain() else {
        return Err(EvaluationError::unsupported(
            "Unknown function domain".to_owned(),
        ));
    };
    if domain.len() < 32 {
        for (key, result) in domain.iter().zip(normalized.values()) {
            if key.equals(argument)? {
                return Ok(Some(result.clone()));
            }
        }
        return Ok(None);
    }
    let mut low = 0;
    let mut high = domain.len();
    while low < high {
        let middle = low + (high - low - 1) / 2;
        let key = &domain[middle];
        match key.compare(argument)? {
            std::cmp::Ordering::Less => low = middle + 1,
            std::cmp::Ordering::Greater => high = middle,
            std::cmp::Ordering::Equal => {
                return Ok(key
                    .equals(argument)?
                    .then(|| normalized.values()[middle].clone()));
            }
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
        Value::DeferredFunction(function) => function.select(key)?,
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
        Value::DeferredFunction(function) => {
            Value::DeferredFunction(Rc::new(function.updated(key, changed)?))
        }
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
