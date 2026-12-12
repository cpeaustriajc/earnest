mod metadata;
pub(crate) use metadata::{action_record, unknown_action};
mod periodic;
mod properties;
mod statistics;
mod stream;
mod symmetry;
mod temporal;
mod theorems;
mod validation;
mod visited;

use visited::{Admission, Visited};

use std::collections::HashMap;
use std::time::{Duration, Instant};

use earnest_tla_syntax::{Config, Specification};
use earnest_tla_values::{Value, ValueError};

use super::{
    EvaluationFailure, Evaluator, SpecificationEvaluator, State, Unsupported,
    failure_from_evaluation_error,
};

/// How to explore the state graph.
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub enum Strategy {
    /// Visit states in order of shortest path length.
    #[default]
    BreadthFirst,
    /// Repeat depth-first searches with increasing depth up to the given transition count.
    IterativeDeepening(usize),
    /// Sample a single path.
    Simulate {
        /// Maximum transitions on the path.
        depth: usize,
        /// Starting value for the evaluator's random number generator.
        seed: u64,
    },
    /// Sample paths without proving a property holds on every path.
    SimulateTraces {
        /// Maximum transitions on the path. At 2,147,483,647 only the terminal state is reported.
        depth: usize,
        /// Number of paths to sample, at least one. Use `usize::MAX` for open-ended simulation.
        traces: usize,
        /// Starting value for the evaluator's random number generator.
        seed: u64,
    },
}

impl Strategy {
    fn terminal_only(self) -> bool {
        matches!(
            self,
            Self::SimulateTraces {
                depth: 2_147_483_647,
                ..
            }
        )
    }

    pub(crate) fn simulation(self) -> Option<(usize, usize, u64)> {
        match self {
            Self::Simulate { depth, seed } => Some((depth, 1, seed)),
            Self::SimulateTraces {
                depth,
                traces,
                seed,
            } => Some((depth, traces, seed)),
            _ => None,
        }
    }
}

/// Bounds for a single search. Reaching a bound gives an incomplete result.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Search order or simulation parameters.
    pub strategy: Strategy,
    /// Maximum number of distinct states retained.
    pub max_states: usize,
    /// Elapsed time allowed for exploration, checked during evaluation and generation.
    /// Individual allocations and postcondition checks can extend beyond this budget.
    pub time_limit: Option<Duration>,
}

/// Classification of a failed model check.
#[derive(Debug)]
#[non_exhaustive]
pub enum Violation {
    /// An assumption was false.
    Assumption,
    /// Evaluation failed while generating or checking initial states.
    InitialEvaluationError,
    /// A generated successor left one or more state variables unassigned.
    IncompleteSuccessor,
    /// A scheduled configuration check returned FALSE.
    Periodic,
    /// A reachable state has no successors.
    Deadlock,
    /// A state violates the named invariant.
    Invariant(String),
    /// A successor could not be checked against an invariant.
    InvariantError,
    /// An initial state violates a configured state property.
    InitialProperty(String),
    /// A transition violates a configured action property.
    ActionProperty(String),
    /// Evaluation of an action property failed.
    ActionPropertyError,
    /// A behavior violates the named property.
    Temporal(String),
    /// The named postcondition was false.
    Postcondition(String),
    /// Evaluating a configured postcondition raised an error.
    PostconditionError,
    /// No witness was found for the named predicate.
    Unwitnessed(String),
}

/// Outcome of checking one configuration.
#[derive(Debug, Default)]
pub struct Report {
    /// Random fractions skipped before choosing the simulation worker seed.
    pub aril: u64,
    /// The simulation reports only its final error state without the preceding path.
    pub standalone_error: bool,
    /// Maximum breadth-first level reached, counting initial states as level one.
    pub depth: usize,
    /// States still awaiting expansion when breadth-first search stopped.
    pub remaining: usize,
    /// Evaluation error encountered during exploration, with the partial graph retained.
    pub evaluation_error: Option<EvaluationFailure>,
    /// Postconditions that also failed after a counterexample was found.
    pub failed_postconditions: Vec<String>,
    /// Errors from evaluating postconditions after an earlier failure.
    pub postcondition_errors: Vec<String>,
    /// Diagnostics about incomplete next-state subscripts.
    pub warnings: Vec<String>,
    /// The model requested an early stop through `TLCSet`.
    pub exit_requested: bool,
    /// The model violation, if any. Resource limits are reported separately in failure.
    pub violation: Option<Violation>,
    /// Number of initial and successor states before filtering or deduplication.
    pub generated: usize,
    /// Number of distinct admitted states after reductions.
    pub distinct: usize,
    /// Reason the check failed or stopped early. Simulation covers only the sampled paths.
    pub failure: Option<String>,
    /// State assignments leading to a violation, starting at an initial state.
    pub trace: Vec<String>,
    /// Zero-based index to return to after the last state of a repeating trace.
    pub loop_start: Option<usize>,
    /// Output from `Print` and `PrintT`, in evaluation order.
    pub printed: Vec<String>,
}

/// What to do when an invariant fails during exploration.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum InvariantPolicy<'handler> {
    /// Stop and return the first counterexample.
    Stop,
    /// Send each counterexample to the caller and continue exploration.
    Continue(&'handler dyn Fn(&Report)),
}

impl std::fmt::Debug for InvariantPolicy<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stop => formatter.write_str("Stop"),
            Self::Continue(_) => formatter.write_str("Continue"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Parent(Option<std::num::NonZeroUsize>);

impl Parent {
    fn new(index: Option<usize>) -> Self {
        Self(index.and_then(|position| std::num::NonZeroUsize::new(position + 1)))
    }

    fn index(self) -> Option<usize> {
        self.0.map(|position| position.get() - 1)
    }
}

struct Search<'configuration> {
    specification: &'configuration Specification,
    trace_mode: TraceMode,
    invariant_policy: InvariantPolicy<'configuration>,
    configuration: &'configuration Config,
    evaluator: SpecificationEvaluator,
    properties: properties::Properties,
    limits: Limits,
    started: Instant,
    periodic: Option<periodic::Periodic>,
    report: Report,
    permutations: Vec<symmetry::Permutation>,
    seen: Visited,
    reduced: Option<Visited>,
    projections: Vec<State>,
    states: Vec<State>,
    buffers: stream::Buffers,
    possibilities: Vec<statistics::Possibility>,
    parents: Vec<Parent>,
    levels: Vec<usize>,
    edges: Vec<Vec<usize>>,
    other_actions: HashMap<(usize, usize), std::rc::Rc<super::IncomingAction>>,
}

fn unsupported(message: impl Into<String>) -> EvaluationFailure {
    EvaluationFailure::Unsupported(Unsupported {
        message: message.into(),
    })
}

fn invalid(error: &ValueError) -> EvaluationFailure {
    EvaluationFailure::Tlc(vec![error.to_string()])
}

/// Checks assumptions, explores reachable states breadth first and checks configured properties.
///
/// # Errors
///
/// Returns a diagnostic if the configuration cannot be checked or evaluation fails.
pub fn check(
    specification: &Specification,
    configuration: &Config,
    limits: Limits,
) -> Result<Report, EvaluationFailure> {
    let mut report =
        check_with_progress(specification, configuration, InvariantPolicy::Stop, limits)?;
    if let Some(error) = report.evaluation_error.take() {
        return Err(error);
    }
    Ok(report)
}

/// Retains partial counts and the path to a failing transition when evaluation stops.
///
/// # Errors
///
/// Returns a diagnostic for setup errors and failures outside transition exploration.
pub fn check_with_progress(
    specification: &Specification,
    configuration: &Config,
    invariant_policy: InvariantPolicy<'_>,
    limits: Limits,
) -> Result<Report, EvaluationFailure> {
    check_with_successor_policy(
        specification,
        configuration,
        invariant_policy,
        limits,
        super::SuccessorPolicy::Evaluate,
    )
}

/// Checks with explicit control over duplicate successor generation.
///
/// # Errors
///
/// Returns the same diagnostics as [`check_with_progress`].
pub fn check_with_successor_policy(
    specification: &Specification,
    configuration: &Config,
    invariant_policy: InvariantPolicy<'_>,
    limits: Limits,
    policy: super::SuccessorPolicy,
) -> Result<Report, EvaluationFailure> {
    check_with_options(
        specification,
        configuration,
        invariant_policy,
        limits,
        policy,
        crate::FingerprintPolynomial::default(),
        None,
    )
}

/// Checks the specification using the selected TLC fingerprint polynomial.
///
/// # Errors
///
/// Returns the same diagnostics as [`check_with_progress`].
pub fn check_with_options(
    specification: &Specification,
    configuration: &Config,
    invariant_policy: InvariantPolicy<'_>,
    limits: Limits,
    policy: super::SuccessorPolicy,
    polynomial: crate::FingerprintPolynomial,
    seed: Option<u64>,
) -> Result<Report, EvaluationFailure> {
    SearchOptions {
        successor_policy: policy,
        polynomial,
        seed,
        trace_mode: TraceMode::Full,
    }
    .check(specification, configuration, invariant_policy, limits)
}

/// Assignment selection for displayed state traces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TraceMode {
    /// Print every assignment in every state.
    Full,
    /// After the initial state, print only changed assignments.
    Changes,
}

/// TLC settings shared by exploration and trace rendering.
#[derive(Clone, Copy, Debug)]
pub struct SearchOptions {
    /// How to treat remaining predicates on fully assigned successors.
    pub successor_policy: super::SuccessorPolicy,
    /// Fingerprint polynomial used for state storage and TLC fingerprints.
    pub polynomial: crate::FingerprintPolynomial,
    /// Optional random seed.
    pub seed: Option<u64>,
    /// Which assignments to show when reporting a trace.
    pub trace_mode: TraceMode,
}

impl SearchOptions {
    /// Check a specification with these TLC settings.
    ///
    /// # Errors
    ///
    /// Returns the same diagnostics as [`check_with_progress`].
    pub fn check(
        self,
        specification: &Specification,
        configuration: &Config,
        invariant_policy: InvariantPolicy<'_>,
        limits: Limits,
    ) -> Result<Report, EvaluationFailure> {
        self.check_with_aril(specification, configuration, invariant_policy, limits, 0)
    }

    /// Check a specification after skipping `aril` draws from the simulation seed stream.
    ///
    /// # Errors
    ///
    /// Returns the same diagnostics as [`check_with_progress`].
    pub fn check_with_aril(
        self,
        specification: &Specification,
        configuration: &Config,
        invariant_policy: InvariantPolicy<'_>,
        limits: Limits,
        aril: u64,
    ) -> Result<Report, EvaluationFailure> {
        let Self {
            successor_policy: policy,
            polynomial,
            seed,
            trace_mode,
        } = self;
        let started = Instant::now();
        let mut evaluator = SpecificationEvaluator::with_polynomial(
            specification,
            configuration,
            polynomial,
            limits.strategy,
        )?;
        if let Some(seed) = seed {
            evaluator.runtime.seed(seed);
        }
        evaluator.runtime.deadline = limits
            .time_limit
            .and_then(|limit| started.checked_add(limit));
        evaluator.successor_policy = policy;
        evaluator.runtime.memory = crate::memory::MemoryLimit::detect();
        validation::view(specification, configuration)?;
        if limits.strategy.simulation().is_some()
            && evaluator.program.simulation_actions != crate::program::SimulationActions::None
        {
            metadata::initialize_simulation(&mut evaluator, specification, configuration, started)?;
        }
        metadata::initialize(&mut evaluator, specification, configuration)?;
        let mut normalized = configuration.clone();
        theorems::prepare(&mut evaluator, configuration, specification)?;
        evaluator.runtime.program = Some(std::rc::Rc::clone(&evaluator.program));
        let properties = validation::predicates(&mut evaluator, specification, &mut normalized)
            .and_then(|()| properties::extract(&mut evaluator, specification, &mut normalized));
        if evaluator.runtime.timed_out.get() {
            return Ok(Report {
                failure: Some("Incomplete: time limit reached".to_owned()),
                ..Report::default()
            });
        }
        let properties = properties?;
        let configuration = &normalized;
        validate_strategy(configuration, limits.strategy)?;
        let full_graph = limits.strategy.simulation().is_none()
            && (!configuration.properties.is_empty()
                || !properties.actions.is_empty()
                || !properties.initial.is_empty())
            && (configuration.symmetry.is_some() || configuration.view.is_some());
        let mut search = Search {
            specification,
            trace_mode,
            invariant_policy,
            configuration,
            evaluator,
            properties,
            limits,
            started,
            periodic: None,
            report: Report::default(),
            permutations: Vec::new(),
            seen: Visited::default(),
            reduced: full_graph.then(Visited::default),
            projections: Vec::new(),
            states: Vec::new(),
            buffers: stream::Buffers::default(),
            possibilities: statistics::possibilities(specification, configuration)?,
            parents: Vec::new(),
            levels: Vec::new(),
            edges: Vec::new(),
            other_actions: HashMap::new(),
        };
        if let Some((_, traces, seed)) = limits.strategy.simulation() {
            if traces == 0 {
                return Err(EvaluationFailure::Configuration(
                    "Simulation requires at least one trace.".to_owned(),
                ));
            }
            search.report.aril = aril;
            search.evaluator.runtime.seed(seed);
        }
        if let Some(alias) = &configuration.alias
            && !search.evaluator.program.root_symbols.contains_key(alias)
        {
            return Err(unsupported(format!("Undefined trace alias {alias}")));
        }
        search.evaluator.runtime.configuration = Some((
            limits.strategy,
            configuration.check_deadlock.unwrap_or(true),
        ));
        if matches!(limits.strategy, Strategy::BreadthFirst) {
            search.evaluator.runtime.statistics =
                Some(crate::evaluate::SearchStatistics::new(started));
        }
        search.report.warnings = search.evaluator.subscript_warnings()?;
        search.explore_with_limits()?;
        search.into_report()
    }
}

fn validate_strategy(configuration: &Config, strategy: Strategy) -> Result<(), EvaluationFailure> {
    if !matches!(strategy, Strategy::BreadthFirst) && !configuration.properties.is_empty() {
        return Err(unsupported(
            "Temporal properties require breadth-first exploration",
        ));
    }
    if !matches!(strategy, Strategy::BreadthFirst)
        && (!configuration.possible.is_empty() || !configuration.postconditions.is_empty())
    {
        return Err(unsupported(
            "Possibility checks and postconditions require breadth-first exploration",
        ));
    }
    Ok(())
}

impl Search<'_> {
    fn into_report(mut self) -> Result<Report, EvaluationFailure> {
        let configuration = self.configuration;
        self.report.exit_requested = self.evaluator.runtime.exit_requested;
        self.report.printed = self.evaluator.take_printed();
        self.report.distinct = self.reduced.as_ref().map_or(self.seen.len(), Visited::len);
        if (self.report.failure.is_none()
            && (!configuration.possible.is_empty() || !configuration.postconditions.is_empty()))
            || (!self.report.trace.is_empty()
                && self.report.violation.is_some()
                && !matches!(
                    self.report.violation,
                    Some(Violation::InitialEvaluationError | Violation::IncompleteSuccessor)
                )
                && !configuration.postconditions.is_empty())
        {
            self.finish()?;
        }
        Ok(self.report)
    }

    fn explore_with_limits(&mut self) -> Result<(), EvaluationFailure> {
        let result = self.explore();
        self.evaluator.runtime.deadline = None;
        let reason = if self.evaluator.runtime.timed_out.get() {
            "Incomplete: time limit reached"
        } else if self.evaluator.runtime.memory.exhausted() {
            crate::memory::INCOMPLETE
        } else {
            return result;
        };
        self.report.failure = Some(reason.to_owned());
        self.report.evaluation_error = None;
        self.report.violation = None;
        self.report.trace.clear();
        self.report.loop_start = None;
        Ok(())
    }

    fn explore(&mut self) -> Result<(), EvaluationFailure> {
        let engine = &mut self.evaluator;
        let mut evaluator = Evaluator::new(
            &engine.program,
            &mut engine.table,
            &mut engine.printed,
            &mut engine.definition_values,
            &mut engine.runtime,
        );
        for assumption in &engine.program.assumptions {
            let result = evaluator.assumption(&assumption.body);
            if matches!(result, Ok(true)) {
                continue;
            }
            let location = evaluator.location_span(&assumption.body, assumption.end);
            self.report.failure = Some(match result {
                Ok(_) => format!("Assumption {location} is false."),
                Err(error) => {
                    let failure = failure_from_evaluation_error(&error);
                    if matches!(failure, EvaluationFailure::Unsupported(_)) {
                        return Err(failure);
                    }
                    self.report.evaluation_error = Some(failure);
                    format!("Evaluating assumption {location} failed.\n{error}")
                }
            });
            self.report.violation = Some(Violation::Assumption);
            return Ok(());
        }
        drop(evaluator);
        if self.interrupted()? || self.evaluator.runtime.exit_requested {
            return Ok(());
        }
        if let Some(name) = &self.configuration.symmetry {
            let value = self
                .evaluator
                .evaluate_operator(name, super::States::empty())?;
            self.permutations = symmetry::group(&value)?;
        }
        if matches!(
            self.evaluator.source,
            super::SpecificationSource::Assumptions
        ) {
            return Ok(());
        }
        if let Some((depth, traces, seed)) = self.limits.strategy.simulation() {
            let initial = self.evaluator.initial_states()?;
            if initial.is_empty() {
                self.report.failure = Some("No initial states".to_owned());
                return Ok(());
            }
            if !self.evaluator.has_next() {
                return Err(unsupported("Simulation requires a next-state action"));
            }
            return self.simulate(initial, depth, traces, seed);
        }
        let mut generator = self.evaluator.empty_session();
        if let Err(error) = self.generate(&mut generator, None, 1, None) {
            if error.tlc_lines().is_none() {
                return Err(error);
            }
            self.report.remaining = self.seen.len();
            self.report.depth = usize::from(self.report.generated > 0);
            self.report.failure = Some(error.to_string().trim_start_matches("Error: ").to_owned());
            self.report.evaluation_error = Some(error);
            self.report.violation = Some(Violation::InitialEvaluationError);
            return Ok(());
        }
        if self.evaluator.runtime.exit_requested {
            self.report.depth = usize::from(!self.states.is_empty());
            return Ok(());
        }
        if self.report.generated == 0 {
            return Ok(());
        }
        self.evaluator.runtime.level = 1;
        if self.report.failure.is_none() && !self.evaluator.has_next() {
            return Err(EvaluationFailure::Tlc(vec![
                "No next state actions defined to generate successor states from.".to_owned(),
            ]));
        }
        if let Strategy::IterativeDeepening(limit) = self.limits.strategy {
            return self.deepen(&mut generator, limit);
        }
        self.periodic = periodic::Periodic::start(self.configuration, Duration::from_secs(3));
        self.breadth_first(&mut generator)
    }

    fn breadth_first(
        &mut self,
        generator: &mut SpecificationEvaluator,
    ) -> Result<(), EvaluationFailure> {
        let mut current = 0;
        let mut frontier = self.states.len();
        let mut level = 1;
        self.report.depth = usize::from(frontier > 0);
        while self.report.failure.is_none() && current < self.states.len() {
            if self.interrupted()? {
                return Ok(());
            }
            if current == frontier {
                level += 1;
                frontier = self.states.len();
            }
            self.report.remaining = self.states.len() - current - 1;
            if let Some(statistics) = &mut self.evaluator.runtime.statistics {
                statistics.queue = self.report.remaining;
            }
            if let Err(error) = self.expand(generator, current, level) {
                if self.evaluator.runtime.timed_out.get()
                    || self.evaluator.runtime.memory.exhausted()
                {
                    return Ok(());
                }
                self.report.failure =
                    Some(error.to_string().trim_start_matches("Error: ").to_owned());
                self.report.evaluation_error = Some(error);
                self.path(Some(current), None)?;
            }
            if self.states.len() > frontier {
                self.report.depth = level + 1;
            }
            current += 1;
            if self.evaluator.runtime.exit_requested {
                self.report.remaining = self.states.len() - current;
                return Ok(());
            }
            if self.report.failure.is_none()
                && !self.configuration.properties.is_empty()
                && current < self.states.len()
                && current >= 1024
                && current.is_power_of_two()
            {
                self.check_temporal(current)?;
            }
        }
        if self.report.failure.is_none() && !self.configuration.properties.is_empty() {
            self.check_temporal(self.states.len())?;
        }
        Ok(())
    }

    fn expand(
        &mut self,
        generator: &mut SpecificationEvaluator,
        current: usize,
        level: usize,
    ) -> Result<(), EvaluationFailure> {
        self.evaluator.runtime.level = level;
        if matches!(self.limits.strategy, Strategy::BreadthFirst)
            && self.evaluator.runtime.elements.is_some()
        {
            let state = self
                .projections
                .get(current)
                .unwrap_or(&self.states[current]);
            let runtime = &mut self.evaluator.runtime;
            let word = state
                .values()
                .iter()
                .try_fold(runtime.polynomial.start(), |previous, value| {
                    runtime.extend_fingerprint(previous, value)
                })
                .map_err(|error| invalid(&error))?;
            if let Some(generator) = &mut runtime.elements {
                generator.begin_state(word.raw());
            }
        }
        let before = self.report.generated;
        self.generate(generator, Some(current), level + 1, None)?;
        if self.report.generated == before
            && !self.evaluator.runtime.exit_requested
            && self.report.failure.is_none()
            && self.configuration.check_deadlock.unwrap_or(true)
        {
            self.report.violation = Some(Violation::Deadlock);
            self.report.failure = Some("Deadlock reached".to_owned());
            return self.path(Some(current), None);
        }
        self.evaluator.runtime.level = level + 1;
        Ok(())
    }

    fn deepen(
        &mut self,
        generator: &mut SpecificationEvaluator,
        limit: usize,
    ) -> Result<(), EvaluationFailure> {
        let roots = self.states.len();
        for bound in 1..=limit {
            let mut stack: Vec<_> = (0..roots).rev().map(|index| (index, 0, None)).collect();
            let mut shortest = HashMap::new();
            while let Some((current, depth, parent)) = stack.pop() {
                if self.report.failure.is_some()
                    || self.evaluator.runtime.exit_requested
                    || self.interrupted()?
                {
                    return Ok(());
                }
                if depth == bound
                    || shortest
                        .get(&current)
                        .is_some_and(|&previous| previous <= depth)
                {
                    continue;
                }
                shortest.insert(current, depth);
                self.parents[current] = Parent::new(parent);
                self.edges[current].clear();
                self.expand(generator, current, depth + 1)?;
                for &child in self.edges[current].iter().rev() {
                    stack.push((child, depth + 1, Some(current)));
                }
            }
            if self.report.failure.is_some() || shortest.len() == self.states.len() {
                return Ok(());
            }
        }
        if self.report.failure.is_none() {
            self.report.failure = Some("Incomplete: depth limit reached".to_owned());
        }
        Ok(())
    }

    fn simulation_candidate(
        &mut self,
        parent: Option<usize>,
        candidate: State,
        admitted: &mut Vec<State>,
    ) -> Result<(), EvaluationFailure> {
        if self.interrupted()? {
            return Ok(());
        }
        if parent.is_some() {
            self.report.generated += 1;
        }
        if let Some(trace) = &mut self.evaluator.runtime.simulation_trace {
            trace.generated = self.report.generated;
        }
        self.evaluator
            .set_candidate_action(&candidate, self.evaluator.runtime.level)?;
        let result = self.check_safety(parent, &candidate).and_then(|()| {
            if self.report.failure.is_some() {
                Ok(false)
            } else {
                self.admitted(parent, &candidate)
            }
        });
        let eligible = match result {
            Err(error @ EvaluationFailure::ExpectedBoolean(_)) => {
                self.record_candidate_error(parent, &candidate, &error);
                self.report.failure =
                    Some(error.to_string().trim_start_matches("Error: ").to_owned());
                self.report.evaluation_error = Some(error);
                if parent.is_none() {
                    self.report.violation = Some(Violation::InitialEvaluationError);
                } else {
                    self.path(parent, None)?;
                }
                return Ok(());
            }
            other => other?,
        };
        if eligible {
            if self.evaluator.runtime.memory.reserve(admitted) {
                admitted.push(candidate);
            } else {
                self.report.failure = Some(crate::memory::INCOMPLETE.to_owned());
            }
        }
        Ok(())
    }

    fn simulate(
        &mut self,
        initial: Vec<State>,
        depth: usize,
        traces: usize,
        seed: u64,
    ) -> Result<(), EvaluationFailure> {
        self.evaluator.runtime.level = 1;
        self.report.generated = initial.len();
        let mut candidates = Vec::new();
        for state in initial {
            self.simulation_candidate(None, state, &mut candidates)?;
            if self.report.failure.is_some() || self.evaluator.runtime.exit_requested {
                return Ok(());
            }
        }
        let initial = candidates;
        if initial.is_empty() {
            self.report.failure = Some("No initial state inside the constraints".to_owned());
            return Ok(());
        }
        let mut generator = self.evaluator.empty_session();
        let mut choices = crate::randomization::ElementRandom::worker(seed, self.report.aril);
        let compact =
            self.limits.strategy.terminal_only() && self.evaluator.runtime.history.is_none();
        self.evaluator.runtime.seed(seed);
        self.periodic = periodic::Periodic::start(self.configuration, periodic::INTERVAL);
        for trace in 0..traces {
            if self.interrupted()? {
                return Ok(());
            }
            if let Some(stats) = &mut self.evaluator.runtime.simulation_trace {
                stats.traces = trace + 1;
            }
            self.states.clear();
            if let Some(history) = &mut self.evaluator.runtime.history {
                history.states.clear();
                history.tip = None;
            }
            self.parents.clear();
            self.evaluator.runtime.level = 1;
            let choice = choices.index(initial.len());
            self.visit(None, vec![initial[choice].clone()])?;
            for step in 0..depth {
                if self.report.failure.is_some()
                    || self.evaluator.runtime.exit_requested
                    || self.interrupted()?
                {
                    break;
                }
                let parent = if compact { 0 } else { step };
                let mut admitted = self.generate(
                    &mut generator,
                    Some(parent),
                    step + 2,
                    Some(choices.action()),
                )?;
                self.evaluator.runtime.level = step + 2;
                if self.report.failure.is_some() || self.evaluator.runtime.exit_requested {
                    return Ok(());
                }
                if admitted.is_empty() {
                    if self.configuration.check_deadlock.unwrap_or(true) {
                        self.report.violation = Some(Violation::Deadlock);
                        self.report.failure = Some("Deadlock reached".to_owned());
                    }
                    break;
                }
                let choice = choices.index(admitted.len());
                let selected = admitted.swap_remove(choice);
                self.execute_deferred(parent, choice, &selected)?;
                self.visit(Some(parent), vec![selected])?;
                if compact && self.states.len() == 2 {
                    self.states.swap_remove(0);
                    self.parents.truncate(1);
                }
            }
            if let Some(stats) = &mut self.evaluator.runtime.simulation_trace {
                stats.finish(depth);
            }
            if self.report.failure.is_some()
                || self.evaluator.runtime.exit_requested
                || trace + 1 == traces
            {
                return self.path(self.states.len().checked_sub(1), None);
            }
        }
        Ok(())
    }

    fn needs_edges(&self) -> bool {
        !self.configuration.properties.is_empty()
            || matches!(self.limits.strategy, Strategy::IterativeDeepening(_))
    }

    fn expired(&mut self) -> bool {
        if self
            .limits
            .time_limit
            .is_some_and(|limit| self.started.elapsed() >= limit)
        {
            self.report.failure = Some("Incomplete: time limit reached".to_owned());
            return true;
        }
        false
    }

    fn interrupted(&mut self) -> Result<bool, EvaluationFailure> {
        if self.expired() {
            return Ok(true);
        }
        if let Some(periodic) = &mut self.periodic
            && periodic.due()
        {
            if !periodic.evaluate(&mut self.evaluator)? {
                self.report.violation = Some(Violation::Periodic);
                self.report.failure = Some(format!("Periodic check {} is false.", periodic.name));
                return Ok(true);
            }
            return Ok(self.evaluator.runtime.exit_requested);
        }
        Ok(false)
    }

    fn path(
        &mut self,
        index: Option<usize>,
        last: Option<&State>,
    ) -> Result<(), EvaluationFailure> {
        if self.limits.strategy.terminal_only()
            && let Some(parent) = index
        {
            let terminal = last.unwrap_or(&self.states[parent]);
            self.report.trace = vec![
                terminal
                    .print(self.evaluator.variables())
                    .map_err(|error| invalid(&error))?,
            ];
            self.report.standalone_error = self.report.failure.is_some();
            return Ok(());
        }
        let end = if self.limits.strategy.simulation().is_some() {
            TraceEnd::Simulation
        } else {
            TraceEnd::Safety
        };
        self.render_path(index, last, end)
    }

    fn render_path(
        &mut self,
        mut index: Option<usize>,
        last: Option<&State>,
        end: TraceEnd<'_>,
    ) -> Result<(), EvaluationFailure> {
        let mut path = Vec::new();
        while let Some(current) = index {
            path.push(&self.states[current]);
            index = self.parents[current].index();
        }
        path.reverse();
        path.extend(last);
        if !self.configuration.postconditions.is_empty() && !matches!(end, TraceEnd::Incomplete(_))
        {
            statistics::counterexample(
                &mut self.evaluator,
                &path,
                None,
                self.configuration,
                |index| path[index + 1].incoming.as_deref(),
            )?;
        }
        let alias = match (self.limits.strategy, end) {
            (Strategy::IterativeDeepening(_), TraceEnd::Incomplete(_)) => None,
            _ => self.configuration.alias.as_deref(),
        };
        self.report.trace = render(&mut self.evaluator, alias, &path, end, self.trace_mode)?;
        Ok(())
    }

    fn admit_state(&mut self, state: &State) -> Result<Admission, EvaluationFailure> {
        let limit = self.limits.max_states;
        if self.configuration.view.is_none()
            && self.limits.strategy.simulation().is_none()
            && self.permutations.is_empty()
            && self.reduced.is_none()
        {
            return self
                .seen
                .admit(state, &self.states, limit, &mut self.evaluator.runtime);
        }
        let representative = symmetry::representative(state, &self.permutations)?;
        let projection = if let Some(view) = &self.configuration.view {
            State {
                incoming: None,
                values: Box::new([self.evaluator.evaluate_in_state(view, &representative)?]),
            }
        } else {
            representative
        };
        let admission = if let Some(reduced) = &mut self.reduced {
            let concrete =
                self.seen
                    .admit(state, &self.states, limit, &mut self.evaluator.runtime)?;
            if matches!(concrete, Admission::New) {
                reduced.admit(
                    &projection,
                    &self.projections,
                    usize::MAX,
                    &mut self.evaluator.runtime,
                )?;
            }
            concrete
        } else {
            self.seen.admit(
                &projection,
                &self.projections,
                limit,
                &mut self.evaluator.runtime,
            )?
        };
        if matches!(admission, Admission::New) {
            self.projections.push(projection);
        }
        Ok(admission)
    }

    fn check_candidate(
        &mut self,
        parent: Option<usize>,
        state: &State,
    ) -> Result<Option<bool>, EvaluationFailure> {
        self.report.generated += 1;
        if let Some(statistics) = &mut self.evaluator.runtime.statistics {
            statistics.generated = self.report.generated;
            statistics.initial += usize::from(parent.is_none());
        }
        match self.admitted(parent, state) {
            Ok(admitted) => Ok(Some(admitted)),
            Err(error @ EvaluationFailure::ExpectedBoolean(_)) if parent.is_some() => {
                self.report.failure =
                    Some(error.to_string().trim_start_matches("Error: ").to_owned());
                self.report.evaluation_error = Some(error);
                self.path(parent, Some(state))?;
                Ok(None)
            }
            Err(error) => {
                if matches!(error, EvaluationFailure::ExpectedBoolean(_)) {
                    self.record_candidate_error(parent, state, &error);
                }
                Err(error)
            }
        }
    }

    fn visit(
        &mut self,
        parent: Option<usize>,
        candidates: impl IntoIterator<Item = State>,
    ) -> Result<(), EvaluationFailure> {
        for state in candidates {
            if self.expired() {
                break;
            }
            let sampled = self.limits.strategy.simulation().is_some();
            let admitted = if sampled {
                true
            } else {
                let Some(admitted) = self.check_candidate(parent, &state)? else {
                    break;
                };
                admitted
            };
            let index = self.states.len();
            let memory = &self.evaluator.runtime.memory;
            if memory.exhausted()
                || (admitted
                    && (!memory.reserve(&mut self.states) || !memory.reserve(&mut self.parents)))
            {
                self.report.failure = Some(crate::memory::INCOMPLETE.to_owned());
                break;
            }
            if admitted {
                match self.admit_state(&state)? {
                    Admission::Known(existing) if !sampled => {
                        if let Some(source) = parent {
                            self.check_actions(source, &state)?;
                            if self.report.failure.is_some() {
                                break;
                            }
                        }
                        if let Some(source) = parent
                            && !self.configuration.properties.is_empty()
                            && self.parents[existing].index() != parent
                            && let Some(action) = state.incoming
                        {
                            self.other_actions
                                .entry((source, existing))
                                .or_insert(action);
                        }
                        self.connect(parent, existing);
                        continue;
                    }
                    Admission::Full => {
                        self.report.failure = Some("Incomplete: state limit reached".to_owned());
                        break;
                    }
                    Admission::New | Admission::Known(_) => {}
                }
            }
            if let Some(statistics) = &mut self.evaluator.runtime.statistics {
                statistics.distinct = self.reduced.as_ref().map_or(self.seen.len(), Visited::len);
                statistics.queue =
                    self.report.remaining + usize::from(parent.is_none() && admitted);
                if admitted {
                    statistics.diameter = statistics.diameter.max(self.evaluator.runtime.level);
                }
            }
            if !sampled {
                let result = if parent.is_none() && admitted {
                    self.check_initial_temporal(&state)
                        .and_then(|()| self.check_safety(None, &state))
                } else {
                    self.check_safety(parent, &state)
                };
                if let Err(error) = result {
                    self.record_candidate_error(parent, &state, &error);
                    return Err(error);
                }
            }
            if admitted {
                if self.report.failure.is_none()
                    && matches!(self.limits.strategy, Strategy::BreadthFirst)
                {
                    self.report.remaining += 1;
                    if let Some(statistics) = &mut self.evaluator.runtime.statistics {
                        statistics.queue = self.report.remaining;
                    }
                }
                self.evaluator
                    .append_history(&state, parent, self.evaluator.runtime.level)?;
                self.states.push(state);
                self.parents.push(Parent::new(parent));
                if !self.configuration.properties.is_empty() {
                    self.levels.push(self.evaluator.runtime.level);
                }
                if self.needs_edges() {
                    self.edges.push(Vec::new());
                }
                self.connect(parent, index);
            }
            if self.report.failure.is_some() {
                break;
            }
        }
        Ok(())
    }

    fn record_candidate_error(
        &mut self,
        parent: Option<usize>,
        state: &State,
        error: &EvaluationFailure,
    ) {
        if parent.is_none()
            && error.tlc_lines().is_some()
            && let Ok(rendered) = state.print(self.evaluator.variables())
        {
            self.report.trace.push(rendered);
        }
    }

    fn check_safety(
        &mut self,
        parent: Option<usize>,
        state: &State,
    ) -> Result<(), EvaluationFailure> {
        for name in &self.configuration.invariants {
            let result = self
                .evaluator
                .evaluate_in_state(name, state)
                .and_then(|value| self.configured_predicate(name, &value));
            if self.invariant_result(parent, state, name, result)? {
                return Ok(());
            }
        }
        for position in 0..self.properties.invariants.len() {
            let property = &self.properties.invariants[position];
            let name = &property.name;
            let result = property
                .evaluate(
                    &mut self.evaluator,
                    super::States::full_current(state.values()),
                )
                .and_then(|value| predicate(name, &value));
            if !matches!(result, Ok(true)) {
                let failed = name.clone();
                if self.invariant_result(parent, state, &failed, result)? {
                    return Ok(());
                }
            }
        }
        if let Some(source) = parent {
            return self.check_actions(source, state);
        }
        for position in 0..self.properties.initial.len() {
            let property = &self.properties.initial[position];
            let name = &property.name;
            if !predicate(
                name,
                &property.evaluate(
                    &mut self.evaluator,
                    super::States::full_current(state.values()),
                )?,
            )? {
                self.report.violation = Some(Violation::InitialProperty(name.clone()));
                self.report.failure =
                    Some(format!("Property {name} is violated by the initial state."));
                self.path(None, Some(state))?;
                break;
            }
        }
        Ok(())
    }

    fn check_actions(&mut self, source: usize, state: &State) -> Result<(), EvaluationFailure> {
        for position in 0..self.properties.actions.len() {
            let property = &self.properties.actions[position];
            let name = &property.name;
            let transition =
                super::States::full_transition(self.states[source].values(), state.values());
            self.evaluator.runtime.level -= 1;
            let result = property.evaluate(&mut self.evaluator, transition);
            self.evaluator.runtime.level += 1;
            match result.and_then(|value| predicate(name, &value)) {
                Ok(true) => {}
                Ok(false) => {
                    self.report.violation = Some(Violation::ActionProperty(name.clone()));
                    self.report.failure = Some(format!("Action property {name} is violated."));
                    self.safety_failed(Some(source), state)?;
                    break;
                }
                Err(error) => {
                    self.report.violation = Some(Violation::ActionPropertyError);
                    self.report.failure = Some(format!(
                        "Evaluating action property {name} failed.\n{}",
                        error.to_string().trim_start_matches("Error: ")
                    ));
                    self.report.evaluation_error = Some(error);
                    self.path(Some(source), Some(state))?;
                    break;
                }
            }
        }
        Ok(())
    }

    fn invariant_result(
        &mut self,
        parent: Option<usize>,
        state: &State,
        name: &str,
        result: Result<bool, EvaluationFailure>,
    ) -> Result<bool, EvaluationFailure> {
        match result {
            Ok(true) => return Ok(false),
            Ok(false) => {}
            Err(error) if parent.is_some() && error.tlc_lines().is_some() => {
                self.report.violation = Some(Violation::InvariantError);
                let message = error.to_string();
                self.report.failure = Some(format!(
                    "Evaluating invariant {name} failed.\n{}",
                    message.trim_start_matches("Error: ")
                ));
                self.report.evaluation_error = Some(error);
                self.path(parent, Some(state))?;
                return Ok(true);
            }
            Err(error) => return Err(error),
        }
        self.report.violation = Some(Violation::Invariant(name.to_owned()));
        self.report.failure = Some(format!("Invariant {name} is violated."));
        self.safety_failed(parent, state)
    }

    fn safety_failed(
        &mut self,
        parent: Option<usize>,
        state: &State,
    ) -> Result<bool, EvaluationFailure> {
        self.path(parent, Some(state))?;
        match self.invariant_policy {
            InvariantPolicy::Stop => return Ok(true),
            InvariantPolicy::Continue(handler) => {
                handler(&self.report);
                self.report.trace.clear();
                self.report.standalone_error = false;
                self.report.violation = None;
                self.report.failure = None;
            }
        }
        Ok(false)
    }

    fn connect(&mut self, parent: Option<usize>, index: usize) {
        if let Some(source) = parent
            && self.needs_edges()
        {
            self.edges[source].push(index);
        }
    }

    fn configured_predicate(&self, name: &str, value: &Value) -> Result<bool, EvaluationFailure> {
        let Value::Boolean(holds) = value else {
            let Some(location) =
                metadata::predicate_location(self.specification, &self.evaluator.program, name)
            else {
                return Err(EvaluationFailure::ExpectedBoolean(vec![format!(
                    "Error: {name} did not evaluate to a boolean"
                )]));
            };
            return Err(EvaluationFailure::ExpectedBoolean(vec![format!(
                "Error: TLC expected a boolean value, but did not find one. {location}"
            )]));
        };
        Ok(*holds)
    }

    fn admitted(
        &mut self,
        parent: Option<usize>,
        state: &State,
    ) -> Result<bool, EvaluationFailure> {
        for name in &self.configuration.constraints {
            let value = self.evaluator.evaluate_in_state(name, state)?;
            if !self.configured_predicate(name, &value)? {
                return Ok(false);
            }
        }
        self.witness(None, state)?;
        if let Some(index) = parent {
            for name in &self.configuration.action_constraints {
                let value = self.evaluator.evaluate_at_level(
                    name,
                    &self.states[index],
                    state,
                    self.evaluator.runtime.level - 1,
                )?;
                if !self.configured_predicate(name, &value)? {
                    return Ok(false);
                }
            }
            self.witness(Some(index), state)?;
        }
        Ok(true)
    }
}

fn predicate(name: &str, value: &Value) -> Result<bool, EvaluationFailure> {
    match value {
        Value::Boolean(holds) => Ok(*holds),
        _ => Err(EvaluationFailure::Tlc(vec![format!(
            "{name} did not evaluate to a boolean"
        )])),
    }
}

fn render_incomplete(
    engine: &mut SpecificationEvaluator,
    alias: Option<&str>,
    current: super::StateFrame<'_>,
    partial: &[Option<Value>],
    level: usize,
) -> Result<String, EvaluationFailure> {
    let mut diagnostic = None;
    if let Some(name) = alias {
        let previous = std::mem::replace(&mut engine.runtime.level, level);
        let result = engine.evaluate_operator(
            name,
            super::States {
                current,
                next: super::StateFrame::Partial(partial),
            },
        );
        engine.runtime.level = previous;
        match result {
            Ok(value) => {
                if let Some(record) = value.as_record().map_err(|error| invalid(&error))? {
                    let names = record
                        .names()
                        .iter()
                        .map(|key| key.content().to_owned())
                        .collect::<Vec<_>>();
                    return State {
                        incoming: None,
                        values: record.values().into(),
                    }
                    .print(&names)
                    .map_err(|error| invalid(&error));
                }
            }
            Err(error) => {
                diagnostic = Some(Value::String(
                    engine
                        .table
                        .intern(error.to_string().trim_start_matches("Error: ")),
                ));
            }
        }
    }
    let prefix = if engine.variables().len() > 1 || diagnostic.is_some() {
        r"/\ "
    } else {
        ""
    };
    let mut lines = Vec::new();
    for (index, name) in engine.variables().iter().enumerate() {
        let text = match current.lookup(index) {
            Some(value) => value.trace_text().map_err(|error| invalid(&error))?,
            None => "null".to_owned(),
        };
        lines.push(format!("{prefix}{name} = {text}"));
    }
    if let Some(value) = diagnostic {
        lines.push(format!(
            "{prefix}_ALIASEvalError = {}",
            value.trace_text().map_err(|error| invalid(&error))?
        ));
    }
    Ok(lines.join("\n"))
}

fn alias_state(
    engine: &mut SpecificationEvaluator,
    alias: &str,
    state: &State,
    next: &State,
    level: usize,
) -> Result<Option<(Vec<String>, State)>, EvaluationFailure> {
    let (names, values) = match engine.evaluate_at_level(alias, state, next, level) {
        Ok(view) => {
            let Some(record) = view.as_record().map_err(|error| invalid(&error))? else {
                return Ok(None);
            };
            let names = record
                .names()
                .iter()
                .map(|name| name.content().to_owned())
                .collect();
            (names, record.values().into())
        }
        Err(error) => {
            let message = error.to_string();
            let mut names = engine.variables().to_vec();
            names.push("_ALIASEvalError".to_owned());
            let mut values = state.values().to_vec();
            values.push(Value::String(
                engine.table.intern(message.trim_start_matches("Error: ")),
            ));
            (names, values.into_boxed_slice())
        }
    };
    Ok(Some((
        names,
        State {
            incoming: None,
            values,
        },
    )))
}

struct Incomplete {
    values: Vec<Option<Value>>,
    action: Option<std::rc::Rc<Value>>,
}

#[derive(Clone, Copy)]
enum TraceEnd<'a> {
    Incomplete(&'a Incomplete),
    Safety,
    Simulation,
    Temporal(Option<usize>),
}

fn render(
    engine: &mut SpecificationEvaluator,
    alias: Option<&str>,
    path: &[&State],
    end: TraceEnd<'_>,
    mode: TraceMode,
) -> Result<Vec<String>, EvaluationFailure> {
    let loop_start = match end {
        TraceEnd::Temporal(start) => start,
        _ => None,
    };
    let saved = engine.runtime.history.take();
    let previous = engine.runtime.simulation_trace.clone();
    if alias.is_some()
        && engine.program.definitions.iter().any(|definition| {
            matches!(
                definition.body,
                crate::program::DefinitionBody::BuiltIn(crate::built_in::BuiltIn::Trace)
            )
        })
    {
        engine.runtime.history = Some(crate::evaluate::History::default());
    }
    let mut rendered = Vec::with_capacity(path.len());
    let mut prior_alias: Option<(Vec<String>, State)> = None;
    for (index, &state) in path.iter().enumerate() {
        if alias.is_some() {
            engine.append_history(state, index.checked_sub(1), index + 1)?;
            if let Some(history) = &mut engine.runtime.history {
                history.tip = Some(index);
            }
        }
        if let TraceEnd::Incomplete(incomplete) = end
            && index + 1 == path.len()
        {
            if let Some(trace) = &mut engine.runtime.simulation_trace {
                trace.candidate.clone_from(&incomplete.action);
            }
            let partial = &incomplete.values;
            rendered.push(render_incomplete(
                engine,
                alias,
                super::StateFrame::Full(state.values()),
                partial,
                index + 1,
            )?);
            rendered.push(render_incomplete(
                engine,
                alias,
                super::StateFrame::Partial(partial),
                partial,
                index + 2,
            )?);
            break;
        }
        let current = if let Some(name) = alias {
            let next = path
                .get(index + 1)
                .or_else(|| loop_start.map(|start| &path[start]))
                .copied()
                .unwrap_or(state);
            engine.set_candidate_action(next, (index + 2).min(path.len()))?;
            alias_state(engine, name, state, next, index + 1)?
        } else {
            None
        };
        let previous = if mode == TraceMode::Changes
            && index > 0
            && !(matches!(end, TraceEnd::Safety) && index + 1 == path.len())
        {
            Some(match (&current, &prior_alias) {
                (Some(_), Some((names, alias))) => (names.as_slice(), alias),
                _ => (engine.variables(), path[index - 1]),
            })
        } else {
            None
        };
        let (names, display) = match &current {
            Some((names, alias)) => (names.as_slice(), alias),
            None => (engine.variables(), state),
        };
        rendered.push(
            display
                .print_changes(names, previous, current.as_ref().map(|_| "_ALIASEvalError"))
                .map_err(|error| invalid(&error))?,
        );
        prior_alias = current;
    }
    engine.runtime.history = saved;
    engine.runtime.simulation_trace = previous;
    Ok(rendered)
}
