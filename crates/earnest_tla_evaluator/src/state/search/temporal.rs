mod product;

#[derive(Clone, Copy)]
enum WitnessEnd {
    Source,
    Target,
}

use super::properties::Cache;
use super::{Search, invalid, unsupported};
use crate::built_in::BuiltIn;
use crate::evaluate::{Binding, Environment, Evaluator, StateFrame, States, frame};
use crate::program::{
    Argument, Callee, DefinitionBody, FairnessKind, InstanceTarget, Node, NodeKind, OverrideStatus,
    Program,
};
use crate::state::{
    EvaluationFailure, SpecificationSource, State, contains_temporal_split, enabled_with_change,
    extract_specification_parts, failure_from_evaluation_error,
};

pub(super) fn definition<'program>(
    program: &'program Program,
    node: &'program Node,
    environment: &Environment<'program>,
) -> Result<(&'program Node, Environment<'program>), EvaluationFailure> {
    let failure = |error| failure_from_evaluation_error(&error);
    let local = match &node.kind {
        NodeKind::Local(index) => Some((*index, &[][..])),
        NodeKind::Call {
            callee: Callee::Local(index),
            arguments,
        } => Some((*index, arguments.as_slice())),
        _ => None,
    };
    if let Some((index, arguments)) = local {
        let found = frame(environment, index).map_err(failure)?;
        return match &found.binding {
            Binding::Lazy(lazy) => Ok((lazy.node, lazy.environment.clone())),
            Binding::Definition {
                index,
                substitutions,
            } => definition_body(
                program,
                *index,
                arguments,
                environment,
                substitutions.clone(),
            ),
            Binding::Operator(closure) => {
                let bound = Evaluator::bind_arguments(
                    arguments,
                    environment,
                    &closure.scope().map_err(failure)?,
                )
                .map_err(failure)?;
                Ok((closure.body, bound))
            }
            _ => Err(unsupported("Expected a local temporal formula")),
        };
    }
    let (index, arguments, substitutions) = match &node.kind {
        NodeKind::Call {
            callee: Callee::Definition(index),
            arguments,
        } => (*index, arguments, environment.substitutions.clone()),
        NodeKind::Instance {
            steps,
            target:
                InstanceTarget::Call {
                    callee: Callee::Definition(index),
                    arguments,
                },
        } => {
            let target =
                Evaluator::enter_instance_steps(program, steps, environment).map_err(failure)?;
            (*index, arguments, target.substitutions)
        }
        _ => return Err(unsupported("Expected a temporal operator")),
    };
    definition_body(program, index, arguments, environment, substitutions)
}

fn definition_body<'program>(
    program: &'program Program,
    index: usize,
    arguments: &'program [Argument],
    environment: &Environment<'program>,
    substitutions: Option<std::rc::Rc<crate::evaluate::SubstitutionFrame<'program>>>,
) -> Result<(&'program Node, Environment<'program>), EvaluationFailure> {
    let failure = |error| failure_from_evaluation_error(&error);
    let (resolved, status) = program.resolve_definition_index(index);
    let DefinitionBody::Expression(body) = &program.definitions[resolved].body else {
        return Err(unsupported("Expected a temporal expression"));
    };
    let base = match status {
        OverrideStatus::Original => Environment::with_substitutions(substitutions),
        OverrideStatus::Overridden => Environment::empty(),
    };
    let bound = Evaluator::bind_arguments(arguments, environment, &base).map_err(failure)?;
    Ok((body, bound))
}

struct TemporalGraph<'search> {
    memory: crate::memory::MemoryLimit,
    properties: &'search [super::properties::Property],
    source: &'search SpecificationSource,
    started: std::time::Instant,
    time_limit: Option<std::time::Duration>,
    parents: &'search [super::Parent],
    levels: &'search [usize],
    edges: &'search [Vec<usize>],
    states: &'search [State],
}

struct Witness<'search> {
    name: &'search str,
    path: Vec<usize>,
    start: Option<usize>,
}

fn probe_temporal<T>(
    engine: &crate::state::SpecificationEvaluator,
    run: impl FnOnce(&mut Evaluator<'_, '_>) -> T,
) -> Option<T> {
    let mut runtime = Box::new(crate::evaluate::RuntimeState::new());
    runtime.deadline = engine.runtime.deadline;
    runtime.program = Some(std::rc::Rc::clone(&engine.program));
    runtime.memory = engine.runtime.memory.clone();
    runtime.polynomial = engine.runtime.polynomial;
    let mut table = engine.table.clone();
    let mut definitions = engine.definition_values.clone();
    let mut printed = Vec::new();
    let mut probe = Evaluator::new(
        &engine.program,
        &mut table,
        &mut printed,
        &mut definitions,
        &mut runtime,
    );

    let result = run(&mut probe);
    let observed_runtime = probe.observed_runtime;
    drop(probe);
    (!observed_runtime && table.len() == engine.table.len()).then_some(result)
}

impl Search<'_> {
    pub(super) fn check_initial_temporal(&self, state: &State) -> Result<(), EvaluationFailure> {
        if self.properties.temporal.is_empty() {
            return Ok(());
        }
        let graph = product::Graph::new(
            self.started,
            self.limits.time_limit,
            &[],
            &[],
            self.evaluator.runtime.memory.clone(),
        );
        for property in &self.properties.temporal {
            let result = probe_temporal(&self.evaluator, |probe| {
                probe.set_level(1);
                let program = probe.program();
                let (body, environment) = property.resolve_with_cache(program, Cache::Isolated)?;
                let mut formulas = Formulas::new(program);
                let (required, _) =
                    formulas.requirements(probe, body, &environment, &self.evaluator.source)?;
                formulas
                    .advance(&graph, &required, probe, state, None)
                    .map(drop)
            });
            if let Some(Err(error)) = result
                && error.tlc_lines().is_some()
            {
                return Err(error);
            }
        }
        Ok(())
    }

    pub(super) fn check_temporal(&mut self, expanded: usize) -> Result<(), EvaluationFailure> {
        let engine = &mut self.evaluator;
        let graph = TemporalGraph {
            memory: engine.runtime.memory.clone(),
            properties: &self.properties.temporal,
            source: &engine.source,
            started: self.started,
            time_limit: self.limits.time_limit,
            parents: &self.parents[..expanded],
            levels: &self.levels,
            edges: &self.edges,
            states: &self.states,
        };
        if expanded < self.states.len()
            && !matches!(
                probe_temporal(engine, |probe| graph.find(probe, Cache::Isolated)),
                Some(Ok(Some(_)))
            )
        {
            self.expired();
            return Ok(());
        }
        let history = engine.runtime.history.take();
        let mut evaluator = Evaluator::new(
            &engine.program,
            &mut engine.table,
            &mut engine.printed,
            &mut engine.definition_values,
            &mut engine.runtime,
        );
        let witness = graph.find(&mut evaluator, Cache::Shared);
        drop(evaluator);
        engine.runtime.history = history;
        let witness = witness?;
        if let Some(Witness { name, path, start }) = witness {
            self.report.violation = Some(super::Violation::Temporal(name.to_owned()));
            self.report.failure = Some(format!("Property {name} is violated."));
            self.report.loop_start = start;
            let trace = path
                .iter()
                .map(|&index| &self.states[index])
                .collect::<Vec<_>>();
            if !self.configuration.postconditions.is_empty() {
                super::statistics::counterexample(
                    engine,
                    &trace,
                    start,
                    self.configuration,
                    |index| {
                        let source = path[index];
                        let target = *path
                            .get(index + 1)
                            .or_else(|| start.map(|first| &path[first]))?;
                        if self.parents[target].index() == Some(source) {
                            self.states[target].incoming.as_deref()
                        } else {
                            self.other_actions
                                .get(&(source, target))
                                .map(std::rc::Rc::as_ref)
                        }
                    },
                )?;
            }
            self.report.trace = super::render(
                engine,
                self.configuration.alias.as_deref(),
                &trace,
                super::TraceEnd::Temporal(start),
                self.trace_mode,
            )?;
        } else {
            self.expired();
        }
        Ok(())
    }
}

impl<'search> TemporalGraph<'search> {
    fn find(
        &self,
        evaluator: &mut Evaluator<'_, '_>,
        cache: Cache,
    ) -> Result<Option<Witness<'search>>, EvaluationFailure> {
        let program = evaluator.program();
        for property in self.properties {
            let name = &property.name;
            let (body, environment) = property.resolve_with_cache(program, cache)?;
            let mut formulas = Formulas::new(program);
            let (remaining, fairness) =
                formulas.requirements(evaluator, body, &environment, self.source)?;
            if self.properties.len() == 1
                && remaining.iter().any(|&index| formulas.impossible(index))
            {
                return Err(EvaluationFailure::TemporalTautology);
            }
            let mut graph = product::Graph::new(
                self.started,
                self.time_limit,
                self.parents,
                &remaining,
                self.memory.clone(),
            );
            let mut current = 0;
            while current < graph.len() && !graph.expired() {
                let source = graph.state(current);
                if source >= self.parents.len() {
                    current += 1;
                    continue;
                }
                evaluator.set_level(self.levels[source]);
                for target in self.edges[source]
                    .iter()
                    .copied()
                    .chain((!self.edges[source].contains(&source)).then_some(source))
                {
                    let alternatives = formulas.advance(
                        &graph,
                        graph.required(current),
                        evaluator,
                        &self.states[source],
                        Some(&self.states[target]),
                    )?;
                    if graph.expired() {
                        return Ok(None);
                    }
                    if alternatives.is_empty() {
                        continue;
                    }
                    let events = formulas.events(
                        &fairness,
                        evaluator,
                        States::full_transition(
                            self.states[source].values(),
                            self.states[target].values(),
                        ),
                    )?;
                    for (next, end) in alternatives {
                        graph.insert(target, next, events.clone(), Some(current), end);
                    }
                }
                current += 1;
            }
            let counterexample = graph.counterexample(name, &formulas.nodes, &fairness)?;
            if graph.expired() {
                return Ok(None);
            }
            if counterexample.is_some() {
                return Ok(counterexample);
            }
        }
        Ok(None)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Polarity {
    Positive,
    Negative,
}

impl Polarity {
    fn always(self, inner: usize) -> Formula<'static> {
        match self {
            Self::Positive => Formula::Always(inner),
            Self::Negative => Formula::Eventually(inner),
        }
    }

    fn conjunction(self, items: Vec<usize>) -> Formula<'static> {
        match self {
            Self::Positive => Formula::All(items),
            Self::Negative => Formula::Any(items),
        }
    }

    fn opposite(self) -> Self {
        match self {
            Self::Positive => Self::Negative,
            Self::Negative => Self::Positive,
        }
    }
}

enum Test<'program> {
    Predicate(&'program Node),
    Enabled(&'program Node, &'program Node),
    Taken(&'program Node, &'program Node),
}

enum Formula<'program> {
    Atom(Test<'program>, Environment<'program>, bool),
    Branch(&'program Node, Environment<'program>, usize, usize),
    NoMatch(&'program Node),
    Probe(usize),
    DeferredError(std::cell::OnceCell<Box<EvaluationFailure>>),
    Selection(usize, usize),
    All(Vec<usize>),
    Any(Vec<usize>),
    Always(usize),
    Eventually(usize),
}

#[derive(Clone, Copy)]
struct Fairness {
    root: usize,
    kind: FairnessKind,
    enabled: usize,
    taken: usize,
}

fn literal_boolean(node: &Node) -> Option<bool> {
    match &node.kind {
        NodeKind::Literal(earnest_tla_values::Value::Boolean(value)) => Some(*value),
        NodeKind::Call {
            callee: Callee::BuiltIn(BuiltIn::True),
            ..
        } => Some(true),
        NodeKind::Call {
            callee: Callee::BuiltIn(BuiltIn::False),
            ..
        } => Some(false),
        _ => None,
    }
}

struct Formulas<'program> {
    remaining: usize,
    guarded: std::collections::HashMap<usize, usize>,
    fairness: Vec<Fairness>,
    program: &'program Program,
    nodes: Vec<Formula<'program>>,
}

impl<'program> Formulas<'program> {
    fn new(program: &'program Program) -> Self {
        Self {
            remaining: super::properties::EXPANSION_BUDGET,
            guarded: std::collections::HashMap::new(),
            program,
            nodes: Vec::new(),
            fairness: Vec::new(),
        }
    }

    fn add(&mut self, formula: Formula<'program>) -> usize {
        let index = self.nodes.len();
        self.nodes.push(formula);
        index
    }

    fn impossible(&self, index: usize) -> bool {
        match &self.nodes[index] {
            Formula::Selection(arm, guard) => self.impossible(*arm) || self.impossible(*guard),
            Formula::All(items) => items.iter().any(|&item| self.impossible(item)),
            Formula::Any(items) => items.iter().all(|&item| self.impossible(item)),
            Formula::Atom(Test::Predicate(node), _, positive) => match node.kind {
                NodeKind::Call {
                    callee: Callee::BuiltIn(BuiltIn::True),
                    ..
                } => !positive,
                NodeKind::Call {
                    callee: Callee::BuiltIn(BuiltIn::False),
                    ..
                } => *positive,
                NodeKind::Literal(earnest_tla_values::Value::Boolean(value)) => value != *positive,
                _ => false,
            },
            _ => false,
        }
    }

    fn include_guarded_errors(&mut self, required: &mut [usize]) {
        if self.guarded.is_empty() {
            return;
        }
        let mut errors = std::collections::HashMap::new();
        let empty = self.add(Formula::Any(Vec::new()));
        for index in 0..empty {
            let mut alternatives = Vec::new();
            match &self.nodes[index] {
                Formula::Atom(Test::Predicate(node), _, _)
                    if self.guarded.contains_key(&index) && literal_boolean(node).is_none() =>
                {
                    alternatives.push(self.add(Formula::Probe(index)));
                }
                Formula::NoMatch(_) if self.guarded.contains_key(&index) => {
                    alternatives.push(index);
                }
                Formula::All(items) | Formula::Any(items) => {
                    alternatives.extend(items.iter().filter_map(|item| errors.get(item).copied()));
                }
                Formula::Selection(arm, guard) => {
                    alternatives.extend(errors.get(guard).copied());
                    if let Some(&failure) = errors.get(arm) {
                        alternatives.push(self.add(Formula::Selection(failure, *guard)));
                    }
                }
                Formula::Branch(condition, environment, yes, no) => {
                    let yes = errors.get(yes).copied().unwrap_or(empty);
                    let no = errors.get(no).copied().unwrap_or(empty);
                    let marker = self.guarded.get(&index).copied();
                    if yes != empty || no != empty || marker.is_some() {
                        let branch =
                            self.add(Formula::Branch(condition, environment.clone(), yes, no));
                        if let Some(marker) = marker {
                            self.guarded.insert(branch, marker);
                        }
                        alternatives.push(branch);
                    }
                }
                Formula::Always(inner) | Formula::Eventually(inner) => {
                    if let Some(&failure) = errors.get(inner) {
                        alternatives.push(self.add(Formula::Eventually(failure)));
                    }
                }
                _ => {}
            }
            match alternatives.as_slice() {
                [] => continue,
                [only] => errors.insert(index, *only),
                _ => errors.insert(index, self.add(Formula::Any(alternatives))),
            };
        }
        let Some((property, premises)) = required.split_first_mut() else {
            return;
        };
        let mut witnesses = vec![*property];
        witnesses.extend(errors.get(property).copied());
        for premise in premises {
            if let Some(&failure) = errors.get(premise) {
                witnesses.push(failure);
                *premise = self.add(Formula::Any(vec![*premise, failure]));
            }
        }
        if witnesses.len() > 1 {
            *property = self.add(Formula::Any(witnesses));
        }
    }

    fn requirements(
        &mut self,
        evaluator: &mut Evaluator<'program, '_>,
        body: &'program Node,
        environment: &Environment<'program>,
        source: &SpecificationSource,
    ) -> Result<(Vec<usize>, Vec<Fairness>), EvaluationFailure> {
        let property = self.compile(evaluator, body, environment, Polarity::Negative, 0)?;
        let mut required = vec![property];
        if let SpecificationSource::Formula {
            specification_definition,
        } = *source
        {
            let parts = extract_specification_parts(self.program, specification_definition)?;
            for (node, environment) in parts.temporal {
                required.push(self.compile(
                    evaluator,
                    node,
                    &environment,
                    Polarity::Positive,
                    0,
                )?);
            }
        }
        self.include_guarded_errors(&mut required);
        let mut fairness = Vec::new();
        let mut remaining = Vec::new();
        while let Some(index) = required.pop() {
            if let Some(condition) = self.fairness.iter().find(|item| item.root == index) {
                fairness.push(*condition);
            } else if let Formula::All(items) = &self.nodes[index] {
                required.extend(items);
            } else {
                remaining.push(index);
            }
        }
        Ok((remaining, fairness))
    }

    fn events(
        &self,
        fairness: &[Fairness],
        evaluator: &mut Evaluator<'program, '_>,
        states: States<'_>,
    ) -> Result<Vec<usize>, EvaluationFailure> {
        let mut events = Vec::new();
        for condition in fairness {
            for index in [condition.enabled, condition.taken] {
                if let Formula::Atom(test, environment, _) = &self.nodes[index]
                    && test.holds(evaluator, environment, states)?
                {
                    events.push(index);
                }
            }
        }
        Ok(events)
    }

    fn fairness(
        &mut self,
        kind: FairnessKind,
        action: &'program Node,
        subscript: &'program Node,
        environment: &Environment<'program>,
        polarity: Polarity,
    ) -> Formula<'program> {
        let positive = polarity == Polarity::Positive;
        let disabled = self.add(Formula::Atom(
            Test::Enabled(action, subscript),
            environment.clone(),
            !positive,
        ));
        let taken = self.add(Formula::Atom(
            Test::Taken(action, subscript),
            environment.clone(),
            positive,
        ));
        let inactivity = if kind == FairnessKind::Weak {
            polarity
        } else {
            polarity.opposite()
        };
        let inner = self.add(inactivity.opposite().always(disabled));
        let inactive = self.add(inactivity.always(inner));
        let eventual = self.add(polarity.opposite().always(taken));
        let recurring = self.add(polarity.always(eventual));
        if positive {
            self.fairness.push(Fairness {
                root: self.nodes.len(),
                kind,
                enabled: disabled,
                taken,
            });
        }
        polarity.opposite().conjunction(vec![inactive, recurring])
    }

    fn quantified(
        &mut self,
        evaluator: &mut Evaluator<'program, '_>,
        node: &'program Node,
        environment: &Environment<'program>,
        polarity: Polarity,
        depth: usize,
    ) -> Result<Formula<'program>, EvaluationFailure> {
        let NodeKind::Quantified {
            junction,
            bounds,
            body,
        } = &node.kind
        else {
            return Err(unsupported("Expected a bounded temporal quantifier"));
        };
        let failure = |error| failure_from_evaluation_error(&error);
        let slots = evaluator
            .slots(bounds, environment, States::empty())
            .map_err(failure)?;
        let mut items = Vec::new();
        for choice in Evaluator::choices(&slots) {
            self.remaining = self
                .remaining
                .checked_sub(1)
                .ok_or_else(|| unsupported("Too many temporal quantifier choices"))?;
            evaluator.reserve_output(&mut items).map_err(failure)?;
            let bound = Evaluator::bind_choice(&slots, &choice, environment).map_err(failure)?;
            items.push(self.compile(evaluator, body, &bound, polarity, depth + 1)?);
        }
        Ok(if junction.empty_value() {
            polarity
        } else {
            polarity.opposite()
        }
        .conjunction(items))
    }

    fn conditional(
        &mut self,
        evaluator: &mut Evaluator<'program, '_>,
        node: &'program Node,
        environment: &Environment<'program>,
        polarity: Polarity,
        depth: usize,
    ) -> Result<usize, EvaluationFailure> {
        let NodeKind::If {
            condition,
            then,
            otherwise,
        } = &node.kind
        else {
            unreachable!("expected a conditional")
        };
        let recursive = self.program.definitions.iter().enumerate().any(|(index, definition)| {
            matches!(&definition.body, DefinitionBody::Expression(body) if std::ptr::eq(body, node) && crate::program::references_definition(body, index))
        });
        let temporal_guard = contains_temporal_split(self.program, condition, environment, 0);
        if temporal_guard
            && let (Some(yes), Some(no)) = (literal_boolean(then), literal_boolean(otherwise))
            && yes != no
        {
            return self.compile(
                evaluator,
                condition,
                environment,
                if yes { polarity } else { polarity.opposite() },
                depth + 1,
            );
        }
        if !temporal_guard && recursive {
            let observed = std::mem::take(&mut evaluator.observed_runtime);
            let result = evaluator.boolean(condition, environment, States::empty());
            let dynamic = evaluator.observed_runtime;
            evaluator.observed_runtime |= observed;
            if !dynamic {
                match result {
                    Ok(Ok(selected)) => {
                        let branch = if selected { then } else { otherwise };
                        return self.compile(evaluator, branch, environment, polarity, depth + 1);
                    }
                    Ok(Err(_)) => {
                        return Err(failure_from_evaluation_error(
                            &evaluator.expected_boolean(condition),
                        ));
                    }
                    Err(error) if error.kind == crate::error::ErrorKind::MissingState => {}
                    Err(error) => return Err(failure_from_evaluation_error(&error)),
                }
            }
        }
        if recursive {
            return Err(unsupported(
                "Recursive temporal guard depends on a state variable",
            ));
        }
        let yes = self.compile(evaluator, then, environment, polarity, depth + 1)?;
        let no = self.compile(evaluator, otherwise, environment, polarity, depth + 1)?;
        self.branch(evaluator, condition, environment, yes, no, depth)
    }

    fn branch(
        &mut self,
        evaluator: &mut Evaluator<'program, '_>,
        condition: &'program Node,
        environment: &Environment<'program>,
        yes: usize,
        no: usize,
        depth: usize,
    ) -> Result<usize, EvaluationFailure> {
        if !contains_temporal_split(self.program, condition, environment, 0) {
            return Ok(self.add(Formula::Branch(condition, environment.clone(), yes, no)));
        }
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or_else(|| unsupported("Too many temporal branches"))?;
        self.guard_selection(yes);
        self.guard_selection(no);
        let guard = self.compile(
            evaluator,
            condition,
            environment,
            Polarity::Positive,
            depth + 1,
        )?;
        let negated = self.compile(
            evaluator,
            condition,
            environment,
            Polarity::Negative,
            depth + 1,
        )?;
        let left = self.add(Formula::Selection(yes, guard));
        let right = self.add(Formula::Selection(no, negated));
        Ok(self.add(Formula::Any(vec![left, right])))
    }

    fn guard_selection(&mut self, index: usize) {
        let mut pending = vec![index];
        while let Some(current) = pending.pop() {
            if self.guarded.contains_key(&current) {
                continue;
            }
            match &self.nodes[current] {
                Formula::Atom(Test::Predicate(_), _, _) | Formula::NoMatch(_) => {}
                Formula::Branch(_, _, yes, no) => pending.extend([*yes, *no]),
                Formula::Selection(arm, guard) => {
                    pending.extend([*arm, *guard]);
                    continue;
                }
                Formula::Any(items) | Formula::All(items) => {
                    pending.extend(items);
                    continue;
                }
                Formula::Always(inner) | Formula::Eventually(inner) => {
                    pending.push(*inner);
                    continue;
                }
                _ => continue,
            }
            let marker = self.add(Formula::DeferredError(std::cell::OnceCell::new()));
            self.guarded.insert(current, marker);
        }
    }

    fn guarded_failure(
        &self,
        index: usize,
        error: EvaluationFailure,
    ) -> Result<usize, EvaluationFailure> {
        let Some(&marker) = self.guarded.get(&index) else {
            return Err(error);
        };
        if error.tlc_lines().is_none() {
            return Err(error);
        }
        let Formula::DeferredError(slot) = &self.nodes[marker] else {
            unreachable!("deferred evaluation failure")
        };
        slot.get_or_init(|| Box::new(error));
        Ok(marker)
    }

    fn case(
        &mut self,
        evaluator: &mut Evaluator<'program, '_>,
        node: &'program Node,
        environment: &Environment<'program>,
        polarity: Polarity,
        depth: usize,
    ) -> Result<usize, EvaluationFailure> {
        let NodeKind::Case { arms, other } = &node.kind else {
            unreachable!("expected CASE")
        };
        let mut result = if let Some(other) = other {
            self.compile(evaluator, other, environment, polarity, depth + 1)?
        } else {
            self.add(Formula::NoMatch(node))
        };
        for (guard, value) in arms.iter().rev() {
            let yes = self.compile(evaluator, value, environment, polarity, depth + 1)?;
            result = self.branch(evaluator, guard, environment, yes, result, depth)?;
        }
        Ok(result)
    }

    fn compile(
        &mut self,
        evaluator: &mut Evaluator<'program, '_>,
        node: &'program Node,
        environment: &Environment<'program>,
        polarity: Polarity,
        depth: usize,
    ) -> Result<usize, EvaluationFailure> {
        let failure = |error| failure_from_evaluation_error(&error);
        evaluator.check_deadline().map_err(failure)?;
        evaluator.reserve_output(&mut self.nodes).map_err(failure)?;
        if depth >= super::super::EXPANSION_LIMIT {
            return Err(unsupported("Recursive or deeply nested temporal formula"));
        }
        let positive = polarity == Polarity::Positive;
        if !contains_temporal_split(self.program, node, environment, 0) {
            return Ok(self.add(Formula::Atom(
                Test::Predicate(node),
                environment.clone(),
                positive,
            )));
        }
        if matches!(node.kind, NodeKind::Case { .. }) {
            return self.case(evaluator, node, environment, polarity, depth);
        }
        if matches!(node.kind, NodeKind::If { .. }) {
            return self.conditional(evaluator, node, environment, polarity, depth);
        }
        let mut child =
            |operand, polarity| self.compile(evaluator, operand, environment, polarity, depth + 1);
        let formula = match &node.kind {
            NodeKind::Always(inner) => polarity.always(child(inner, polarity)?),
            NodeKind::Eventually(inner) => polarity.opposite().always(child(inner, polarity)?),
            NodeKind::LeadsTo(left, right) => {
                let trigger = child(left, polarity.opposite())?;
                let response = child(right, polarity)?;
                let eventual = self.add(polarity.opposite().always(response));
                let implication =
                    self.add(polarity.opposite().conjunction(vec![trigger, eventual]));
                polarity.always(implication)
            }
            NodeKind::And(left, right) => {
                polarity.conjunction(vec![child(left, polarity)?, child(right, polarity)?])
            }
            NodeKind::Or(left, right) => polarity
                .opposite()
                .conjunction(vec![child(left, polarity)?, child(right, polarity)?]),
            NodeKind::Implies(left, right) => polarity.opposite().conjunction(vec![
                child(left, polarity.opposite())?,
                child(right, polarity)?,
            ]),
            NodeKind::ConjunctionList(items) | NodeKind::DisjunctionList(items) => {
                let operands = items
                    .iter()
                    .map(|item| child(item, polarity))
                    .collect::<Result<_, _>>()?;
                match node.kind {
                    NodeKind::ConjunctionList(_) => polarity.conjunction(operands),
                    _ => polarity.opposite().conjunction(operands),
                }
            }
            NodeKind::Fairness {
                kind,
                subscript,
                action,
            } => self.fairness(*kind, action, subscript, environment, polarity),
            NodeKind::Quantified { .. } => {
                self.quantified(evaluator, node, environment, polarity, depth)?
            }
            NodeKind::Call {
                callee: Callee::BuiltIn(BuiltIn::Equivalent),
                arguments,
            } if let [Argument::Value(left), Argument::Value(right)] = arguments.as_slice() => {
                let first = vec![child(left, Polarity::Positive)?, child(right, polarity)?];
                let second = vec![
                    child(left, Polarity::Negative)?,
                    child(right, polarity.opposite())?,
                ];
                Formula::Any(vec![
                    self.add(Formula::All(first)),
                    self.add(Formula::All(second)),
                ])
            }
            NodeKind::Call {
                callee: Callee::BuiltIn(BuiltIn::Not),
                arguments,
            } if let [Argument::Value(inner)] = arguments.as_slice() => {
                return child(inner, polarity.opposite());
            }
            NodeKind::Let { definitions, body } => {
                let inner = Evaluator::let_environment(definitions, environment);
                return self.compile(evaluator, body, &inner, polarity, depth + 1);
            }
            NodeKind::Call {
                callee: Callee::Definition(_) | Callee::Local(_),
                ..
            }
            | NodeKind::Local(_)
            | NodeKind::Instance { .. } => {
                let (body, bound) = definition(self.program, node, environment)?;
                return self.compile(evaluator, body, &bound, polarity, depth + 1);
            }
            _ => Formula::Atom(Test::Predicate(node), environment.clone(), positive),
        };
        Ok(self.add(formula))
    }

    fn advance(
        &self,
        graph: &product::Graph,
        required: &[usize],
        evaluator: &mut Evaluator<'program, '_>,
        source: &State,
        target: Option<&State>,
    ) -> Result<Vec<(Vec<usize>, WitnessEnd)>, EvaluationFailure> {
        let mut splits = std::collections::HashSet::new();
        let mut alternatives = vec![(required.to_vec(), Vec::new(), WitnessEnd::Source)];
        let mut results = Vec::new();
        let states = match target {
            Some(target) => States::full_transition(source.values(), target.values()),
            None => States::full_current(source.values()),
        };
        let mut observations = std::collections::HashMap::new();
        let mut observe = |index: usize,
                           test: &Test<'program>,
                           environment: &Environment<'program>,
                           evaluator: &mut Evaluator<'program, '_>| {
            if let Some(marker) = self.guarded.get(&index) {
                observations
                    .entry(*marker)
                    .or_insert_with(|| test.holds(evaluator, environment, states))
                    .clone()
            } else {
                test.holds(evaluator, environment, states)
            }
        };
        'branch: while let Some((mut pending, mut next, mut end)) = alternatives.pop() {
            if graph.expired() {
                return Ok(Vec::new());
            }
            while let Some(index) = pending.pop() {
                if matches!(self.nodes[index], Formula::Any(_) | Formula::Eventually(_))
                    && !splits.insert((index, pending.clone(), next.clone()))
                {
                    continue 'branch;
                }
                match &self.nodes[index] {
                    Formula::Branch(guard, environment, yes, no) => {
                        match observe(index, &Test::Predicate(guard), environment, evaluator) {
                            Ok(value) => pending.push(if value { *yes } else { *no }),
                            Err(error) => next.push(self.guarded_failure(index, error)?),
                        }
                    }
                    Formula::NoMatch(node) => {
                        let error = failure_from_evaluation_error(&evaluator.located(
                            "Attempted to evaluate a CASE with no conditions true.",
                            node,
                        ));
                        next.push(self.guarded_failure(index, error)?);
                    }
                    Formula::Atom(test, environment, positive) => {
                        if test.needs_successor() {
                            if target.is_none() {
                                continue 'branch;
                            }
                            end = WitnessEnd::Target;
                        }
                        match observe(index, test, environment, evaluator) {
                            Ok(value) if value != *positive => continue 'branch,
                            Ok(_) => {}
                            Err(error) => next.push(self.guarded_failure(index, error)?),
                        }
                    }
                    Formula::Probe(original) => {
                        let Formula::Atom(test, environment, _) = &self.nodes[*original] else {
                            unreachable!("guarded predicate")
                        };
                        if target.is_none() && test.needs_successor() {
                            continue 'branch;
                        }
                        match observe(*original, test, environment, evaluator) {
                            Ok(_) => continue 'branch,
                            Err(error) => next.push(self.guarded_failure(*original, error)?),
                        }
                    }
                    Formula::DeferredError(_) => next.push(index),
                    Formula::Selection(arm, guard) => pending.extend([*arm, *guard]),
                    Formula::All(items) => pending.extend(items),
                    Formula::Any(items) => {
                        for item in items {
                            let mut branch = pending.clone();
                            branch.push(*item);
                            alternatives.push((branch, next.clone(), end));
                        }
                        continue 'branch;
                    }
                    Formula::Always(inner) => {
                        pending.push(*inner);
                        next.push(index);
                    }
                    Formula::Eventually(inner) => {
                        let mut deferred = next.clone();
                        deferred.push(index);
                        alternatives.push((pending.clone(), deferred, end));
                        pending.push(*inner);
                    }
                }
            }
            next.sort_unstable();
            next.dedup();
            results.push((next, end));
        }
        Ok(results)
    }
}

impl<'program> Test<'program> {
    fn needs_successor(&self) -> bool {
        matches!(
            self,
            Self::Taken(_, _)
                | Self::Predicate(Node {
                    kind: NodeKind::Square { .. } | NodeKind::Angle { .. },
                    ..
                })
        )
    }

    fn holds(
        &self,
        evaluator: &mut Evaluator<'program, '_>,
        environment: &Environment<'program>,
        states: States<'_>,
    ) -> Result<bool, EvaluationFailure> {
        let failure =
            |error: crate::error::EvaluationError| match failure_from_evaluation_error(&error) {
                EvaluationFailure::Tlc(lines)
                    if error.kind == crate::error::ErrorKind::MissingState =>
                {
                    EvaluationFailure::UndefinedTemporalIdentifier(lines)
                }
                other => other,
            };
        match self {
            Self::Enabled(action, subscript) => enabled_with_change(
                evaluator,
                action,
                environment,
                states.current,
                Some(subscript),
            )
            .map_err(failure),
            Self::Taken(_, _)
                if matches!((states.current, states.next),
                (StateFrame::Full(before), StateFrame::Full(after)) if std::ptr::eq(before, after)) =>
            {
                Ok(false)
            }
            Self::Predicate(node) | Self::Taken(node, _) => {
                let holds = evaluator
                    .boolean(node, environment, states)
                    .map_err(failure)?
                    .map_err(|_| failure(evaluator.expected_boolean(node)))?;
                if holds && let Self::Taken(_, subscript) = self {
                    let before = evaluator
                        .evaluate(subscript, environment, states.unprimed())
                        .map_err(failure)?;
                    let after = evaluator
                        .evaluate_primed(subscript, environment, states)
                        .map_err(failure)?;
                    return Ok(!before.equals(&after).map_err(|error| invalid(&error))?);
                }
                Ok(holds)
            }
        }
    }
}
