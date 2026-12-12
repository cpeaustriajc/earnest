pub(crate) mod composition;
pub(crate) mod search;
mod simulation;
mod universal;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use universal::Choices;
pub(crate) use universal::Pending;

use earnest_tla_syntax::{Config, Specification};
use earnest_tla_values::{Fingerprint, InternTable, Value, ValueError};

use crate::Unsupported;
use crate::built_in::BuiltIn;
use crate::error::{ErrorKind, EvaluationError};
use crate::evaluate::{
    Binding, Environment, Evaluator, RuntimeState, StateFrame, States, SubstitutionFrame, frame,
    kind_string, shown,
};
use crate::lower::{self, Refusal};
use crate::program::{
    Argument, BoundNode, Callee, DefinitionBody, InstanceTarget, Junction, Node, NodeKind,
    OperatorReference, OverrideStatus, Program, RootFallback, RootSymbol,
};
use crate::sets;

pub(crate) const EXPANSION_LIMIT: usize = 64;

#[derive(Clone, Debug)]
pub(crate) enum IncomingAction {
    Named {
        definition: usize,
        arguments: Vec<Value>,
    },
    Branch {
        definition: Option<usize>,
        arguments: Vec<Value>,
        module: usize,
        start: earnest_tla_syntax::Place,
        end: earnest_tla_syntax::Place,
    },
}

impl IncomingAction {
    fn branch(
        program: &Program,
        node: &Node,
        definition: Option<usize>,
        arguments: Vec<Value>,
    ) -> Option<Rc<Self>> {
        let end = *program.action_ends.get(&(node.module, node.place))?;
        Some(Rc::new(Self::Branch {
            definition,
            arguments,
            module: node.module,
            start: node.place,
            end,
        }))
    }
}

/// One assignment of a [`Value`] to each declared variable of a specification, ordered
/// lexicographically by variable name.
#[derive(Clone, Debug)]
pub struct State {
    incoming: Option<Rc<IncomingAction>>,
    values: Box<[Value]>,
}

impl State {
    /// The assigned values in the order of [`SpecificationEvaluator::variables`].
    #[must_use]
    pub fn values(&self) -> &[Value] {
        &self.values
    }

    /// The value assigned to the variable at `index`, if `index` is within bounds.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&Value> {
        self.values.get(index)
    }

    /// Computes TLC's 64-bit `FP64` fingerprint across all variable values in variable order.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when any variable's value contains an infinite set, `Seq(S)`, or a set
    /// whose elements cannot be listed or compared.
    pub fn fingerprint(&self) -> Result<Fingerprint, ValueError> {
        let mut fingerprint = Fingerprint::new();
        for value in &self.values {
            fingerprint = fingerprint.extend(value)?;
        }
        Ok(fingerprint)
    }

    /// Formats each variable assignment as TLC formats a state, using [`Value::trace_text`].
    ///
    /// Gives an empty string for zero variables, `name = value` for one variable, and
    /// `/\ name = value` lines for two or more.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when any variable's value contains a set or function domain that cannot
    /// be normalized.
    pub fn print(&self, variables: &[String]) -> Result<String, ValueError> {
        self.print_changes(variables, None, None)
    }

    fn print_changes(
        &self,
        variables: &[String],
        previous: Option<(&[String], &Self)>,
        always_print: Option<&str>,
    ) -> Result<String, ValueError> {
        let prefix = if variables.len().min(self.values.len()) > 1 {
            "/\\ "
        } else {
            ""
        };
        let mut lines = Vec::new();
        for (index, (name, value)) in variables.iter().zip(&self.values).enumerate() {
            if let Some((names, state)) = previous
                && always_print != Some(name.as_str())
            {
                let prior = if names.get(index) == Some(name) {
                    state.get(index)
                } else {
                    names
                        .iter()
                        .position(|key| key == name)
                        .and_then(|i| state.get(i))
                };
                if prior.is_some_and(|old| matches!(old.equals(value), Ok(true))) {
                    continue;
                }
            }
            lines.push(format!("{prefix}{name} = {}", value.trace_text()?));
        }
        Ok(lines.join("\n"))
    }
}

/// Why specification setup or state evaluation failed.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EvaluationFailure {
    /// TLC refused the configuration, formula, or value, with TLC's message lines.
    Tlc(Vec<String>),
    /// A temporal predicate read an unassigned variable.
    UndefinedTemporalIdentifier(Vec<String>),
    /// A configured predicate produced a value other than TRUE or FALSE.
    ExpectedBoolean(Vec<String>),
    /// The TLC module’s Assert operator failed.
    FailedAssert(Vec<String>),
    /// A configuration directive cannot be applied to the specified module.
    Configuration(String),
    /// An invariant contains a prime or temporal operator.
    InvalidInvariant(String),
    /// TLC found no temporal obligations after simplifying the negated property.
    TemporalTautology,
    /// The specification uses a part of TLA+ that earnest cannot evaluate yet.
    Unsupported(Unsupported),
}

impl EvaluationFailure {
    /// TLC's error lines when the failure came from TLC semantics rather than an unimplemented
    /// feature.
    #[must_use]
    pub fn tlc_lines(&self) -> Option<&[String]> {
        match self {
            EvaluationFailure::Tlc(lines)
            | EvaluationFailure::UndefinedTemporalIdentifier(lines)
            | EvaluationFailure::ExpectedBoolean(lines)
            | EvaluationFailure::FailedAssert(lines) => Some(lines),
            EvaluationFailure::Unsupported(_)
            | EvaluationFailure::InvalidInvariant(_)
            | EvaluationFailure::Configuration(_)
            | EvaluationFailure::TemporalTautology => None,
        }
    }

    /// The unsupported-feature report when earnest could not evaluate the specification.
    #[must_use]
    pub fn unsupported(&self) -> Option<&Unsupported> {
        match self {
            EvaluationFailure::Tlc(_)
            | EvaluationFailure::UndefinedTemporalIdentifier(_)
            | EvaluationFailure::ExpectedBoolean(_)
            | EvaluationFailure::FailedAssert(_)
            | EvaluationFailure::InvalidInvariant(_)
            | EvaluationFailure::Configuration(_)
            | EvaluationFailure::TemporalTautology => None,
            EvaluationFailure::Unsupported(unsupported) => Some(unsupported),
        }
    }
}

impl fmt::Display for EvaluationFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EvaluationFailure::Tlc(lines)
            | EvaluationFailure::UndefinedTemporalIdentifier(lines)
            | EvaluationFailure::ExpectedBoolean(lines)
            | EvaluationFailure::FailedAssert(lines) => formatter.write_str(&lines.join("\n")),
            EvaluationFailure::TemporalTautology => formatter
                .write_str("Temporal formula is a tautology (its negation is unsatisfiable)."),
            EvaluationFailure::Configuration(message)
            | EvaluationFailure::InvalidInvariant(message) => formatter.write_str(message),
            EvaluationFailure::Unsupported(unsupported) => unsupported.fmt(formatter),
        }
    }
}

impl std::error::Error for EvaluationFailure {}

#[derive(Clone, Copy, Debug)]
enum SpecificationSource {
    Assumptions,
    Explicit {
        initial_definition: usize,
        next_definition: Option<usize>,
    },
    Formula {
        specification_definition: usize,
    },
}

/// Evaluates initial states, successor states, and state or transition expressions for one TLA+
/// specification and configuration as TLC 1.8.0 does.
#[derive(Debug)]
pub struct SpecificationEvaluator {
    program: Rc<Program>,
    table: InternTable,
    printed: Vec<String>,
    definition_values: HashMap<usize, Value>,
    runtime: Box<RuntimeState>,
    source: SpecificationSource,
    has_next: bool,
    successor_policy: SuccessorPolicy,
}

impl SpecificationEvaluator {
    /// Prepares `specification` with `configuration` for state and action evaluation.
    ///
    /// # Errors
    ///
    /// Gives [`EvaluationFailure::Tlc`] when TLC refuses the configuration, overrides, or formula
    /// definitions, or [`EvaluationFailure::Unsupported`] when the specification uses an
    /// unsupported TLA+ feature.
    pub fn new(
        specification: &Specification,
        configuration: &Config,
    ) -> Result<Self, EvaluationFailure> {
        let mut evaluator = Self::with_polynomial(
            specification,
            configuration,
            crate::FingerprintPolynomial::default(),
            crate::Strategy::BreadthFirst,
        )?;
        evaluator.runtime.program = Some(Rc::clone(&evaluator.program));
        Ok(evaluator)
    }

    fn with_polynomial(
        specification: &Specification,
        configuration: &Config,
        polynomial: crate::FingerprintPolynomial,
        strategy: crate::Strategy,
    ) -> Result<Self, EvaluationFailure> {
        let mut table = InternTable::new();
        let program = match lower::lower(specification, configuration, &mut table, strategy) {
            Ok(lowered) => lowered,
            Err(Refusal::Tlc(lines)) => return Err(EvaluationFailure::Tlc(lines)),
            Err(Refusal::Unsupported(message)) => {
                return Err(EvaluationFailure::Unsupported(Unsupported { message }));
            }
        };
        validate_substitutions(specification, &program, &mut table, polynomial)?;
        let mut runtime = Box::new(RuntimeState::new());
        runtime.polynomial = polynomial;
        if crate::program::uses_history(&program, configuration.alias.as_deref()) {
            runtime.history = Some(crate::evaluate::History::default());
        }
        let (source, has_next) = resolve_specification_source(&program, configuration)?;
        let program = Rc::new(program);
        Ok(Self {
            program,
            table,
            printed: Vec::new(),
            definition_values: HashMap::new(),
            runtime,
            source,
            has_next,
            successor_policy: SuccessorPolicy::Enumerate,
        })
    }

    fn append_history(
        &mut self,
        state: &State,
        parent: Option<usize>,
        level: usize,
    ) -> Result<(), EvaluationFailure> {
        let action = self.trace_action(state, level)?;
        if let Some(trace) = &mut self.runtime.simulation_trace {
            trace.select(level, action.clone());
        }
        if let Some(history) = &mut self.runtime.history {
            if !self.runtime.memory.reserve(&mut history.states) {
                return Err(EvaluationFailure::Unsupported(Unsupported {
                    message: crate::memory::INCOMPLETE.to_owned(),
                }));
            }
            history.states.push(crate::evaluate::HistoryState {
                action,
                parent,
                level,
                values: state.values.clone(),
            });
        }
        Ok(())
    }

    fn empty_session(&self) -> Self {
        Self {
            program: Rc::clone(&self.program),
            table: InternTable::new(),
            printed: Vec::new(),
            definition_values: HashMap::new(),
            runtime: Box::new(RuntimeState::new()),
            source: self.source,
            has_next: self.has_next,
            successor_policy: self.successor_policy,
        }
    }

    fn subscript_warnings(&self) -> Result<Vec<String>, EvaluationFailure> {
        let SpecificationSource::Formula {
            specification_definition,
        } = self.source
        else {
            return Ok(Vec::new());
        };
        let parts = extract_specification_parts(&self.program, specification_definition)?;
        let Some(subscript) = parts.subscript else {
            return Ok(Vec::new());
        };
        let mut included = vec![false; self.program.variables.len()];
        if !mark_subscript(&self.program, subscript, &mut included, 0) {
            return Ok(Vec::new());
        }
        let mut warnings = Vec::new();
        for (name, present) in self.program.variables.iter().zip(included) {
            if !present {
                warnings.push(format!(
                    "The subscript of the next-state relation specified by the specification\n\
                     does not seem to contain the state variable {name}"
                ));
            }
        }
        Ok(warnings)
    }

    /// Declared specification variable names in lexicographical order, matching [`State::values`].
    #[must_use]
    pub fn variables(&self) -> &[String] {
        &self.program.variables
    }

    /// Whether the configuration or `SPECIFICATION` formula defines a next-state action.
    #[must_use]
    pub fn has_next(&self) -> bool {
        self.has_next
    }

    /// Generates every initial state in TLC's enumeration order without deduplicating.
    ///
    /// # Errors
    ///
    /// Gives [`EvaluationFailure::Tlc`] when computing initial states fails in TLC, or
    /// [`EvaluationFailure::Unsupported`] when an unsupported TLA+ feature is reached.
    pub fn initial_states(&mut self) -> Result<Vec<State>, EvaluationFailure> {
        let mut output = Vec::new();
        self.generate_initial(&mut output)?;
        Ok(output)
    }

    fn generate_initial(&mut self, output: &mut dyn Candidates) -> Result<(), EvaluationFailure> {
        let mut partial = vec![None; self.program.variables.len()];
        match &self.source {
            SpecificationSource::Assumptions => return Ok(()),
            SpecificationSource::Explicit {
                initial_definition, ..
            } => {
                let definition = *initial_definition;
                self.explicit_initial_states(definition, &mut partial, output)?;
            }
            SpecificationSource::Formula {
                specification_definition,
            } => {
                let parts = extract_specification_parts(&self.program, *specification_definition)?;
                let Some(((first_node, first_environment), rest_items)) =
                    parts.initial_predicates.split_first()
                else {
                    return Err(EvaluationFailure::Tlc(vec![
                        "Error: The configuration file did not specify the initial state predicate."
                            .to_owned(),
                    ]));
                };
                let mut rest = None;
                for (node, environment) in rest_items.iter().rev() {
                    push_item(
                        &mut rest,
                        ActionItem::Predicate {
                            node,
                            environment: environment.clone(),
                        },
                    );
                }
                let mut evaluator = Evaluator::new(
                    &self.program,
                    &mut self.table,
                    &mut self.printed,
                    &mut self.definition_values,
                    &mut self.runtime,
                );
                evaluator.state_guards = parts.guards;
                let mut initial_state = InitialState {
                    partial: &mut partial,
                    output,
                };
                run_initial(
                    &mut evaluator,
                    first_node,
                    first_environment.clone(),
                    rest,
                    &mut initial_state,
                )
                .map_err(|error| failure_from_evaluation_error(&error))?;
            }
        }
        Ok(())
    }

    /// Generates every successor state from `state` in TLC's enumeration order without
    /// deduplicating.
    ///
    /// # Errors
    ///
    /// Gives [`EvaluationFailure::Tlc`] when no next-state action is defined or evaluation fails
    /// in TLC, or [`EvaluationFailure::Unsupported`] when an unsupported TLA+ feature is reached.
    pub fn next_states(&mut self, state: &State) -> Result<Vec<State>, EvaluationFailure> {
        let mut output = Vec::new();
        let mut next = vec![None; self.program.variables.len()];
        self.generate_next(state.values(), &mut next, &mut output)?;
        Ok(output)
    }

    fn generate_next(
        &mut self,
        values: &[Value],
        next: &mut [Option<Value>],
        output: &mut dyn Candidates,
    ) -> Result<(), EvaluationFailure> {
        let current = StateFrame::Full(values);
        match &self.source {
            SpecificationSource::Assumptions => return Ok(()),
            SpecificationSource::Explicit {
                next_definition: None,
                ..
            } => {
                return Err(EvaluationFailure::Tlc(vec![
                    "Error: No next state actions defined to generate successor states from."
                        .to_owned(),
                ]));
            }
            SpecificationSource::Explicit {
                next_definition: Some(next_definition),
                ..
            } => {
                let definition = *next_definition;
                self.explicit_next_states(definition, current, next, output)?;
            }
            SpecificationSource::Formula {
                specification_definition,
            } => {
                let parts = extract_specification_parts(&self.program, *specification_definition)?;
                let Some((action_node, action_environment)) = parts.next_action else {
                    return Err(EvaluationFailure::Tlc(vec![
                        "Error: No next state actions defined to generate successor states from."
                            .to_owned(),
                    ]));
                };
                let mut evaluator = Evaluator::new(
                    &self.program,
                    &mut self.table,
                    &mut self.printed,
                    &mut self.definition_values,
                    &mut self.runtime,
                );
                evaluator.state_guards = parts.guards;
                let incoming = evaluator
                    .simulation_trace()
                    .then(|| IncomingAction::branch(&self.program, action_node, None, Vec::new()))
                    .flatten();
                evaluator
                    .enter_action(incoming.as_deref())
                    .map_err(|error| failure_from_evaluation_error(&error))?;
                let mut action_state = ActionState {
                    visit: None,
                    current,
                    next,
                    scope: &[],
                    mode: ActionMode::Next(self.successor_policy),
                    incoming,
                    capture: !self.program.action_sources.is_empty(),
                    choice: output.action_choice(),
                    output,
                };
                run_action(
                    &mut evaluator,
                    action_node,
                    action_environment,
                    None,
                    &mut action_state,
                )
                .map_err(|error| successor_failure(&self.program, None, &error))?;
            }
        }
        Ok(())
    }

    /// Evaluates the zero-argument operator or symbol `operator_name` in `state`.
    ///
    /// # Errors
    ///
    /// Gives [`EvaluationFailure::Tlc`] when `operator_name` is missing, takes arguments, or fails
    /// during evaluation, or [`EvaluationFailure::Unsupported`] when an unsupported feature is
    /// reached.
    pub fn evaluate_in_state(
        &mut self,
        operator_name: &str,
        state: &State,
    ) -> Result<Value, EvaluationFailure> {
        self.evaluate_operator(operator_name, States::full_current(state.values()))
    }

    /// Evaluates the zero-argument operator or symbol `operator_name` over the transition from
    /// `current` to `next`.
    ///
    /// # Errors
    ///
    /// Gives [`EvaluationFailure::Tlc`] when `operator_name` is missing, takes arguments, or fails
    /// during evaluation, or [`EvaluationFailure::Unsupported`] when an unsupported feature is
    /// reached.
    pub fn evaluate_in_transition(
        &mut self,
        operator_name: &str,
        current: &State,
        next: &State,
    ) -> Result<Value, EvaluationFailure> {
        self.evaluate_operator(
            operator_name,
            States::full_transition(current.values(), next.values()),
        )
    }

    /// Takes the lines printed by `Print` and `PrintT` since the previous call.
    pub fn take_printed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.printed)
    }

    fn evaluate_at_level(
        &mut self,
        name: &str,
        source: &State,
        target: &State,
        level: usize,
    ) -> Result<Value, EvaluationFailure> {
        let previous = self.runtime.level;
        self.runtime.level = level;
        let result = self.evaluate_in_transition(name, source, target);
        self.runtime.level = previous;
        result
    }

    fn evaluate_operator(
        &mut self,
        operator_name: &str,
        states: States<'_>,
    ) -> Result<Value, EvaluationFailure> {
        let symbol = self.program.root_symbols.get(operator_name).copied();
        let mut evaluator = Evaluator::new(
            &self.program,
            &mut self.table,
            &mut self.printed,
            &mut self.definition_values,
            &mut self.runtime,
        );
        let result = match symbol {
            Some(RootSymbol::Definition(index) | RootSymbol::Function(index)) => {
                let (resolved, _) = self.program.resolve_definition_index(index);
                if !self.program.definitions[resolved].parameters.is_empty() {
                    return Err(EvaluationFailure::Tlc(vec![format!(
                        "Error: TLC requires operator {operator_name} not to take any argument."
                    )]));
                }
                evaluator.call_definition(resolved, &[], &Environment::empty(), None, states)
            }
            Some(RootSymbol::Constant(index)) => {
                if self.program.constants[index].arity != 0 {
                    return Err(EvaluationFailure::Tlc(vec![format!(
                        "Error: TLC requires operator {operator_name} not to take any argument."
                    )]));
                }
                evaluator.constant(index, states)
            }
            Some(RootSymbol::Variable(index)) => states
                .current
                .lookup(index)
                .cloned()
                .ok_or_else(|| {
                    EvaluationError::evaluation(format!(
                        "In evaluation, the identifier {operator_name} is either undefined or not an operator."
                    ))
                }),
            None => Err(EvaluationError::evaluation(format!(
                "The identifier {operator_name} is not defined in the specification."
            ))),
        };
        result.map_err(|error| failure_from_evaluation_error(&error))
    }

    fn explicit_initial_states(
        &mut self,
        definition: usize,
        partial: &mut [Option<Value>],
        output: &mut dyn Candidates,
    ) -> Result<(), EvaluationFailure> {
        let mut evaluator = Evaluator::new(
            &self.program,
            &mut self.table,
            &mut self.printed,
            &mut self.definition_values,
            &mut self.runtime,
        );
        let mut initial_state = InitialState { partial, output };
        match &self.program.definitions[definition].body {
            DefinitionBody::Expression(body) => {
                run_initial(
                    &mut evaluator,
                    body,
                    Environment::empty(),
                    None,
                    &mut initial_state,
                )
                .map_err(|error| failure_from_evaluation_error(&error))?;
            }
            DefinitionBody::BuiltIn(built_in) => {
                run_initial_built_in_root(&mut evaluator, *built_in, None, &mut initial_state)
                    .map_err(|error| failure_from_evaluation_error(&error))?;
            }
            DefinitionBody::ConstantValue(Value::Boolean(holds)) => {
                if *holds {
                    step_initial(&mut evaluator, None, &mut initial_state)
                        .map_err(|error| failure_from_evaluation_error(&error))?;
                }
            }
            DefinitionBody::OperatorTable(table) => {
                match table
                    .apply(&[])
                    .map_err(|error| failure_from_evaluation_error(&error))?
                {
                    Value::Boolean(holds) => {
                        if holds {
                            step_initial(&mut evaluator, None, &mut initial_state)
                                .map_err(|error| failure_from_evaluation_error(&error))?;
                        }
                    }
                    _ => {
                        return Err(EvaluationFailure::Tlc(vec![
                            "Error: The init state relation is not a boolean expression."
                                .to_owned(),
                        ]));
                    }
                }
            }
            DefinitionBody::ConstantValue(_) | DefinitionBody::Function { .. } => {
                return Err(EvaluationFailure::Tlc(vec![
                    "Error: The init state relation is not a boolean expression.".to_owned(),
                ]));
            }
            DefinitionBody::Unsupported(message) => {
                return Err(EvaluationFailure::Unsupported(Unsupported {
                    message: message.clone(),
                }));
            }
        }
        Ok(())
    }

    fn explicit_next_states(
        &mut self,
        definition: usize,
        current: StateFrame<'_>,
        next: &mut [Option<Value>],
        output: &mut dyn Candidates,
    ) -> Result<(), EvaluationFailure> {
        let mut evaluator = Evaluator::new(
            &self.program,
            &mut self.table,
            &mut self.printed,
            &mut self.definition_values,
            &mut self.runtime,
        );
        let mut action_state = ActionState {
            visit: None,
            current,
            next,
            scope: &[],
            mode: ActionMode::Next(self.successor_policy),
            capture: !self.program.action_sources.is_empty(),
            choice: output.action_choice(),
            incoming: self
                .program
                .action_sources
                .contains_key(&definition)
                .then(|| {
                    Rc::new(IncomingAction::Named {
                        definition,
                        arguments: Vec::new(),
                    })
                }),
            output,
        };
        evaluator
            .enter_action(action_state.incoming.as_deref())
            .map_err(|error| failure_from_evaluation_error(&error))?;
        match &self.program.definitions[definition].body {
            DefinitionBody::Expression(body) => {
                run_action(
                    &mut evaluator,
                    body,
                    Environment::empty(),
                    None,
                    &mut action_state,
                )
                .map_err(|error| successor_failure(&self.program, Some(definition), &error))?;
            }
            DefinitionBody::BuiltIn(built_in) => {
                run_action_built_in_root(&mut evaluator, *built_in, None, &mut action_state)
                    .map_err(|error| successor_failure(&self.program, Some(definition), &error))?;
            }
            DefinitionBody::ConstantValue(Value::Boolean(holds)) => {
                if *holds {
                    step_action(&mut evaluator, None, &mut action_state).map_err(|error| {
                        successor_failure(&self.program, Some(definition), &error)
                    })?;
                }
            }
            DefinitionBody::OperatorTable(table) => {
                match table
                    .apply(&[])
                    .map_err(|error| successor_failure(&self.program, Some(definition), &error))?
                {
                    Value::Boolean(holds) => {
                        if holds {
                            step_action(&mut evaluator, None, &mut action_state).map_err(
                                |error| successor_failure(&self.program, Some(definition), &error),
                            )?;
                        }
                    }
                    _ => {
                        return Err(EvaluationFailure::Tlc(vec![
                            "Error: The next state relation is not a boolean expression."
                                .to_owned(),
                        ]));
                    }
                }
            }
            DefinitionBody::ConstantValue(_) | DefinitionBody::Function { .. } => {
                return Err(EvaluationFailure::Tlc(vec![
                    "Error: The next state relation is not a boolean expression.".to_owned(),
                ]));
            }
            DefinitionBody::Unsupported(message) => {
                return Err(EvaluationFailure::Unsupported(Unsupported {
                    message: message.clone(),
                }));
            }
        }
        Ok(())
    }
}

fn validate_substitutions(
    specification: &Specification,
    program: &Program,
    table: &mut InternTable,
    polynomial: crate::FingerprintPolynomial,
) -> Result<(), EvaluationFailure> {
    let mut printed = Vec::new();
    let mut definitions = HashMap::new();
    let mut runtime = Box::new(RuntimeState::new());
    runtime.polynomial = polynomial;
    let mut evaluator =
        Evaluator::new(program, table, &mut printed, &mut definitions, &mut runtime);
    for constant in &program.constants {
        if constant.assignment.is_none() && constant.override_definition.is_none() {
            return Err(EvaluationFailure::Configuration(format!(
                "The constant parameter {} is not assigned a value by the configuration file.",
                constant.name
            )));
        }
    }
    for (index, constant) in program.constants.iter().enumerate() {
        let Some(target) = constant.override_definition else {
            continue;
        };
        if constant.arity != 0 {
            continue;
        }
        let (resolved, _) = program.resolve_definition_index(target);
        let definition = &program.definitions[resolved];
        let message = || {
            format!(
                "The configuration file substitutes constant {} with non-constant {}",
                constant.name, definition.name
            )
        };
        if specification
            .operator_level(&definition.name)
            .is_some_and(|level| level > 0)
        {
            return Err(EvaluationFailure::Configuration(message()));
        }
        if !definition.constant
            && let Err(error) = evaluator.constant(index, States::empty())
            && matches!(
                error.kind,
                ErrorKind::MissingState | ErrorKind::UnavailableRegister
            )
        {
            return Err(EvaluationFailure::Configuration(format!(
                "{} - specifically: {error}",
                message()
            )));
        }
    }
    Ok(())
}

fn resolve_specification_source(
    program: &Program,
    configuration: &Config,
) -> Result<(SpecificationSource, bool), EvaluationFailure> {
    for (kind, name) in [
        ("name", &configuration.specification),
        ("initial predicate", &configuration.init),
        ("next state action", &configuration.next),
    ] {
        if let Some(name) = name
            && program.theorem_names.contains(name)
        {
            return Err(EvaluationFailure::Configuration(format!(
                "The {kind} {name} specified in the configuration file\nis not defined in the specification."
            )));
        }
    }
    if configuration.specification.is_some()
        && (configuration.init.is_some() || configuration.next.is_some())
    {
        return Err(EvaluationFailure::Tlc(vec![
            "Error: The configuration file cannot specify both INIT/NEXT and SPECIFICATION fields."
                .to_owned(),
        ]));
    }
    if let Some(specification_name) = &configuration.specification {
        let Some(resolved) = resolve_configuration_definition(program, specification_name) else {
            return Err(EvaluationFailure::Tlc(vec![
                format!("Error: The name {specification_name} specified in the configuration file"),
                "is not defined in the specification.".to_owned(),
            ]));
        };
        if !program.definitions[resolved].parameters.is_empty() {
            return Err(EvaluationFailure::Tlc(vec![format!(
                "Error: TLC requires specification formula not to take any argument, but one was given: {specification_name}"
            )]));
        }
        let parts = extract_specification_parts(program, resolved)?;
        if parts.initial_predicates.is_empty() {
            if program.variables.is_empty()
                && configuration.properties.is_empty()
                && configuration.invariants.is_empty()
            {
                return Ok((SpecificationSource::Assumptions, false));
            }
            return Err(EvaluationFailure::Tlc(vec![
                "Error: The configuration file did not specify the initial state predicate."
                    .to_owned(),
            ]));
        }
        let has_next = parts.next_action.is_some();
        return Ok((
            SpecificationSource::Formula {
                specification_definition: resolved,
            },
            has_next,
        ));
    }
    if program.variables.is_empty()
        && configuration.init.is_none()
        && configuration.next.is_none()
        && configuration.invariants.is_empty()
        && configuration.properties.is_empty()
    {
        return Ok((SpecificationSource::Assumptions, false));
    }
    resolve_explicit_source(program, configuration)
}

fn resolve_explicit_source(
    program: &Program,
    configuration: &Config,
) -> Result<(SpecificationSource, bool), EvaluationFailure> {
    let Some(initial_name) = &configuration.init else {
        return Err(EvaluationFailure::Tlc(vec![
            "Error: The configuration file did not specify the initial state predicate.".to_owned(),
        ]));
    };
    let Some(initial_definition) = resolve_configuration_definition(program, initial_name) else {
        return Err(EvaluationFailure::Tlc(vec![
            format!(
                "Error: The initial predicate {initial_name} specified in the configuration file"
            ),
            "is not defined in the specification.".to_owned(),
        ]));
    };
    if !program.definitions[initial_definition]
        .parameters
        .is_empty()
    {
        return Err(EvaluationFailure::Tlc(vec![format!(
            "Error: TLC requires initial predicate not to take any argument, but one was given: {initial_name}"
        )]));
    }
    let next_definition = match &configuration.next {
        Some(next_name) => {
            let Some(resolved) = resolve_configuration_definition(program, next_name) else {
                return Err(EvaluationFailure::Tlc(vec![
                    format!(
                        "Error: The next state action {next_name} specified in the configuration file"
                    ),
                    "is not defined in the specification.".to_owned(),
                ]));
            };
            if !program.definitions[resolved].parameters.is_empty() {
                return Err(EvaluationFailure::Tlc(vec![format!(
                    "Error: TLC requires next state action not to take any argument, but one was given: {next_name}"
                )]));
            }
            Some(resolved)
        }
        None => None,
    };
    let has_next = next_definition.is_some();
    Ok((
        SpecificationSource::Explicit {
            initial_definition,
            next_definition,
        },
        has_next,
    ))
}

fn failure_from_evaluation_error(error: &EvaluationError) -> EvaluationFailure {
    if error.kind == ErrorKind::Unsupported {
        return EvaluationFailure::Unsupported(Unsupported {
            message: error.message().to_owned(),
        });
    }
    let mut lines: Vec<String> = error.message().lines().map(str::to_owned).collect();
    match lines.first_mut() {
        Some(first) if first.starts_with("Error: ") => {}
        Some(first) => *first = format!("Error: {first}"),
        None => lines.push("Error: ".to_owned()),
    }
    if error.kind == ErrorKind::FailedAssert {
        EvaluationFailure::FailedAssert(lines)
    } else {
        EvaluationFailure::Tlc(lines)
    }
}

fn resolve_configuration_definition(program: &Program, name: &str) -> Option<usize> {
    match program.root_symbols.get(name).copied() {
        Some(RootSymbol::Definition(index) | RootSymbol::Function(index)) => {
            Some(program.resolve_definition_index(index).0)
        }
        Some(RootSymbol::Constant(index)) => program.constants[index]
            .override_definition
            .map(|target| program.resolve_definition_index(target).0),
        Some(RootSymbol::Variable(_)) | None => None,
    }
}

struct SpecificationParts<'program> {
    guards: Vec<(&'program Node, Environment<'program>)>,
    temporal: Vec<(&'program Node, Environment<'program>)>,
    initial_predicates: Vec<(&'program Node, Environment<'program>)>,
    next_action: Option<(&'program Node, Environment<'program>)>,
    subscript: Option<&'program Node>,
}

#[derive(Clone, Copy)]
struct SpecificationContext<'program, 'environment> {
    arguments: &'program [Argument],
    caller: &'environment Environment<'program>,
    target: &'environment Environment<'program>,
    node: &'program Node,
}

#[derive(Clone, Copy)]
struct NodeCall<'program, 'environment> {
    callee: &'program Callee,
    arguments: &'program [Argument],
    caller: &'environment Environment<'program>,
    target: &'environment Environment<'program>,
}

struct NodeDefinition<'program, 'environment> {
    index: usize,
    arguments: &'program [Argument],
    caller: &'environment Environment<'program>,
    substitutions: Option<Rc<SubstitutionFrame<'program>>>,
}

fn extract_specification_parts(
    program: &Program,
    specification_definition: usize,
) -> Result<SpecificationParts<'_>, EvaluationFailure> {
    let mut parts = SpecificationParts {
        guards: Vec::new(),
        temporal: Vec::new(),
        initial_predicates: Vec::new(),
        next_action: None,
        subscript: None,
    };
    let (resolved, _) = program.resolve_definition_index(specification_definition);
    match &program.definitions[resolved].body {
        DefinitionBody::Expression(body) => {
            split_specification_node(program, body, Environment::empty(), &mut parts, 0)
                .map_err(|error| failure_from_evaluation_error(&error))?;
        }
        DefinitionBody::Unsupported(message) => {
            return Err(EvaluationFailure::Unsupported(Unsupported {
                message: message.clone(),
            }));
        }
        DefinitionBody::BuiltIn(_)
        | DefinitionBody::Function { .. }
        | DefinitionBody::ConstantValue(_)
        | DefinitionBody::OperatorTable(_) => {}
    }
    Ok(parts)
}

fn split_specification_node<'program>(
    program: &'program Program,
    node: &'program Node,
    environment: Environment<'program>,
    parts: &mut SpecificationParts<'program>,
    depth: usize,
) -> Result<(), EvaluationError> {
    if depth >= EXPANSION_LIMIT {
        parts.initial_predicates.push((node, environment));
        return Ok(());
    }
    match &node.kind {
        NodeKind::And(left, right) => {
            split_specification_node(program, left, environment.clone(), parts, depth)?;
            split_specification_node(program, right, environment, parts, depth)?;
        }
        NodeKind::ConjunctionList(items) => {
            for item in items {
                split_specification_node(program, item, environment.clone(), parts, depth)?;
            }
        }
        NodeKind::Let { definitions, body } => {
            let inner = Evaluator::let_environment(definitions, &environment);
            split_specification_node(program, body, inner, parts, depth + 1)?;
        }
        NodeKind::Always(inner) => {
            if let Some((action, subscript, action_environment)) =
                unwrap_box_square(program, inner, environment.clone(), 0)
            {
                if parts.next_action.is_some() {
                    return Err(EvaluationError::unsupported(
                        "Multiple next-state conjuncts".to_owned(),
                    ));
                }
                parts.next_action = Some((action, action_environment));
                parts.subscript = Some(subscript);
            } else if !contains_temporal_split(program, inner, &environment, 0) {
                parts.guards.push((inner, environment));
            } else {
                parts.temporal.push((node, environment));
            }
        }
        NodeKind::Fairness { .. } | NodeKind::Eventually(_) | NodeKind::LeadsTo(..) => {
            parts.temporal.push((node, environment));
        }
        NodeKind::Call {
            callee: Callee::BuiltIn(BuiltIn::Not | BuiltIn::Equivalent),
            ..
        }
        | NodeKind::Quantified { .. }
        | NodeKind::If { .. }
        | NodeKind::Case { .. }
        | NodeKind::Or(..)
        | NodeKind::Implies(..)
        | NodeKind::DisjunctionList(_)
            if contains_temporal_split(program, node, &environment, 0) =>
        {
            parts.temporal.push((node, environment));
        }
        _ if contains_temporal_split(program, node, &environment, 0) => {
            expand_specification_node(program, node, environment, parts, depth)?;
        }
        _ => {
            parts.initial_predicates.push((node, environment));
        }
    }
    Ok(())
}

fn expand_specification_node<'program>(
    program: &'program Program,
    node: &'program Node,
    environment: Environment<'program>,
    parts: &mut SpecificationParts<'program>,
    depth: usize,
) -> Result<(), EvaluationError> {
    match &node.kind {
        NodeKind::Local(local_depth) => {
            let found = Rc::clone(frame(&environment, *local_depth)?);
            expand_specification_binding(
                program,
                &found.binding,
                SpecificationContext {
                    arguments: &[],
                    caller: &environment,
                    target: &environment,
                    node,
                },
                parts,
                depth,
            )
        }
        NodeKind::Constant(index) => {
            if let Some(target) = program.constants[*index].override_definition {
                expand_specification_definition(
                    program,
                    NodeDefinition {
                        index: target,
                        arguments: &[],
                        caller: &environment,
                        substitutions: None,
                    },
                    parts,
                    depth + 1,
                )
            } else {
                parts.initial_predicates.push((node, environment));
                Ok(())
            }
        }
        NodeKind::Parameter(identity) => expand_specification_parameter(
            program,
            *identity,
            SpecificationContext {
                arguments: &[],
                caller: &environment,
                target: &environment,
                node,
            },
            parts,
            depth,
        ),
        NodeKind::Instance { steps, target } => {
            let step_environment = Evaluator::enter_instance_steps(program, steps, &environment)?;
            match target {
                InstanceTarget::Call { callee, arguments } => expand_specification_call(
                    program,
                    callee,
                    SpecificationContext {
                        arguments,
                        caller: &environment,
                        target: &step_environment,
                        node,
                    },
                    parts,
                    depth,
                ),
                InstanceTarget::DefinedFunction(index) => expand_specification_definition(
                    program,
                    NodeDefinition {
                        index: *index,
                        arguments: &[],
                        caller: &environment,
                        substitutions: step_environment.substitutions,
                    },
                    parts,
                    depth + 1,
                ),
            }
        }
        NodeKind::Call { callee, arguments } => expand_specification_call(
            program,
            callee,
            SpecificationContext {
                arguments,
                caller: &environment,
                target: &environment,
                node,
            },
            parts,
            depth,
        ),
        _ => {
            parts.initial_predicates.push((node, environment));
            Ok(())
        }
    }
}

fn expand_specification_call<'program>(
    program: &'program Program,
    callee: &'program Callee,
    context: SpecificationContext<'program, '_>,
    parts: &mut SpecificationParts<'program>,
    depth: usize,
) -> Result<(), EvaluationError> {
    match callee {
        Callee::Definition(index) => expand_specification_definition(
            program,
            NodeDefinition {
                index: *index,
                arguments: context.arguments,
                caller: context.caller,
                substitutions: context.target.substitutions.as_ref().map(Rc::clone),
            },
            parts,
            depth + 1,
        ),
        Callee::Constant(index) => {
            if let Some(target) = program.constants[*index].override_definition {
                expand_specification_definition(
                    program,
                    NodeDefinition {
                        index: target,
                        arguments: context.arguments,
                        caller: context.caller,
                        substitutions: None,
                    },
                    parts,
                    depth + 1,
                )
            } else {
                parts
                    .initial_predicates
                    .push((context.node, context.caller.clone()));
                Ok(())
            }
        }
        Callee::Parameter(identity) => {
            expand_specification_parameter(program, *identity, context, parts, depth)
        }
        Callee::Local(local_depth) => {
            let found = Rc::clone(frame(context.target, *local_depth)?);
            expand_specification_binding(program, &found.binding, context, parts, depth)
        }
        Callee::BuiltIn(_) => {
            parts
                .initial_predicates
                .push((context.node, context.caller.clone()));
            Ok(())
        }
    }
}

fn expand_specification_parameter<'program>(
    program: &'program Program,
    identity: usize,
    context: SpecificationContext<'program, '_>,
    parts: &mut SpecificationParts<'program>,
    depth: usize,
) -> Result<(), EvaluationError> {
    if depth >= EXPANSION_LIMIT {
        parts
            .initial_predicates
            .push((context.node, context.caller.clone()));
        return Ok(());
    }
    if let Some(binding) = context.target.substitution(identity).cloned() {
        return expand_specification_binding(program, &binding, context, parts, depth + 1);
    }
    let parameter = &program.parameters[identity];
    match parameter.root_fallback {
        Some(RootFallback::Constant(index)) => {
            if let Some(target) = program.constants[index].override_definition {
                expand_specification_definition(
                    program,
                    NodeDefinition {
                        index: target,
                        arguments: context.arguments,
                        caller: context.caller,
                        substitutions: None,
                    },
                    parts,
                    depth + 1,
                )
            } else {
                parts
                    .initial_predicates
                    .push((context.node, context.caller.clone()));
                Ok(())
            }
        }
        Some(RootFallback::Variable(_)) | None => {
            parts
                .initial_predicates
                .push((context.node, context.caller.clone()));
            Ok(())
        }
    }
}

fn expand_specification_binding<'program>(
    program: &'program Program,
    binding: &Binding<'program>,
    context: SpecificationContext<'program, '_>,
    parts: &mut SpecificationParts<'program>,
    depth: usize,
) -> Result<(), EvaluationError> {
    match binding {
        Binding::Lazy(lazy) if context.arguments.is_empty() => split_specification_node(
            program,
            lazy.node,
            lazy.environment.clone(),
            parts,
            depth + 1,
        ),
        Binding::Operator(closure) => {
            let bound =
                Evaluator::bind_arguments(context.arguments, context.caller, &closure.scope()?)?;
            split_specification_node(program, closure.body, bound, parts, depth + 1)
        }
        Binding::Definition {
            index,
            substitutions,
        } => expand_specification_definition(
            program,
            NodeDefinition {
                index: *index,
                arguments: context.arguments,
                caller: context.caller,
                substitutions: substitutions.as_ref().map(Rc::clone),
            },
            parts,
            depth + 1,
        ),
        Binding::Constant(index) => {
            if let Some(target) = program.constants[*index].override_definition {
                expand_specification_definition(
                    program,
                    NodeDefinition {
                        index: target,
                        arguments: context.arguments,
                        caller: context.caller,
                        substitutions: None,
                    },
                    parts,
                    depth + 1,
                )
            } else {
                parts
                    .initial_predicates
                    .push((context.node, context.caller.clone()));
                Ok(())
            }
        }
        Binding::Parameter {
            identity,
            substitutions,
        } => {
            let target_environment =
                Environment::with_substitutions(substitutions.as_ref().map(Rc::clone));
            expand_specification_parameter(
                program,
                *identity,
                SpecificationContext {
                    arguments: context.arguments,
                    caller: context.caller,
                    target: &target_environment,
                    node: context.node,
                },
                parts,
                depth + 1,
            )
        }
        Binding::SubstitutedOperator(closure) => {
            let step_environment =
                Evaluator::enter_instance_steps(program, closure.steps, &closure.environment)?;
            expand_specification_operator_reference(
                program,
                closure.inner,
                SpecificationContext {
                    arguments: context.arguments,
                    caller: context.caller,
                    target: &step_environment,
                    node: context.node,
                },
                parts,
                depth + 1,
            )
        }
        _ => {
            parts
                .initial_predicates
                .push((context.node, context.caller.clone()));
            Ok(())
        }
    }
}

fn expand_specification_operator_reference<'program>(
    program: &'program Program,
    reference: &'program OperatorReference,
    context: SpecificationContext<'program, '_>,
    parts: &mut SpecificationParts<'program>,
    depth: usize,
) -> Result<(), EvaluationError> {
    if depth >= EXPANSION_LIMIT {
        parts
            .initial_predicates
            .push((context.node, context.caller.clone()));
        return Ok(());
    }
    match reference {
        OperatorReference::Callee(callee) => {
            expand_specification_call(program, callee, context, parts, depth)
        }
        OperatorReference::Lambda(body) => {
            let bound =
                Evaluator::bind_arguments(context.arguments, context.caller, context.target)?;
            split_specification_node(program, body, bound, parts, depth + 1)
        }
        OperatorReference::Substituted { steps, inner, .. } => {
            let step_environment = Evaluator::enter_instance_steps(program, steps, context.target)?;
            expand_specification_operator_reference(
                program,
                inner,
                SpecificationContext {
                    arguments: context.arguments,
                    caller: context.caller,
                    target: &step_environment,
                    node: context.node,
                },
                parts,
                depth + 1,
            )
        }
    }
}

fn expand_specification_definition<'program>(
    program: &'program Program,
    call: NodeDefinition<'program, '_>,
    parts: &mut SpecificationParts<'program>,
    depth: usize,
) -> Result<(), EvaluationError> {
    let (resolved, status) = program.resolve_definition_index(call.index);
    let body_substitutions = match status {
        OverrideStatus::Original => call.substitutions,
        OverrideStatus::Overridden => None,
    };
    let definition = &program.definitions[resolved];
    if definition.parameters.len() != call.arguments.len() {
        return Ok(());
    }
    match &definition.body {
        DefinitionBody::Expression(body) => {
            let target_environment = Environment::with_substitutions(body_substitutions);
            let bound = if call.arguments.is_empty() {
                target_environment
            } else {
                Evaluator::bind_arguments(call.arguments, call.caller, &target_environment)?
            };
            split_specification_node(program, body, bound, parts, depth)
        }
        DefinitionBody::Unsupported(message) => Err(EvaluationError::unsupported(message.clone())),
        DefinitionBody::BuiltIn(_)
        | DefinitionBody::Function { .. }
        | DefinitionBody::ConstantValue(_)
        | DefinitionBody::OperatorTable(_) => Ok(()),
    }
}

fn mark_subscript(program: &Program, node: &Node, included: &mut [bool], depth: usize) -> bool {
    if depth >= EXPANSION_LIMIT {
        return false;
    }
    match &node.kind {
        NodeKind::Variable(index) => {
            included[*index] = true;
            true
        }
        NodeKind::Tuple(items) => items
            .iter()
            .all(|item| mark_subscript(program, item, included, depth + 1)),
        NodeKind::Call {
            callee: Callee::Definition(index),
            arguments,
        } if arguments.is_empty() => {
            let (resolved, _) = program.resolve_definition_index(*index);
            let DefinitionBody::Expression(body) = &program.definitions[resolved].body else {
                return false;
            };
            mark_subscript(program, body, included, depth + 1)
        }
        _ => false,
    }
}

fn unwrap_box_square<'program>(
    program: &'program Program,
    node: &'program Node,
    environment: Environment<'program>,
    depth: usize,
) -> Option<(&'program Node, &'program Node, Environment<'program>)> {
    if depth >= EXPANSION_LIMIT {
        return None;
    }
    match &node.kind {
        NodeKind::Square { action, subscript } => Some((action, subscript, environment)),
        NodeKind::Let { definitions, body } => {
            let inner = Evaluator::let_environment(definitions, &environment);
            unwrap_box_square(program, body, inner, depth + 1)
        }
        NodeKind::Local(local_depth) => {
            let found = frame(&environment, *local_depth).ok()?;
            unwrap_box_square_binding(program, &found.binding, &[], &environment, depth)
        }
        NodeKind::Constant(index) => {
            program.constants[*index]
                .override_definition
                .and_then(|target| {
                    unwrap_box_square_definition(
                        program,
                        NodeDefinition {
                            index: target,
                            arguments: &[],
                            caller: &environment,
                            substitutions: None,
                        },
                        depth,
                    )
                })
        }
        NodeKind::Parameter(identity) => {
            unwrap_box_square_parameter(program, *identity, &[], &environment, &environment, depth)
        }
        NodeKind::Instance { steps, target } => {
            let step_environment =
                Evaluator::enter_instance_steps(program, steps, &environment).ok()?;
            match target {
                InstanceTarget::Call { callee, arguments } => unwrap_box_square_call(
                    program,
                    NodeCall {
                        callee,
                        arguments,
                        caller: &environment,
                        target: &step_environment,
                    },
                    depth,
                ),
                InstanceTarget::DefinedFunction(index) => unwrap_box_square_definition(
                    program,
                    NodeDefinition {
                        index: *index,
                        arguments: &[],
                        caller: &environment,
                        substitutions: step_environment.substitutions,
                    },
                    depth,
                ),
            }
        }
        NodeKind::Call { callee, arguments } => unwrap_box_square_call(
            program,
            NodeCall {
                callee,
                arguments,
                caller: &environment,
                target: &environment,
            },
            depth,
        ),
        _ => None,
    }
}

fn unwrap_box_square_call<'program>(
    program: &'program Program,
    call: NodeCall<'program, '_>,
    depth: usize,
) -> Option<(&'program Node, &'program Node, Environment<'program>)> {
    match call.callee {
        Callee::Definition(index) => unwrap_box_square_definition(
            program,
            NodeDefinition {
                index: *index,
                arguments: call.arguments,
                caller: call.caller,
                substitutions: call.target.substitutions.as_ref().map(Rc::clone),
            },
            depth,
        ),
        Callee::Constant(index) => {
            program.constants[*index]
                .override_definition
                .and_then(|target| {
                    unwrap_box_square_definition(
                        program,
                        NodeDefinition {
                            index: target,
                            arguments: call.arguments,
                            caller: call.caller,
                            substitutions: None,
                        },
                        depth,
                    )
                })
        }
        Callee::Parameter(identity) => unwrap_box_square_parameter(
            program,
            *identity,
            call.arguments,
            call.caller,
            call.target,
            depth,
        ),
        Callee::Local(local_depth) => {
            let found = frame(call.target, *local_depth).ok()?;
            unwrap_box_square_binding(program, &found.binding, call.arguments, call.caller, depth)
        }
        Callee::BuiltIn(_) => None,
    }
}

fn unwrap_box_square_parameter<'program>(
    program: &'program Program,
    identity: usize,
    arguments: &'program [Argument],
    caller: &Environment<'program>,
    target: &Environment<'program>,
    depth: usize,
) -> Option<(&'program Node, &'program Node, Environment<'program>)> {
    if depth >= EXPANSION_LIMIT {
        return None;
    }
    if let Some(binding) = target.substitution(identity).cloned() {
        return unwrap_box_square_binding(program, &binding, arguments, caller, depth + 1);
    }
    let parameter = &program.parameters[identity];
    match parameter.root_fallback {
        Some(RootFallback::Constant(index)) => program.constants[index]
            .override_definition
            .and_then(|override_index| {
                unwrap_box_square_definition(
                    program,
                    NodeDefinition {
                        index: override_index,
                        arguments,
                        caller,
                        substitutions: None,
                    },
                    depth,
                )
            }),
        Some(RootFallback::Variable(_)) | None => None,
    }
}

fn unwrap_box_square_binding<'program>(
    program: &'program Program,
    binding: &Binding<'program>,
    arguments: &'program [Argument],
    caller: &Environment<'program>,
    depth: usize,
) -> Option<(&'program Node, &'program Node, Environment<'program>)> {
    if depth >= EXPANSION_LIMIT {
        return None;
    }
    match binding {
        Binding::Lazy(lazy) if arguments.is_empty() => {
            unwrap_box_square(program, lazy.node, lazy.environment.clone(), depth + 1)
        }
        Binding::Operator(closure) => {
            let bound =
                Evaluator::bind_arguments(arguments, caller, &closure.scope().ok()?).ok()?;
            unwrap_box_square(program, closure.body, bound, depth + 1)
        }
        Binding::Definition {
            index,
            substitutions,
        } => unwrap_box_square_definition(
            program,
            NodeDefinition {
                index: *index,
                arguments,
                caller,
                substitutions: substitutions.as_ref().map(Rc::clone),
            },
            depth,
        ),
        Binding::Constant(index) => {
            program.constants[*index]
                .override_definition
                .and_then(|target| {
                    unwrap_box_square_definition(
                        program,
                        NodeDefinition {
                            index: target,
                            arguments,
                            caller,
                            substitutions: None,
                        },
                        depth,
                    )
                })
        }
        Binding::Parameter {
            identity,
            substitutions,
        } => {
            let target_environment =
                Environment::with_substitutions(substitutions.as_ref().map(Rc::clone));
            unwrap_box_square_parameter(
                program,
                *identity,
                arguments,
                caller,
                &target_environment,
                depth + 1,
            )
        }
        Binding::SubstitutedOperator(closure) => {
            let step_environment =
                Evaluator::enter_instance_steps(program, closure.steps, &closure.environment)
                    .ok()?;
            unwrap_box_square_operator_reference(
                program,
                closure.inner,
                arguments,
                caller,
                &step_environment,
                depth + 1,
            )
        }
        _ => None,
    }
}

fn unwrap_box_square_operator_reference<'program>(
    program: &'program Program,
    reference: &'program OperatorReference,
    arguments: &'program [Argument],
    caller: &Environment<'program>,
    target: &Environment<'program>,
    depth: usize,
) -> Option<(&'program Node, &'program Node, Environment<'program>)> {
    if depth >= EXPANSION_LIMIT {
        return None;
    }
    match reference {
        OperatorReference::Callee(target_callee) => unwrap_box_square_call(
            program,
            NodeCall {
                callee: target_callee,
                arguments,
                caller,
                target,
            },
            depth,
        ),
        OperatorReference::Lambda(body) => {
            let bound = Evaluator::bind_arguments(arguments, caller, target).ok()?;
            unwrap_box_square(program, body, bound, depth + 1)
        }
        OperatorReference::Substituted { steps, inner, .. } => {
            let step_environment = Evaluator::enter_instance_steps(program, steps, target).ok()?;
            unwrap_box_square_operator_reference(
                program,
                inner,
                arguments,
                caller,
                &step_environment,
                depth + 1,
            )
        }
    }
}

fn unwrap_box_square_definition<'program>(
    program: &'program Program,
    call: NodeDefinition<'program, '_>,
    depth: usize,
) -> Option<(&'program Node, &'program Node, Environment<'program>)> {
    let (resolved, status) = program.resolve_definition_index(call.index);
    let body_substitutions = match status {
        OverrideStatus::Original => call.substitutions,
        OverrideStatus::Overridden => None,
    };
    let definition = &program.definitions[resolved];
    if definition.parameters.len() != call.arguments.len() {
        return None;
    }
    match &definition.body {
        DefinitionBody::Expression(body) => {
            let target_environment = Environment::with_substitutions(body_substitutions);
            let bound = if call.arguments.is_empty() {
                target_environment
            } else {
                Evaluator::bind_arguments(call.arguments, call.caller, &target_environment).ok()?
            };
            unwrap_box_square(program, body, bound, depth + 1)
        }
        _ => None,
    }
}

fn contains_temporal_split<'program>(
    program: &'program Program,
    node: &'program Node,
    environment: &Environment<'program>,
    depth: usize,
) -> bool {
    TemporalClassification { active: Vec::new() }.contains_temporal_split(
        program,
        node,
        environment,
        depth,
    )
}

struct TemporalClassification<'program> {
    active: Vec<(&'program Node, &'program [Argument])>,
}

impl<'program> TemporalClassification<'program> {
    fn contains_temporal_split(
        &mut self,
        program: &'program Program,
        node: &'program Node,
        environment: &Environment<'program>,
        depth: usize,
    ) -> bool {
        if depth >= EXPANSION_LIMIT {
            return false;
        }
        match &node.kind {
            NodeKind::Always(_)
            | NodeKind::Square { .. }
            | NodeKind::Fairness { .. }
            | NodeKind::Eventually(_)
            | NodeKind::LeadsTo(..) => true,
            NodeKind::If {
                condition,
                then,
                otherwise,
            } => [condition, then, otherwise]
                .iter()
                .any(|child| self.contains_temporal_split(program, child, environment, depth + 1)),
            NodeKind::Case { arms, other } => {
                arms.iter().any(|(guard, branch)| {
                    self.contains_temporal_split(program, guard, environment, depth + 1)
                        || self.contains_temporal_split(program, branch, environment, depth + 1)
                }) || other.as_ref().is_some_and(|item| {
                    self.contains_temporal_split(program, item, environment, depth + 1)
                })
            }
            NodeKind::And(left, right)
            | NodeKind::Or(left, right)
            | NodeKind::Implies(left, right) => {
                self.contains_temporal_split(program, left, environment, depth)
                    || self.contains_temporal_split(program, right, environment, depth)
            }
            NodeKind::Quantified { body, .. } => {
                self.contains_temporal_split(program, body, environment, depth + 1)
            }
            NodeKind::Call {
                callee: Callee::BuiltIn(BuiltIn::Not | BuiltIn::Equivalent),
                arguments,
            } => arguments.iter().any(|argument| match argument {
                Argument::Value(value) => {
                    self.contains_temporal_split(program, value, environment, depth + 1)
                }
                Argument::Operator(_) => false,
            }),
            NodeKind::ConjunctionList(items) | NodeKind::DisjunctionList(items) => items
                .iter()
                .any(|item| self.contains_temporal_split(program, item, environment, depth)),
            NodeKind::Let { definitions, body } => {
                let inner = Evaluator::let_environment(definitions, environment);
                self.contains_temporal_split(program, body, &inner, depth + 1)
            }
            NodeKind::Local(local_depth) => {
                let Ok(found) = frame(environment, *local_depth) else {
                    return false;
                };
                self.binding_contains_temporal(program, &found.binding, &[], environment, depth)
            }
            NodeKind::Constant(index) => {
                program.constants[*index]
                    .override_definition
                    .is_some_and(|target| {
                        self.definition_contains_temporal(
                            program,
                            NodeDefinition {
                                index: target,
                                arguments: &[],
                                caller: environment,
                                substitutions: None,
                            },
                            depth + 1,
                        )
                    })
            }
            NodeKind::Parameter(identity) => self.parameter_contains_temporal(
                program,
                *identity,
                &[],
                environment,
                environment,
                depth,
            ),
            NodeKind::Instance { steps, target } => {
                self.instance_contains_temporal(program, steps, target, environment, depth)
            }
            NodeKind::Call { callee, arguments } => self.call_contains_temporal(
                program,
                NodeCall {
                    callee,
                    arguments,
                    caller: environment,
                    target: environment,
                },
                depth,
            ),
            _ => false,
        }
    }

    fn instance_contains_temporal(
        &mut self,
        program: &'program Program,
        steps: &'program [crate::program::InstanceStep],
        target: &'program InstanceTarget,
        environment: &Environment<'program>,
        depth: usize,
    ) -> bool {
        let Ok(step_environment) = Evaluator::enter_instance_steps(program, steps, environment)
        else {
            return false;
        };
        match target {
            InstanceTarget::Call { callee, arguments } => self.call_contains_temporal(
                program,
                NodeCall {
                    callee,
                    arguments,
                    caller: environment,
                    target: &step_environment,
                },
                depth,
            ),
            InstanceTarget::DefinedFunction(index) => self.definition_contains_temporal(
                program,
                NodeDefinition {
                    index: *index,
                    arguments: &[],
                    caller: environment,
                    substitutions: step_environment.substitutions,
                },
                depth + 1,
            ),
        }
    }

    fn call_contains_temporal(
        &mut self,
        program: &'program Program,
        call: NodeCall<'program, '_>,
        depth: usize,
    ) -> bool {
        match call.callee {
            Callee::Definition(index) => self.definition_contains_temporal(
                program,
                NodeDefinition {
                    index: *index,
                    arguments: call.arguments,
                    caller: call.caller,
                    substitutions: call.target.substitutions.as_ref().map(Rc::clone),
                },
                depth + 1,
            ),
            Callee::Constant(index) => {
                program.constants[*index]
                    .override_definition
                    .is_some_and(|target| {
                        self.definition_contains_temporal(
                            program,
                            NodeDefinition {
                                index: target,
                                arguments: call.arguments,
                                caller: call.caller,
                                substitutions: None,
                            },
                            depth + 1,
                        )
                    })
            }
            Callee::Parameter(identity) => self.parameter_contains_temporal(
                program,
                *identity,
                call.arguments,
                call.caller,
                call.target,
                depth,
            ),
            Callee::Local(local_depth) => {
                let Ok(found) = frame(call.target, *local_depth) else {
                    return false;
                };
                self.binding_contains_temporal(
                    program,
                    &found.binding,
                    call.arguments,
                    call.caller,
                    depth,
                )
            }
            Callee::BuiltIn(_) => false,
        }
    }

    fn parameter_contains_temporal(
        &mut self,
        program: &'program Program,
        identity: usize,
        arguments: &'program [Argument],
        caller: &Environment<'program>,
        target: &Environment<'program>,
        depth: usize,
    ) -> bool {
        if depth >= EXPANSION_LIMIT {
            return false;
        }
        if let Some(binding) = target.substitution(identity).cloned() {
            return self.binding_contains_temporal(program, &binding, arguments, caller, depth + 1);
        }
        let parameter = &program.parameters[identity];
        match parameter.root_fallback {
            Some(RootFallback::Constant(index)) => program.constants[index]
                .override_definition
                .is_some_and(|override_index| {
                    self.definition_contains_temporal(
                        program,
                        NodeDefinition {
                            index: override_index,
                            arguments,
                            caller,
                            substitutions: None,
                        },
                        depth + 1,
                    )
                }),
            Some(RootFallback::Variable(_)) | None => false,
        }
    }

    fn binding_contains_temporal(
        &mut self,
        program: &'program Program,
        binding: &Binding<'program>,
        arguments: &'program [Argument],
        caller: &Environment<'program>,
        depth: usize,
    ) -> bool {
        if depth >= EXPANSION_LIMIT {
            return false;
        }
        match binding {
            Binding::Lazy(lazy) if arguments.is_empty() => {
                self.contains_temporal_split(program, lazy.node, &lazy.environment, depth + 1)
            }
            Binding::Operator(closure) => {
                let Ok(bound) = closure
                    .scope()
                    .and_then(|scope| Evaluator::bind_arguments(arguments, caller, &scope))
                else {
                    return false;
                };
                self.body_contains_temporal(program, closure.body, arguments, &bound, depth + 1)
            }
            Binding::Definition {
                index,
                substitutions,
            } => self.definition_contains_temporal(
                program,
                NodeDefinition {
                    index: *index,
                    arguments,
                    caller,
                    substitutions: substitutions.as_ref().map(Rc::clone),
                },
                depth + 1,
            ),
            Binding::Constant(index) => {
                program.constants[*index]
                    .override_definition
                    .is_some_and(|target| {
                        self.definition_contains_temporal(
                            program,
                            NodeDefinition {
                                index: target,
                                arguments,
                                caller,
                                substitutions: None,
                            },
                            depth + 1,
                        )
                    })
            }
            Binding::Parameter {
                identity,
                substitutions,
            } => {
                let target_environment =
                    Environment::with_substitutions(substitutions.as_ref().map(Rc::clone));
                self.parameter_contains_temporal(
                    program,
                    *identity,
                    arguments,
                    caller,
                    &target_environment,
                    depth + 1,
                )
            }
            Binding::SubstitutedOperator(closure) => {
                let Ok(step_environment) =
                    Evaluator::enter_instance_steps(program, closure.steps, &closure.environment)
                else {
                    return false;
                };
                self.operator_reference_contains_temporal(
                    program,
                    closure.inner,
                    arguments,
                    caller,
                    &step_environment,
                    depth + 1,
                )
            }
            _ => false,
        }
    }

    fn operator_reference_contains_temporal(
        &mut self,
        program: &'program Program,
        reference: &'program OperatorReference,
        arguments: &'program [Argument],
        caller: &Environment<'program>,
        target: &Environment<'program>,
        depth: usize,
    ) -> bool {
        if depth >= EXPANSION_LIMIT {
            return false;
        }
        match reference {
            OperatorReference::Callee(target_callee) => self.call_contains_temporal(
                program,
                NodeCall {
                    callee: target_callee,
                    arguments,
                    caller,
                    target,
                },
                depth,
            ),
            OperatorReference::Lambda(body) => {
                let Ok(bound) = Evaluator::bind_arguments(arguments, caller, target) else {
                    return false;
                };
                self.contains_temporal_split(program, body, &bound, depth + 1)
            }
            OperatorReference::Substituted { steps, inner, .. } => {
                let Ok(step_environment) = Evaluator::enter_instance_steps(program, steps, target)
                else {
                    return false;
                };
                self.operator_reference_contains_temporal(
                    program,
                    inner,
                    arguments,
                    caller,
                    &step_environment,
                    depth + 1,
                )
            }
        }
    }

    fn body_contains_temporal(
        &mut self,
        program: &'program Program,
        body: &'program Node,
        arguments: &'program [Argument],
        bound: &Environment<'program>,
        depth: usize,
    ) -> bool {
        if self.active.iter().any(|(previous, actual)| {
            std::ptr::eq(*previous, body) && std::ptr::eq(*actual, arguments)
        }) {
            return false;
        }
        self.active.push((body, arguments));
        let temporal = self.contains_temporal_split(program, body, bound, depth);
        self.active.pop();
        temporal
    }

    fn definition_contains_temporal(
        &mut self,
        program: &'program Program,
        call: NodeDefinition<'program, '_>,
        depth: usize,
    ) -> bool {
        let (resolved, status) = program.resolve_definition_index(call.index);
        let body_substitutions = match status {
            OverrideStatus::Original => call.substitutions,
            OverrideStatus::Overridden => None,
        };
        let definition = &program.definitions[resolved];
        if definition.parameters.len() != call.arguments.len() {
            return false;
        }
        match &definition.body {
            DefinitionBody::Expression(body) => {
                let target_environment = Environment::with_substitutions(body_substitutions);
                let Ok(bound) = (if call.arguments.is_empty() {
                    Ok(target_environment)
                } else {
                    Evaluator::bind_arguments(call.arguments, call.caller, &target_environment)
                }) else {
                    return false;
                };
                self.body_contains_temporal(program, body, call.arguments, &bound, depth)
            }
            _ => false,
        }
    }
}

type ActionList<'program> = Option<Rc<ActionEntry<'program>>>;

struct ActionEntry<'program> {
    item: ActionItem<'program>,
    rest: ActionList<'program>,
}

impl Drop for ActionEntry<'_> {
    fn drop(&mut self) {
        let mut remaining = self.rest.take();
        while let Some(entry) = remaining {
            let Ok(mut owned) = Rc::try_unwrap(entry) else {
                break;
            };
            remaining = owned.rest.take();
        }
    }
}

enum ActionItem<'program> {
    Choices(Box<Choices<'program>>),
    Predicate {
        node: &'program Node,
        environment: Environment<'program>,
    },
    Unchanged {
        node: &'program Node,
        environment: Environment<'program>,
    },
    Changed {
        node: &'program Node,
        environment: Environment<'program>,
    },
}

fn push_item<'program>(list: &mut ActionList<'program>, item: ActionItem<'program>) {
    *list = Some(Rc::new(ActionEntry {
        item,
        rest: list.take(),
    }));
}

#[derive(Clone, Copy)]
enum PrimeContext<'scope> {
    Unprimed(&'scope [Rc<()>]),
    Primed(&'scope [Rc<()>]),
}

/// How to process predicates left after assigning all successor variables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SuccessorPolicy {
    /// Evaluate remaining predicates as Boolean tests, as TLC does by default.
    Evaluate,
    /// Enumerate every satisfying branch, as TLC does with `-nowarning`.
    Enumerate,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActionMode {
    Next(SuccessorPolicy),
    Enabled,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActionControl {
    Continue,
    FoundWitness,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RelationKind {
    Initial,
    Next,
}

impl RelationKind {
    fn computing_phrase(self) -> &'static str {
        match self {
            RelationKind::Initial => "initial states",
            RelationKind::Next => "next states",
        }
    }

    fn not_boolean_message(self) -> &'static str {
        match self {
            RelationKind::Initial => "The init state relation is not a boolean expression.",
            RelationKind::Next => "The next state relation is not a boolean expression.",
        }
    }
}

struct InitialState<'state, 'output> {
    partial: &'state mut [Option<Value>],
    output: &'output mut dyn Candidates,
}

struct ActionState<'program, 'state, 'output> {
    visit: Option<&'output mut composition::Visitor<'program, 'output>>,
    current: StateFrame<'state>,
    next: &'state mut [Option<Value>],
    scope: &'state [Rc<()>],
    mode: ActionMode,
    capture: bool,
    choice: Option<crate::randomization::ActionChoice>,
    incoming: Option<Rc<IncomingAction>>,
    output: &'output mut dyn Candidates,
}

#[derive(Clone, Copy)]
struct ResolveCall<'program, 'environment> {
    callee: &'program Callee,
    arguments: &'program [Argument],
    caller: &'environment Environment<'program>,
    target: &'environment Environment<'program>,
}

struct ResolveDefinition<'program, 'environment> {
    index: usize,
    arguments: &'program [Argument],
    caller: &'environment Environment<'program>,
    substitutions: Option<Rc<SubstitutionFrame<'program>>>,
}

fn resolve_initial_variable<'program>(
    program: &'program Program,
    node: &'program Node,
    environment: &Environment<'program>,
    depth: usize,
) -> Option<usize> {
    if depth >= EXPANSION_LIMIT {
        return None;
    }
    match &node.kind {
        NodeKind::Variable(index) => Some(*index),
        NodeKind::Local(local_depth) => {
            let found = frame(environment, *local_depth).ok()?;
            resolve_initial_binding(program, &found.binding, &[], environment, depth)
        }
        NodeKind::Constant(index) => {
            let target = program.constants[*index].override_definition?;
            resolve_initial_definition(
                program,
                ResolveDefinition {
                    index: target,
                    arguments: &[],
                    caller: environment,
                    substitutions: None,
                },
                depth + 1,
            )
        }
        NodeKind::Parameter(identity) => {
            resolve_initial_parameter(program, *identity, &[], environment, environment, depth)
        }
        NodeKind::Let { definitions, body } => {
            let inner = Evaluator::let_environment(definitions, environment);
            resolve_initial_variable(program, body, &inner, depth + 1)
        }
        NodeKind::Instance { steps, target } => {
            let step_environment =
                Evaluator::enter_instance_steps(program, steps, environment).ok()?;
            match target {
                InstanceTarget::Call { callee, arguments } => resolve_initial_call(
                    program,
                    ResolveCall {
                        callee,
                        arguments,
                        caller: environment,
                        target: &step_environment,
                    },
                    depth,
                ),
                InstanceTarget::DefinedFunction(index) => resolve_initial_definition(
                    program,
                    ResolveDefinition {
                        index: *index,
                        arguments: &[],
                        caller: environment,
                        substitutions: step_environment.substitutions,
                    },
                    depth + 1,
                ),
            }
        }
        NodeKind::Call { callee, arguments } => resolve_initial_call(
            program,
            ResolveCall {
                callee,
                arguments,
                caller: environment,
                target: environment,
            },
            depth,
        ),
        _ => None,
    }
}

fn resolve_initial_call<'program>(
    program: &'program Program,
    call: ResolveCall<'program, '_>,
    depth: usize,
) -> Option<usize> {
    match call.callee {
        Callee::Definition(index) => resolve_initial_definition(
            program,
            ResolveDefinition {
                index: *index,
                arguments: call.arguments,
                caller: call.caller,
                substitutions: call.target.substitutions.as_ref().map(Rc::clone),
            },
            depth + 1,
        ),
        Callee::Constant(index) => {
            let target = program.constants[*index].override_definition?;
            resolve_initial_definition(
                program,
                ResolveDefinition {
                    index: target,
                    arguments: call.arguments,
                    caller: call.caller,
                    substitutions: None,
                },
                depth + 1,
            )
        }
        Callee::Parameter(identity) => resolve_initial_parameter(
            program,
            *identity,
            call.arguments,
            call.caller,
            call.target,
            depth,
        ),
        Callee::Local(local_depth) => {
            let found = frame(call.target, *local_depth).ok()?;
            resolve_initial_binding(program, &found.binding, call.arguments, call.caller, depth)
        }
        Callee::BuiltIn(_) => None,
    }
}

fn resolve_initial_parameter<'program>(
    program: &'program Program,
    identity: usize,
    arguments: &'program [Argument],
    caller: &Environment<'program>,
    target: &Environment<'program>,
    depth: usize,
) -> Option<usize> {
    if depth >= EXPANSION_LIMIT {
        return None;
    }
    if let Some(binding) = target.substitution(identity).cloned() {
        return resolve_initial_binding(program, &binding, arguments, caller, depth + 1);
    }
    let parameter = &program.parameters[identity];
    match parameter.root_fallback {
        Some(RootFallback::Variable(index)) if arguments.is_empty() => Some(index),
        Some(RootFallback::Constant(index)) => {
            let target = program.constants[index].override_definition?;
            resolve_initial_definition(
                program,
                ResolveDefinition {
                    index: target,
                    arguments,
                    caller,
                    substitutions: None,
                },
                depth + 1,
            )
        }
        Some(RootFallback::Variable(_)) | None => None,
    }
}

fn resolve_initial_binding<'program>(
    program: &'program Program,
    binding: &Binding<'program>,
    arguments: &'program [Argument],
    caller: &Environment<'program>,
    depth: usize,
) -> Option<usize> {
    if depth >= EXPANSION_LIMIT {
        return None;
    }
    match binding {
        Binding::Lazy(lazy) if arguments.is_empty() => {
            resolve_initial_variable(program, lazy.node, &lazy.environment, depth + 1)
        }
        Binding::Operator(closure) => {
            let bound =
                Evaluator::bind_arguments(arguments, caller, &closure.scope().ok()?).ok()?;
            resolve_initial_variable(program, closure.body, &bound, depth + 1)
        }
        Binding::Definition {
            index,
            substitutions,
        } => resolve_initial_definition(
            program,
            ResolveDefinition {
                index: *index,
                arguments,
                caller,
                substitutions: substitutions.as_ref().map(Rc::clone),
            },
            depth + 1,
        ),
        Binding::Constant(index) => {
            let target = program.constants[*index].override_definition?;
            resolve_initial_definition(
                program,
                ResolveDefinition {
                    index: target,
                    arguments,
                    caller,
                    substitutions: None,
                },
                depth + 1,
            )
        }
        Binding::Parameter {
            identity,
            substitutions,
        } => {
            let target_environment =
                Environment::with_substitutions(substitutions.as_ref().map(Rc::clone));
            resolve_initial_parameter(
                program,
                *identity,
                arguments,
                caller,
                &target_environment,
                depth + 1,
            )
        }
        Binding::SubstitutedOperator(closure) => {
            let step_environment =
                Evaluator::enter_instance_steps(program, closure.steps, &closure.environment)
                    .ok()?;
            resolve_initial_operator_reference(
                program,
                closure.inner,
                arguments,
                caller,
                &step_environment,
                depth + 1,
            )
        }
        _ => None,
    }
}

fn resolve_initial_operator_reference<'program>(
    program: &'program Program,
    reference: &'program OperatorReference,
    arguments: &'program [Argument],
    caller: &Environment<'program>,
    target: &Environment<'program>,
    depth: usize,
) -> Option<usize> {
    if depth >= EXPANSION_LIMIT {
        return None;
    }
    match reference {
        OperatorReference::Callee(target_callee) => resolve_initial_call(
            program,
            ResolveCall {
                callee: target_callee,
                arguments,
                caller,
                target,
            },
            depth,
        ),
        OperatorReference::Lambda(body) => {
            let bound = Evaluator::bind_arguments(arguments, caller, target).ok()?;
            resolve_initial_variable(program, body, &bound, depth + 1)
        }
        OperatorReference::Substituted { steps, inner, .. } => {
            let step_environment = Evaluator::enter_instance_steps(program, steps, target).ok()?;
            resolve_initial_operator_reference(
                program,
                inner,
                arguments,
                caller,
                &step_environment,
                depth + 1,
            )
        }
    }
}

fn resolve_initial_definition<'program>(
    program: &'program Program,
    call: ResolveDefinition<'program, '_>,
    depth: usize,
) -> Option<usize> {
    let (resolved, status) = program.resolve_definition_index(call.index);
    let body_substitutions = match status {
        OverrideStatus::Original => call.substitutions,
        OverrideStatus::Overridden => None,
    };
    let definition = &program.definitions[resolved];
    if definition.parameters.len() != call.arguments.len() {
        return None;
    }
    let DefinitionBody::Expression(body) = &definition.body else {
        return None;
    };
    let target_environment = Environment::with_substitutions(body_substitutions);
    let bound = if call.arguments.is_empty() {
        target_environment
    } else {
        Evaluator::bind_arguments(call.arguments, call.caller, &target_environment).ok()?
    };
    resolve_initial_variable(program, body, &bound, depth)
}

fn resolve_primed_variable<'program>(
    program: &'program Program,
    node: &'program Node,
    environment: &Environment<'program>,
    prime_context: PrimeContext<'_>,
    depth: usize,
) -> Option<usize> {
    if depth >= EXPANSION_LIMIT {
        return None;
    }
    match &node.kind {
        NodeKind::Prime(inner) => match prime_context {
            PrimeContext::Unprimed(scope) => resolve_primed_variable(
                program,
                inner,
                environment,
                PrimeContext::Primed(scope),
                depth + 1,
            ),
            PrimeContext::Primed(_) => None,
        },
        NodeKind::Variable(index) => match prime_context {
            PrimeContext::Primed(_) => Some(*index),
            PrimeContext::Unprimed(_) => None,
        },
        NodeKind::Local(local_depth) => {
            let found = frame(environment, *local_depth).ok()?;
            resolve_primed_binding(
                program,
                &found.binding,
                &[],
                environment,
                prime_context,
                depth,
            )
        }
        NodeKind::Constant(index) => {
            let target = program.constants[*index].override_definition?;
            resolve_primed_definition(
                program,
                ResolveDefinition {
                    index: target,
                    arguments: &[],
                    caller: environment,
                    substitutions: None,
                },
                prime_context,
                depth + 1,
            )
        }
        NodeKind::Parameter(identity) => resolve_primed_parameter(
            program,
            *identity,
            ResolveCall {
                callee: &Callee::Parameter(*identity),
                arguments: &[],
                caller: environment,
                target: environment,
            },
            prime_context,
            depth,
        ),
        NodeKind::Let { definitions, body } => {
            let inner = Evaluator::let_environment(definitions, environment);
            resolve_primed_variable(program, body, &inner, prime_context, depth + 1)
        }
        NodeKind::Instance { steps, target } => {
            let step_environment =
                Evaluator::enter_instance_steps(program, steps, environment).ok()?;
            match target {
                InstanceTarget::Call { callee, arguments } => resolve_primed_call(
                    program,
                    ResolveCall {
                        callee,
                        arguments,
                        caller: environment,
                        target: &step_environment,
                    },
                    prime_context,
                    depth,
                ),
                InstanceTarget::DefinedFunction(index) => resolve_primed_definition(
                    program,
                    ResolveDefinition {
                        index: *index,
                        arguments: &[],
                        caller: environment,
                        substitutions: step_environment.substitutions,
                    },
                    prime_context,
                    depth + 1,
                ),
            }
        }
        NodeKind::Call { callee, arguments } => resolve_primed_call(
            program,
            ResolveCall {
                callee,
                arguments,
                caller: environment,
                target: environment,
            },
            prime_context,
            depth,
        ),
        _ => None,
    }
}

fn resolve_primed_call<'program>(
    program: &'program Program,
    call: ResolveCall<'program, '_>,
    prime_context: PrimeContext<'_>,
    depth: usize,
) -> Option<usize> {
    match call.callee {
        Callee::Definition(index) => resolve_primed_definition(
            program,
            ResolveDefinition {
                index: *index,
                arguments: call.arguments,
                caller: call.caller,
                substitutions: call.target.substitutions.as_ref().map(Rc::clone),
            },
            prime_context,
            depth + 1,
        ),
        Callee::Constant(index) => {
            let target = program.constants[*index].override_definition?;
            resolve_primed_definition(
                program,
                ResolveDefinition {
                    index: target,
                    arguments: call.arguments,
                    caller: call.caller,
                    substitutions: None,
                },
                prime_context,
                depth + 1,
            )
        }
        Callee::Parameter(identity) => {
            resolve_primed_parameter(program, *identity, call, prime_context, depth)
        }
        Callee::Local(local_depth) => {
            let found = frame(call.target, *local_depth).ok()?;
            resolve_primed_binding(
                program,
                &found.binding,
                call.arguments,
                call.caller,
                prime_context,
                depth,
            )
        }
        Callee::BuiltIn(_) => None,
    }
}

fn resolve_primed_parameter<'program>(
    program: &'program Program,
    identity: usize,
    call: ResolveCall<'program, '_>,
    prime_context: PrimeContext<'_>,
    depth: usize,
) -> Option<usize> {
    if depth >= EXPANSION_LIMIT {
        return None;
    }
    if let PrimeContext::Primed(scope) = prime_context
        && let Some(slot) = call.target.enabled_slot(program, identity, scope)
    {
        return Some(slot);
    }
    if let Some(binding) = call.target.substitution(identity).cloned() {
        return resolve_primed_binding(
            program,
            &binding,
            call.arguments,
            call.caller,
            prime_context,
            depth + 1,
        );
    }
    let parameter = &program.parameters[identity];
    match parameter.root_fallback {
        Some(RootFallback::Variable(index)) if call.arguments.is_empty() => match prime_context {
            PrimeContext::Primed(_) => Some(index),
            PrimeContext::Unprimed(_) => None,
        },
        Some(RootFallback::Constant(index)) => {
            let target = program.constants[index].override_definition?;
            resolve_primed_definition(
                program,
                ResolveDefinition {
                    index: target,
                    arguments: call.arguments,
                    caller: call.caller,
                    substitutions: None,
                },
                prime_context,
                depth + 1,
            )
        }
        Some(RootFallback::Variable(_)) | None => None,
    }
}

fn resolve_primed_binding<'program>(
    program: &'program Program,
    binding: &Binding<'program>,
    arguments: &'program [Argument],
    caller: &Environment<'program>,
    prime_context: PrimeContext<'_>,
    depth: usize,
) -> Option<usize> {
    if depth >= EXPANSION_LIMIT {
        return None;
    }
    match binding {
        Binding::Lazy(lazy) if arguments.is_empty() => resolve_primed_variable(
            program,
            lazy.node,
            &lazy.environment,
            prime_context,
            depth + 1,
        ),
        Binding::Operator(closure) => {
            let bound =
                Evaluator::bind_arguments(arguments, caller, &closure.scope().ok()?).ok()?;
            resolve_primed_variable(program, closure.body, &bound, prime_context, depth + 1)
        }
        Binding::Definition {
            index,
            substitutions,
        } => resolve_primed_definition(
            program,
            ResolveDefinition {
                index: *index,
                arguments,
                caller,
                substitutions: substitutions.as_ref().map(Rc::clone),
            },
            prime_context,
            depth + 1,
        ),
        Binding::Constant(index) => {
            let target = program.constants[*index].override_definition?;
            resolve_primed_definition(
                program,
                ResolveDefinition {
                    index: target,
                    arguments,
                    caller,
                    substitutions: None,
                },
                prime_context,
                depth + 1,
            )
        }
        Binding::Parameter {
            identity,
            substitutions,
        } => {
            let target_environment =
                Environment::with_substitutions(substitutions.as_ref().map(Rc::clone));
            resolve_primed_parameter(
                program,
                *identity,
                ResolveCall {
                    callee: &Callee::Parameter(*identity),
                    arguments,
                    caller,
                    target: &target_environment,
                },
                prime_context,
                depth + 1,
            )
        }
        Binding::SubstitutedOperator(closure) => {
            let step_environment =
                Evaluator::enter_instance_steps(program, closure.steps, &closure.environment)
                    .ok()?;
            resolve_primed_operator_reference(
                program,
                closure.inner,
                ResolveCall {
                    callee: &Callee::Local(0),
                    arguments,
                    caller,
                    target: &step_environment,
                },
                prime_context,
                depth + 1,
            )
        }
        _ => None,
    }
}

fn resolve_primed_operator_reference<'program>(
    program: &'program Program,
    reference: &'program OperatorReference,
    call: ResolveCall<'program, '_>,
    prime_context: PrimeContext<'_>,
    depth: usize,
) -> Option<usize> {
    if depth >= EXPANSION_LIMIT {
        return None;
    }
    match reference {
        OperatorReference::Callee(callee) => resolve_primed_call(
            program,
            ResolveCall {
                callee,
                arguments: call.arguments,
                caller: call.caller,
                target: call.target,
            },
            prime_context,
            depth,
        ),
        OperatorReference::Lambda(body) => {
            let bound = Evaluator::bind_arguments(call.arguments, call.caller, call.target).ok()?;
            resolve_primed_variable(program, body, &bound, prime_context, depth + 1)
        }
        OperatorReference::Substituted { steps, inner, .. } => {
            let step_environment =
                Evaluator::enter_instance_steps(program, steps, call.target).ok()?;
            resolve_primed_operator_reference(
                program,
                inner,
                ResolveCall {
                    callee: call.callee,
                    arguments: call.arguments,
                    caller: call.caller,
                    target: &step_environment,
                },
                prime_context,
                depth + 1,
            )
        }
    }
}

fn resolve_primed_definition<'program>(
    program: &'program Program,
    call: ResolveDefinition<'program, '_>,
    prime_context: PrimeContext<'_>,
    depth: usize,
) -> Option<usize> {
    let (resolved, status) = program.resolve_definition_index(call.index);
    let body_substitutions = match status {
        OverrideStatus::Original => call.substitutions,
        OverrideStatus::Overridden => None,
    };
    let definition = &program.definitions[resolved];
    if definition.parameters.len() != call.arguments.len() {
        return None;
    }
    let DefinitionBody::Expression(body) = &definition.body else {
        return None;
    };
    let target_environment = Environment::with_substitutions(body_substitutions);
    let bound = if call.arguments.is_empty() {
        target_environment
    } else {
        Evaluator::bind_arguments(call.arguments, call.caller, &target_environment).ok()?
    };
    resolve_primed_variable(program, body, &bound, prime_context, depth)
}

fn expected_boolean_error(
    evaluator: &Evaluator<'_, '_>,
    relation: RelationKind,
    value: &Value,
    node: &Node,
) -> Result<EvaluationError, EvaluationError> {
    Ok(EvaluationError::evaluation(format!(
        "In computing {}, TLC expected a boolean expression,\nbut instead found {}.\n{}",
        relation.computing_phrase(),
        shown(value)?,
        evaluator.location(node)
    )))
}

fn evaluate_predicate<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: &Environment<'program>,
    states: States<'_>,
    relation: RelationKind,
) -> Result<ActionControl, EvaluationError> {
    match evaluator.evaluate(node, environment, states)? {
        Value::Boolean(true) => Ok(ActionControl::FoundWitness),
        Value::Boolean(false) => Ok(ActionControl::Continue),
        other => Err(expected_boolean_error(evaluator, relation, &other, node)?),
    }
}

fn satisfies_guards(
    evaluator: &mut Evaluator<'_, '_>,
    values: &[Value],
    relation: RelationKind,
) -> Result<bool, EvaluationError> {
    for index in 0..evaluator.state_guards.len() {
        let (node, environment) = evaluator.state_guards[index].clone();
        let level = evaluator.level();
        if relation == RelationKind::Next {
            evaluator.set_level(level + 1);
        }
        let result = evaluate_predicate(
            evaluator,
            node,
            &environment,
            States::full_current(values),
            relation,
        );
        evaluator.set_level(level);
        if result? == ActionControl::Continue {
            return Ok(false);
        }
    }
    Ok(true)
}

fn emit_initial(
    evaluator: &mut Evaluator<'_, '_>,
    state: &mut InitialState<'_, '_>,
) -> Result<(), EvaluationError> {
    let values = state
        .partial
        .iter()
        .map(|slot| {
            slot.clone().ok_or_else(|| {
                EvaluationError::evaluation("current state is not a legal state".to_owned())
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if !satisfies_guards(evaluator, &values, RelationKind::Initial)? {
        return Ok(());
    }
    state.output.emit(
        evaluator,
        State {
            values: values.into_boxed_slice(),
            incoming: None,
        },
    )
}

fn step_initial<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    items: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
) -> Result<(), EvaluationError> {
    evaluator.check_deadline()?;
    let Some(entry) = items else {
        return emit_initial(evaluator, state);
    };
    if state.partial.iter().all(Option::is_some) {
        let mut cursor = Some(entry.as_ref());
        while let Some(current_entry) = cursor {
            let states = States::partial_current(state.partial);
            let holds = match &current_entry.item {
                ActionItem::Choices(choices) => {
                    choices.test(evaluator, states, RelationKind::Initial)?
                }
                ActionItem::Predicate { node, environment } => {
                    evaluate_predicate(evaluator, node, environment, states, RelationKind::Initial)?
                }
                ActionItem::Unchanged { node, environment } => {
                    let before = evaluator.evaluate(node, environment, states.unprimed())?;
                    let after = evaluator.evaluate_primed(node, environment, states)?;
                    if before.equals(&after)? {
                        ActionControl::FoundWitness
                    } else {
                        ActionControl::Continue
                    }
                }
                ActionItem::Changed { node, environment } => {
                    let before = evaluator.evaluate(node, environment, states.unprimed())?;
                    let after = evaluator.evaluate_primed(node, environment, states)?;
                    if before.equals(&after)? {
                        ActionControl::Continue
                    } else {
                        ActionControl::FoundWitness
                    }
                }
            };
            if holds == ActionControl::Continue {
                return Ok(());
            }
            cursor = current_entry.rest.as_deref();
        }
        return emit_initial(evaluator, state);
    }
    match &entry.item {
        ActionItem::Choices(_) => universal::drive(
            evaluator,
            universal::unbound(state.partial),
            entry,
            |engine, items| {
                step_initial(engine, items, state)?;
                Ok(ActionControl::Continue)
            },
        )
        .map(|_| ()),
        ActionItem::Predicate { node, environment } => run_initial(
            evaluator,
            node,
            environment.clone(),
            entry.rest.clone(),
            state,
        ),
        ActionItem::Unchanged { node, environment } => {
            let states = States::partial_current(state.partial);
            let before = evaluator.evaluate(node, environment, states.unprimed())?;
            let after = evaluator.evaluate_primed(node, environment, states)?;
            if before.equals(&after)? {
                step_initial(evaluator, entry.rest.clone(), state)
            } else {
                Ok(())
            }
        }
        ActionItem::Changed { node, environment } => {
            let states = States::partial_current(state.partial);
            let before = evaluator.evaluate(node, environment, states.unprimed())?;
            let after = evaluator.evaluate_primed(node, environment, states)?;
            if before.equals(&after)? {
                Ok(())
            } else {
                step_initial(evaluator, entry.rest.clone(), state)
            }
        }
    }
}

fn run_initial<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: Environment<'program>,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
) -> Result<(), EvaluationError> {
    match &node.kind {
        NodeKind::And(left, right) => {
            let mut extended = rest;
            push_item(
                &mut extended,
                ActionItem::Predicate {
                    node: right,
                    environment: environment.clone(),
                },
            );
            run_initial(evaluator, left, environment, extended, state)
        }
        NodeKind::ConjunctionList(items) => {
            let Some((first, tail)) = items.split_first() else {
                return step_initial(evaluator, rest, state);
            };
            let mut extended = rest;
            for item in tail.iter().rev() {
                push_item(
                    &mut extended,
                    ActionItem::Predicate {
                        node: item,
                        environment: environment.clone(),
                    },
                );
            }
            run_initial(evaluator, first, environment, extended, state)
        }
        NodeKind::Or(left, right) => {
            if universal::active(evaluator, state.partial) {
                universal::defer(
                    evaluator,
                    ActionItem::Predicate {
                        node: right,
                        environment: environment.clone(),
                    },
                    &rest,
                )?;
                return run_initial(evaluator, left, environment, rest, state);
            }
            run_initial(evaluator, left, environment.clone(), rest.clone(), state)?;
            run_initial(evaluator, right, environment, rest, state)
        }
        NodeKind::DisjunctionList(items) => {
            if universal::active(evaluator, state.partial) {
                for item in items.iter().rev() {
                    universal::defer(
                        evaluator,
                        ActionItem::Predicate {
                            node: item,
                            environment: environment.clone(),
                        },
                        &rest,
                    )?;
                }
                return Ok(());
            }
            for item in items {
                run_initial(evaluator, item, environment.clone(), rest.clone(), state)?;
            }
            Ok(())
        }
        NodeKind::Implies(..) | NodeKind::If { .. } | NodeKind::Case { .. } => {
            run_initial_conditional(evaluator, node, environment, rest, state)
        }
        NodeKind::Let { definitions, body } => {
            let inner = Evaluator::let_environment(definitions, &environment);
            run_initial(evaluator, body, inner, rest, state)
        }
        NodeKind::Quantified {
            junction,
            bounds,
            body,
        } => run_initial_quantified(
            evaluator,
            *junction,
            bounds,
            body,
            &environment,
            rest,
            state,
        ),
        _ => run_initial_leaf(evaluator, node, &environment, rest, state),
    }
}

fn run_initial_leaf<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: &Environment<'program>,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
) -> Result<(), EvaluationError> {
    match &node.kind {
        NodeKind::Call { callee, arguments } => run_initial_call(
            evaluator,
            callee,
            InitialContext {
                arguments,
                caller: environment,
                target: environment,
                node,
            },
            rest,
            state,
        ),
        NodeKind::Instance { steps, target } => run_initial_instance(
            evaluator,
            steps,
            target,
            InitialContext {
                arguments: &[],
                caller: environment,
                target: environment,
                node,
            },
            rest,
            state,
        ),
        NodeKind::Local(depth) => {
            run_initial_local(evaluator, *depth, environment, node, rest, state)
        }
        NodeKind::Constant(index) => {
            if let Some(target) = evaluator.program().constants[*index].override_definition {
                run_initial_definition(
                    evaluator,
                    InitialDefinitionCall {
                        index: target,
                        arguments: &[],
                        caller: environment,
                        substitutions: None,
                        node,
                    },
                    rest,
                    state,
                )
            } else {
                evaluate_initial_boolean(evaluator, node, environment, rest, state)
            }
        }
        NodeKind::Parameter(identity) => run_initial_parameter(
            evaluator,
            *identity,
            InitialContext {
                arguments: &[],
                caller: environment,
                target: environment,
                node,
            },
            rest,
            state,
            0,
        ),
        NodeKind::Literal(Value::Boolean(holds)) => {
            if *holds {
                step_initial(evaluator, rest, state)
            } else {
                Ok(())
            }
        }
        NodeKind::Number { .. }
        | NodeKind::Literal(_)
        | NodeKind::SetOf(_)
        | NodeKind::Tuple(_)
        | NodeKind::Record(_)
        | NodeKind::Records(_)
        | NodeKind::Function { .. }
        | NodeKind::Functions(..)
        | NodeKind::Image { .. }
        | NodeKind::Filter { .. }
        | NodeKind::Product(_)
        | NodeKind::Except { .. } => {
            Err(evaluator.located(RelationKind::Initial.not_boolean_message(), node))
        }
        NodeKind::Apply {
            function,
            arguments,
        } => {
            let states = States::partial_current(state.partial);
            if let Some(relation) =
                evaluator.relation_application(function, arguments, environment, states)?
            {
                relation.expand(evaluator, |engine, body, scope| {
                    run_initial(engine, body, scope, rest, state)
                })
            } else {
                evaluate_initial_boolean(evaluator, node, environment, rest, state)
            }
        }
        _ => evaluate_initial_boolean(evaluator, node, environment, rest, state),
    }
}

fn run_initial_instance<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    steps: &'program [crate::program::InstanceStep],
    target: &'program InstanceTarget,
    context: InitialContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
) -> Result<(), EvaluationError> {
    let step_environment =
        Evaluator::enter_instance_steps(evaluator.program(), steps, context.caller)?;
    match target {
        InstanceTarget::Call { callee, arguments } => run_initial_call(
            evaluator,
            callee,
            InitialContext {
                arguments,
                caller: context.caller,
                target: &step_environment,
                node: context.node,
            },
            rest,
            state,
        ),
        InstanceTarget::DefinedFunction(index) => {
            let (resolved, resolution) = evaluator.program().resolve_definition_index(*index);
            if matches!(
                evaluator.program().definitions[resolved].body,
                DefinitionBody::Function { .. }
            ) {
                evaluate_initial_boolean(evaluator, context.node, context.caller, rest, state)
            } else {
                let body_substitutions = match resolution {
                    OverrideStatus::Original => step_environment.substitutions,
                    OverrideStatus::Overridden => None,
                };
                run_initial_definition(
                    evaluator,
                    InitialDefinitionCall {
                        index: resolved,
                        arguments: &[],
                        caller: context.caller,
                        substitutions: body_substitutions,
                        node: context.node,
                    },
                    rest,
                    state,
                )
            }
        }
    }
}

fn evaluate_initial_boolean<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: &Environment<'program>,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
) -> Result<(), EvaluationError> {
    let states = States::partial_current(state.partial);
    if evaluate_predicate(evaluator, node, environment, states, RelationKind::Initial)?
        == ActionControl::FoundWitness
    {
        step_initial(evaluator, rest, state)
    } else {
        Ok(())
    }
}

fn run_initial_conditional<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: Environment<'program>,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
) -> Result<(), EvaluationError> {
    let states = States::partial_current(state.partial);
    match &node.kind {
        NodeKind::Implies(left, right) => match evaluator.boolean(left, &environment, states)? {
            Err(value) => Err(evaluator.connective("P => Q", "P", &value, node)),
            Ok(false) => step_initial(evaluator, rest, state),
            Ok(true) => run_initial(evaluator, right, environment, rest, state),
        },
        NodeKind::If {
            condition,
            then,
            otherwise,
        } => match evaluator.boolean(condition, &environment, states)? {
            Err(value) => Err(evaluator.located(
                &format!(
                    "A non-boolean expression ({}) was used as the condition of an IF.",
                    kind_string(&value)
                ),
                node,
            )),
            Ok(true) => run_initial(evaluator, then, environment, rest, state),
            Ok(false) => run_initial(evaluator, otherwise, environment, rest, state),
        },
        NodeKind::Case { arms, other } => {
            for (condition, body) in arms {
                match evaluator.boolean(condition, &environment, states)? {
                    Err(found) => {
                        return Err(EvaluationError::evaluation(format!(
                            "A non-boolean expression ({}) was used as a condition of a CASE. {}",
                            kind_string(&found),
                            evaluator.location(condition)
                        )));
                    }
                    Ok(true) => return run_initial(evaluator, body, environment, rest, state),
                    Ok(false) => {}
                }
            }
            match other {
                Some(fallback) => run_initial(evaluator, fallback, environment, rest, state),
                None => Err(evaluator.located(
                    "Attempted to evaluate a CASE with no conditions true.",
                    node,
                )),
            }
        }
        _ => evaluate_initial_boolean(evaluator, node, &environment, rest, state),
    }
}

fn run_initial_quantified<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    junction: Junction,
    bounds: &'program [BoundNode],
    body: &'program Node,
    environment: &Environment<'program>,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
) -> Result<(), EvaluationError> {
    let slots = evaluator.slots(bounds, environment, States::partial_current(state.partial))?;
    match junction {
        Junction::Disjunction if !universal::active(evaluator, state.partial) => {
            for choice in Evaluator::choices(&slots) {
                let bound = Evaluator::bind_choice(&slots, &choice, environment)?;
                run_initial(evaluator, body, bound, rest.clone(), state)?;
            }
            Ok(())
        }
        _ => {
            if junction == Junction::Disjunction && !Evaluator::has_choices(&slots) {
                return Ok(());
            }
            let items = Choices::schedule(evaluator, junction, slots, body, environment, rest)?;
            step_initial(evaluator, items, state)
        }
    }
}

#[derive(Clone, Copy)]
struct InitialContext<'program, 'environment> {
    arguments: &'program [Argument],
    caller: &'environment Environment<'program>,
    target: &'environment Environment<'program>,
    node: &'program Node,
}

struct InitialDefinitionCall<'program, 'environment> {
    index: usize,
    arguments: &'program [Argument],
    caller: &'environment Environment<'program>,
    substitutions: Option<Rc<SubstitutionFrame<'program>>>,
    node: &'program Node,
}

fn run_initial_call<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    callee: &'program Callee,
    context: InitialContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
) -> Result<(), EvaluationError> {
    match callee {
        Callee::BuiltIn(built_in) => run_initial_built_in(
            evaluator,
            *built_in,
            context.arguments,
            context.caller,
            context.node,
            rest,
            state,
        ),
        Callee::Definition(index) => run_initial_definition(
            evaluator,
            InitialDefinitionCall {
                index: *index,
                arguments: context.arguments,
                caller: context.caller,
                substitutions: context.target.substitutions.as_ref().map(Rc::clone),
                node: context.node,
            },
            rest,
            state,
        ),
        Callee::Constant(index) => {
            if let Some(target) = evaluator.program().constants[*index].override_definition {
                run_initial_definition(
                    evaluator,
                    InitialDefinitionCall {
                        index: target,
                        arguments: context.arguments,
                        caller: context.caller,
                        substitutions: None,
                        node: context.node,
                    },
                    rest,
                    state,
                )
            } else {
                evaluate_initial_boolean(evaluator, context.node, context.caller, rest, state)
            }
        }
        Callee::Parameter(identity) => {
            run_initial_parameter(evaluator, *identity, context, rest, state, 0)
        }
        Callee::Local(depth) => {
            let found = Rc::clone(frame(context.target, *depth)?);
            run_initial_binding(evaluator, &found.binding, context, rest, state, 0)
        }
    }
}

fn run_initial_parameter<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    identity: usize,
    context: InitialContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
    depth: usize,
) -> Result<(), EvaluationError> {
    if depth >= EXPANSION_LIMIT {
        return evaluate_initial_boolean(evaluator, context.node, context.caller, rest, state);
    }
    if let Some(binding) = context.target.substitution(identity).cloned() {
        return run_initial_binding(evaluator, &binding, context, rest, state, depth + 1);
    }
    let parameter = &evaluator.program().parameters[identity];
    match parameter.root_fallback {
        Some(RootFallback::Constant(index)) => {
            if let Some(target) = evaluator.program().constants[index].override_definition {
                run_initial_definition(
                    evaluator,
                    InitialDefinitionCall {
                        index: target,
                        arguments: context.arguments,
                        caller: context.caller,
                        substitutions: None,
                        node: context.node,
                    },
                    rest,
                    state,
                )
            } else {
                evaluate_initial_boolean(evaluator, context.node, context.caller, rest, state)
            }
        }
        Some(RootFallback::Variable(_)) | None => {
            evaluate_initial_boolean(evaluator, context.node, context.caller, rest, state)
        }
    }
}

fn run_initial_binding<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    binding: &Binding<'program>,
    context: InitialContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
    depth: usize,
) -> Result<(), EvaluationError> {
    match binding {
        Binding::Lazy(lazy) if context.arguments.is_empty() => {
            run_initial(evaluator, lazy.node, lazy.environment.clone(), rest, state)
        }
        Binding::Operator(closure) => {
            let bound =
                Evaluator::bind_arguments(context.arguments, context.caller, &closure.scope()?)?;
            run_initial(evaluator, closure.body, bound, rest, state)
        }
        Binding::Definition {
            index,
            substitutions,
        } => run_initial_definition(
            evaluator,
            InitialDefinitionCall {
                index: *index,
                arguments: context.arguments,
                caller: context.caller,
                substitutions: substitutions.as_ref().map(Rc::clone),
                node: context.node,
            },
            rest,
            state,
        ),
        Binding::Constant(index) => {
            if let Some(target) = evaluator.program().constants[*index].override_definition {
                run_initial_definition(
                    evaluator,
                    InitialDefinitionCall {
                        index: target,
                        arguments: context.arguments,
                        caller: context.caller,
                        substitutions: None,
                        node: context.node,
                    },
                    rest,
                    state,
                )
            } else {
                evaluate_initial_boolean(evaluator, context.node, context.caller, rest, state)
            }
        }
        Binding::Parameter {
            identity,
            substitutions,
        } => {
            let target_environment =
                Environment::with_substitutions(substitutions.as_ref().map(Rc::clone));
            run_initial_parameter(
                evaluator,
                *identity,
                InitialContext {
                    arguments: context.arguments,
                    caller: context.caller,
                    target: &target_environment,
                    node: context.node,
                },
                rest,
                state,
                depth + 1,
            )
        }
        Binding::BuiltIn(built_in) => {
            if context.arguments.is_empty() {
                run_initial_built_in_root(evaluator, *built_in, rest, state)
            } else {
                run_initial_built_in(
                    evaluator,
                    *built_in,
                    context.arguments,
                    context.caller,
                    context.node,
                    rest,
                    state,
                )
            }
        }
        Binding::SubstitutedOperator(_)
        | Binding::Projected(_)
        | Binding::Value(_)
        | Binding::Function { .. }
        | Binding::Lazy(_)
        | Binding::Instance { .. } => {
            run_initial_other_binding(evaluator, binding, context, rest, state, depth)
        }
    }
}

fn run_initial_other_binding<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    binding: &Binding<'program>,
    context: InitialContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
    depth: usize,
) -> Result<(), EvaluationError> {
    match binding {
        Binding::SubstitutedOperator(closure) => {
            let step_environment = Evaluator::enter_instance_steps(
                evaluator.program(),
                closure.steps,
                &closure.environment,
            )?;
            run_initial_operator_reference(
                evaluator,
                closure.inner,
                InitialContext {
                    arguments: context.arguments,
                    caller: context.caller,
                    target: &step_environment,
                    node: context.node,
                },
                rest,
                state,
                depth + 1,
            )
        }
        Binding::Value(Value::Boolean(holds)) if context.arguments.is_empty() => {
            if *holds {
                step_initial(evaluator, rest, state)
            } else {
                Ok(())
            }
        }
        Binding::Value(other) if context.arguments.is_empty() => Err(expected_boolean_error(
            evaluator,
            RelationKind::Initial,
            other,
            context.node,
        )?),
        Binding::Function { .. } => {
            evaluate_initial_boolean(evaluator, context.node, context.caller, rest, state)
        }
        _ => {
            if context.arguments.is_empty() {
                evaluate_initial_boolean(evaluator, context.node, context.caller, rest, state)
            } else {
                Err(evaluator.located("Attempted to apply a value as an operator.", context.node))
            }
        }
    }
}

fn run_initial_operator_reference<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    reference: &'program OperatorReference,
    context: InitialContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
    depth: usize,
) -> Result<(), EvaluationError> {
    if depth >= EXPANSION_LIMIT {
        return evaluate_initial_boolean(evaluator, context.node, context.caller, rest, state);
    }
    match reference {
        OperatorReference::Callee(callee) => {
            run_initial_call(evaluator, callee, context, rest, state)
        }
        OperatorReference::Lambda(body) => {
            let bound =
                Evaluator::bind_arguments(context.arguments, context.caller, context.target)?;
            run_initial(evaluator, body, bound, rest, state)
        }
        OperatorReference::Substituted { steps, inner, .. } => {
            let step_environment =
                Evaluator::enter_instance_steps(evaluator.program(), steps, context.target)?;
            run_initial_operator_reference(
                evaluator,
                inner,
                InitialContext {
                    arguments: context.arguments,
                    caller: context.caller,
                    target: &step_environment,
                    node: context.node,
                },
                rest,
                state,
                depth + 1,
            )
        }
    }
}

fn run_initial_definition<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    call: InitialDefinitionCall<'program, '_>,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
) -> Result<(), EvaluationError> {
    let (resolved, status) = evaluator.program().resolve_definition_index(call.index);
    if status == OverrideStatus::Overridden {
        return evaluator.expand_override(resolved, |engine| {
            run_initial_definition(
                engine,
                InitialDefinitionCall {
                    index: resolved,
                    substitutions: None,
                    ..call
                },
                rest,
                state,
            )
        });
    }
    let body_substitutions = call.substitutions;
    match &evaluator.program().definitions[resolved].body {
        DefinitionBody::Expression(body) => {
            let target_environment = Environment::with_substitutions(body_substitutions);
            let bound =
                Evaluator::bind_arguments(call.arguments, call.caller, &target_environment)?;
            run_initial(evaluator, body, bound, rest, state)
        }
        DefinitionBody::BuiltIn(built_in) => run_initial_built_in(
            evaluator,
            *built_in,
            call.arguments,
            call.caller,
            call.node,
            rest,
            state,
        ),
        DefinitionBody::Function { .. }
        | DefinitionBody::ConstantValue(_)
        | DefinitionBody::OperatorTable(_) => {
            evaluate_initial_boolean(evaluator, call.node, call.caller, rest, state)
        }
        DefinitionBody::Unsupported(message) => Err(EvaluationError::unsupported(message.clone())),
    }
}

fn run_initial_local<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    depth: usize,
    environment: &Environment<'program>,
    node: &'program Node,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
) -> Result<(), EvaluationError> {
    let found = Rc::clone(frame(environment, depth)?);
    run_initial_binding(
        evaluator,
        &found.binding,
        InitialContext {
            arguments: &[],
            caller: environment,
            target: environment,
            node,
        },
        rest,
        state,
        0,
    )
}

fn run_initial_built_in_root<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    built_in: BuiltIn,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
) -> Result<(), EvaluationError> {
    match built_in {
        BuiltIn::True => step_initial(evaluator, rest, state),
        BuiltIn::False => Ok(()),
        _ => Err(EvaluationError::evaluation(
            RelationKind::Initial.not_boolean_message().to_owned(),
        )),
    }
}

fn run_initial_built_in<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    built_in: BuiltIn,
    arguments: &'program [Argument],
    environment: &Environment<'program>,
    node: &'program Node,
    rest: ActionList<'program>,
    state: &mut InitialState<'_, '_>,
) -> Result<(), EvaluationError> {
    match (built_in, arguments) {
        (BuiltIn::True, []) => step_initial(evaluator, rest, state),
        (BuiltIn::False, []) => Ok(()),
        (BuiltIn::Equal, [Argument::Value(left), Argument::Value(right)]) => {
            if let Some(index) = resolve_initial_variable(evaluator.program(), left, environment, 0)
                && state.partial[index].is_none()
            {
                let value = evaluator.evaluate(
                    right,
                    environment,
                    States::partial_current(state.partial),
                )?;
                state.partial[index] = Some(value);
                let result = step_initial(evaluator, rest, state);
                state.partial[index] = None;
                return result;
            }
            evaluate_initial_boolean(evaluator, node, environment, rest, state)
        }
        (BuiltIn::In, [Argument::Value(left), Argument::Value(right)]) => {
            if let Some(index) = resolve_initial_variable(evaluator.program(), left, environment, 0)
                && state.partial[index].is_none()
            {
                let set = evaluator.evaluate(
                    right,
                    environment,
                    States::partial_current(state.partial),
                )?;
                if !set.is_enumerable() {
                    return Err(evaluator.located(
                        "In computing initial states, the right side of \\IN is not enumerable.",
                        node,
                    ));
                }
                for element in sets::Domain::new(&set)?.iter() {
                    state.partial[index] = Some(element);
                    let result = step_initial(evaluator, rest.clone(), state);
                    state.partial[index] = None;
                    result?;
                }
                return Ok(());
            }
            evaluate_initial_boolean(evaluator, node, environment, rest, state)
        }
        (BuiltIn::SubsetOf, [Argument::Value(left), Argument::Value(right)]) => {
            if let Some(index) = resolve_initial_variable(evaluator.program(), left, environment, 0)
                && state.partial[index].is_none()
            {
                let set = evaluator.evaluate(
                    right,
                    environment,
                    States::partial_current(state.partial),
                )?;
                let power_set = set.power_set();
                let _ = power_set.size()?;
                let elements = sets::elements(&power_set)?;
                for element in elements {
                    state.partial[index] = Some(element);
                    let result = step_initial(evaluator, rest.clone(), state);
                    state.partial[index] = None;
                    result?;
                }
                return Ok(());
            }
            evaluate_initial_boolean(evaluator, node, environment, rest, state)
        }
        _ => evaluate_initial_boolean(evaluator, node, environment, rest, state),
    }
}

pub(crate) fn is_enabled<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    action: &'program Node,
    environment: &Environment<'program>,
    current: StateFrame<'_>,
) -> Result<bool, EvaluationError> {
    enabled_with_change(evaluator, action, environment, current, None)
}

struct Witness {
    frames: Vec<Rc<()>>,
    values: Vec<Option<Value>>,
}

fn witness_slots(program: &Program, environment: &Environment<'_>) -> Witness {
    let mut frames = Vec::new();
    let mut cursor = environment.substitutions.as_deref();
    while let Some(current) = cursor {
        frames.push(Rc::clone(&current.token));
        cursor = current.parent.as_deref();
    }
    let slots = if frames.is_empty() {
        0
    } else {
        program.parameters.len()
    };
    Witness {
        frames,
        values: vec![None; program.variables.len() + slots],
    }
}

fn enabled_with_change<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    action: &'program Node,
    environment: &Environment<'program>,
    current: StateFrame<'_>,
    subscript: Option<&'program Node>,
) -> Result<bool, EvaluationError> {
    let mut rest = None;
    if let Some(node) = subscript {
        push_item(
            &mut rest,
            ActionItem::Changed {
                node,
                environment: environment.clone(),
            },
        );
    }
    let mut witness = witness_slots(evaluator.program(), environment);
    let mut unused_output = Vec::new();
    let mut state = ActionState {
        visit: None,
        current,
        next: &mut witness.values,
        scope: &witness.frames,
        mode: ActionMode::Enabled,
        capture: false,
        choice: None,
        incoming: None,
        output: &mut unused_output,
    };
    let pending = evaluator.pending.take();
    let control = run_action(evaluator, action, environment.clone(), rest, &mut state);
    evaluator.pending = pending;
    Ok(control? == ActionControl::FoundWitness)
}

fn step_action<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    items: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    let previous = evaluator.deferred_action();
    let result = scoped_step_action(evaluator, items, state);
    evaluator.restore_action(previous);
    result
}

fn scoped_step_action<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    items: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    evaluator.check_deadline()?;
    let Some(entry) = items else {
        if let Some(visit) = &mut state.visit {
            return visit(evaluator, state.next);
        }
        if state.mode == ActionMode::Enabled {
            return Ok(ActionControl::FoundWitness);
        }
        let mut values = Vec::with_capacity(state.next.len());
        let mut missing = Vec::new();
        for (index, slot) in state.next.iter().enumerate() {
            match slot {
                Some(value) => values.push(value.clone()),
                None => missing.push(evaluator.program().variables[index].as_str()),
            }
        }
        return match missing.as_slice() {
            [] => {
                if !satisfies_guards(evaluator, &values, RelationKind::Next)? {
                    return Ok(ActionControl::Continue);
                }
                state.output.emit(
                    evaluator,
                    State {
                        values: values.into_boxed_slice(),
                        incoming: state.incoming.clone(),
                    },
                )?;
                Ok(ActionControl::Continue)
            }
            names => {
                state
                    .output
                    .incomplete(state.next, evaluator.candidate_action());
                let suffix = if names.len() == 1 {
                    "variable is"
                } else {
                    "variables are"
                };
                let mut error = EvaluationError::evaluation(format!(
                    "The following {suffix} not defined: {}.",
                    names.join(", ")
                ));
                error.kind = ErrorKind::IncompleteSuccessor {
                    action: None,
                    multiple: false,
                };
                Err(error)
            }
        };
    };
    match &entry.item {
        ActionItem::Choices(choices)
            if state.mode == ActionMode::Next(SuccessorPolicy::Evaluate)
                && state.next.iter().all(Option::is_some) =>
        {
            let states = States::transition(state.current, state.next, state.scope);
            if choices.test(evaluator, states, RelationKind::Next)? == ActionControl::Continue {
                return Ok(ActionControl::Continue);
            }
            step_action(evaluator, entry.rest.clone(), state)
        }
        ActionItem::Choices(_) => universal::drive(
            evaluator,
            universal::unbound(state.next),
            entry,
            |engine, items| step_action(engine, items, state),
        ),
        ActionItem::Predicate { node, environment }
            if state.mode == ActionMode::Next(SuccessorPolicy::Evaluate)
                && state.next.iter().all(Option::is_some) =>
        {
            evaluate_action_boolean(evaluator, node, environment, entry.rest.clone(), state)
        }
        ActionItem::Predicate { node, environment } => run_action(
            evaluator,
            node,
            environment.clone(),
            entry.rest.clone(),
            state,
        ),
        ActionItem::Unchanged { node, environment } => {
            process_unchanged(evaluator, node, environment, entry.rest.clone(), state, 0)
        }
        ActionItem::Changed { node, environment } => {
            let states = States::transition(state.current, state.next, state.scope);
            let before = evaluator.evaluate(node, environment, states.unprimed())?;
            let after = evaluator.evaluate_primed(node, environment, states)?;
            if before.equals(&after)? {
                Ok(ActionControl::Continue)
            } else {
                step_action(evaluator, entry.rest.clone(), state)
            }
        }
    }
}

struct UnchangedCall<'program, 'environment> {
    index: usize,
    arguments: &'program [Argument],
    caller: &'environment Environment<'program>,
    substitutions: Option<Rc<SubstitutionFrame<'program>>>,
    node: &'program Node,
}

fn process_unchanged_variable<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    index: usize,
    node: &'program Node,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    let expected = state.current.lookup(index).cloned().ok_or_else(|| {
        evaluator.located(
            &format!(
                "In evaluation, the identifier {} is either undefined or not an operator.",
                evaluator.program().variables[index]
            ),
            node,
        )
    })?;
    assign_unchanged(evaluator, index, expected, rest, state)
}

fn assign_unchanged<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    index: usize,
    expected: Value,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    if let Some(existing) = &state.next[index] {
        if !existing.equals(&expected)? {
            return Ok(ActionControl::Continue);
        }
        return step_action(evaluator, rest, state);
    }
    state.next[index] = Some(expected);
    let control = step_action(evaluator, rest, state);
    state.next[index] = None;
    control
}

fn process_unchanged_tuple<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    items: &'program [Node],
    environment: &Environment<'program>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
    depth: usize,
) -> Result<ActionControl, EvaluationError> {
    let Some((first, tail)) = items.split_first() else {
        return step_action(evaluator, rest, state);
    };
    let mut extended = rest;
    for item in tail.iter().rev() {
        push_item(
            &mut extended,
            ActionItem::Unchanged {
                node: item,
                environment: environment.clone(),
            },
        );
    }
    process_unchanged(evaluator, first, environment, extended, state, depth + 1)
}

fn process_unchanged<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: &Environment<'program>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
    depth: usize,
) -> Result<ActionControl, EvaluationError> {
    if depth >= EXPANSION_LIMIT {
        return evaluate_unchanged_expression(evaluator, node, environment, rest, state);
    }
    match &node.kind {
        NodeKind::Variable(index) => {
            process_unchanged_variable(evaluator, *index, node, rest, state)
        }
        NodeKind::Tuple(items) => {
            process_unchanged_tuple(evaluator, items, environment, rest, state, depth)
        }
        NodeKind::Let { definitions, body } => {
            let inner = Evaluator::let_environment(definitions, environment);
            process_unchanged(evaluator, body, &inner, rest, state, depth + 1)
        }
        NodeKind::Local(local_depth) => {
            let found = Rc::clone(frame(environment, *local_depth)?);
            process_unchanged_binding(
                evaluator,
                &found.binding,
                UnchangedContext {
                    arguments: &[],
                    caller: environment,
                    target: environment,
                    node,
                },
                rest,
                state,
                depth,
            )
        }
        NodeKind::Constant(index) => {
            if let Some(target) = evaluator.program().constants[*index].override_definition {
                process_unchanged_definition(
                    evaluator,
                    UnchangedCall {
                        index: target,
                        arguments: &[],
                        caller: environment,
                        substitutions: None,
                        node,
                    },
                    rest,
                    state,
                    depth + 1,
                )
            } else {
                evaluate_unchanged_expression(evaluator, node, environment, rest, state)
            }
        }
        NodeKind::Parameter(identity) => process_unchanged_parameter(
            evaluator,
            *identity,
            UnchangedContext {
                arguments: &[],
                caller: environment,
                target: environment,
                node,
            },
            rest,
            state,
            depth,
        ),
        NodeKind::Instance { steps, target } => process_unchanged_instance(
            evaluator,
            steps,
            target,
            UnchangedContext {
                arguments: &[],
                caller: environment,
                target: environment,
                node,
            },
            rest,
            state,
            depth,
        ),
        NodeKind::Call { callee, arguments } => process_unchanged_call(
            evaluator,
            callee,
            UnchangedContext {
                arguments,
                caller: environment,
                target: environment,
                node,
            },
            rest,
            state,
            depth,
        ),
        _ => evaluate_unchanged_expression(evaluator, node, environment, rest, state),
    }
}

fn process_unchanged_instance<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    steps: &'program [crate::program::InstanceStep],
    target: &'program InstanceTarget,
    context: UnchangedContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
    depth: usize,
) -> Result<ActionControl, EvaluationError> {
    let step_environment =
        Evaluator::enter_instance_steps(evaluator.program(), steps, context.caller)?;
    match target {
        InstanceTarget::Call { callee, arguments } => process_unchanged_call(
            evaluator,
            callee,
            UnchangedContext {
                arguments,
                caller: context.caller,
                target: &step_environment,
                node: context.node,
            },
            rest,
            state,
            depth,
        ),
        InstanceTarget::DefinedFunction(index) => {
            let (resolved, resolution) = evaluator.program().resolve_definition_index(*index);
            if matches!(
                evaluator.program().definitions[resolved].body,
                DefinitionBody::Function { .. }
            ) {
                evaluate_unchanged_expression(evaluator, context.node, context.caller, rest, state)
            } else {
                let body_substitutions = match resolution {
                    OverrideStatus::Original => step_environment.substitutions,
                    OverrideStatus::Overridden => None,
                };
                process_unchanged_definition(
                    evaluator,
                    UnchangedCall {
                        index: resolved,
                        arguments: &[],
                        caller: context.caller,
                        substitutions: body_substitutions,
                        node: context.node,
                    },
                    rest,
                    state,
                    depth + 1,
                )
            }
        }
    }
}

#[derive(Clone, Copy)]
struct UnchangedContext<'program, 'environment> {
    arguments: &'program [Argument],
    caller: &'environment Environment<'program>,
    target: &'environment Environment<'program>,
    node: &'program Node,
}

fn process_unchanged_call<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    callee: &'program Callee,
    context: UnchangedContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
    depth: usize,
) -> Result<ActionControl, EvaluationError> {
    match callee {
        Callee::Definition(index) => process_unchanged_definition(
            evaluator,
            UnchangedCall {
                index: *index,
                arguments: context.arguments,
                caller: context.caller,
                substitutions: context.target.substitutions.as_ref().map(Rc::clone),
                node: context.node,
            },
            rest,
            state,
            depth + 1,
        ),
        Callee::Constant(index) => {
            if let Some(override_index) = evaluator.program().constants[*index].override_definition
            {
                process_unchanged_definition(
                    evaluator,
                    UnchangedCall {
                        index: override_index,
                        arguments: context.arguments,
                        caller: context.caller,
                        substitutions: None,
                        node: context.node,
                    },
                    rest,
                    state,
                    depth + 1,
                )
            } else {
                evaluate_unchanged_expression(evaluator, context.node, context.caller, rest, state)
            }
        }
        Callee::Parameter(identity) => {
            process_unchanged_parameter(evaluator, *identity, context, rest, state, depth)
        }
        Callee::Local(local_depth) => {
            let found = Rc::clone(frame(context.target, *local_depth)?);
            process_unchanged_binding(evaluator, &found.binding, context, rest, state, depth)
        }
        Callee::BuiltIn(_) => {
            evaluate_unchanged_expression(evaluator, context.node, context.caller, rest, state)
        }
    }
}

fn process_unchanged_parameter<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    identity: usize,
    context: UnchangedContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
    depth: usize,
) -> Result<ActionControl, EvaluationError> {
    if depth >= EXPANSION_LIMIT {
        return evaluate_unchanged_expression(evaluator, context.node, context.caller, rest, state);
    }
    let program = evaluator.program();
    let mut slot = context.target.enabled_slot(program, identity, state.scope);
    if slot.is_none()
        && let StateFrame::Successor(_, scope) = state.current
        && context
            .target
            .enabled_slot(program, identity, scope)
            .is_some()
    {
        slot = resolve_primed_parameter(
            program,
            identity,
            ResolveCall {
                callee: &Callee::Parameter(identity),
                arguments: context.arguments,
                caller: context.caller,
                target: context.target,
            },
            PrimeContext::Primed(state.scope),
            depth,
        );
        if slot.is_none() {
            return evaluate_unchanged_expression(
                evaluator,
                context.node,
                context.caller,
                rest,
                state,
            );
        }
    }
    if let Some(index) = slot {
        let expected = evaluator.parameter(
            identity,
            context.target,
            context.node,
            States::transition(state.current, state.next, state.scope).unprimed(),
        )?;
        return assign_unchanged(evaluator, index, expected, rest, state);
    }
    if let Some(binding) = context.target.substitution(identity).cloned() {
        return process_unchanged_binding(evaluator, &binding, context, rest, state, depth + 1);
    }
    let parameter = &evaluator.program().parameters[identity];
    match parameter.root_fallback {
        Some(RootFallback::Variable(index)) if context.arguments.is_empty() => {
            process_unchanged_variable(evaluator, index, context.node, rest, state)
        }
        Some(RootFallback::Constant(index)) => {
            if let Some(override_index) = evaluator.program().constants[index].override_definition {
                process_unchanged_definition(
                    evaluator,
                    UnchangedCall {
                        index: override_index,
                        arguments: context.arguments,
                        caller: context.caller,
                        substitutions: None,
                        node: context.node,
                    },
                    rest,
                    state,
                    depth + 1,
                )
            } else {
                evaluate_unchanged_expression(evaluator, context.node, context.caller, rest, state)
            }
        }
        Some(RootFallback::Variable(_)) | None => {
            evaluate_unchanged_expression(evaluator, context.node, context.caller, rest, state)
        }
    }
}

fn process_unchanged_binding<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    binding: &Binding<'program>,
    context: UnchangedContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
    depth: usize,
) -> Result<ActionControl, EvaluationError> {
    match binding {
        Binding::Lazy(lazy) if context.arguments.is_empty() => process_unchanged(
            evaluator,
            lazy.node,
            &lazy.environment,
            rest,
            state,
            depth + 1,
        ),
        Binding::Operator(closure) => {
            let bound =
                Evaluator::bind_arguments(context.arguments, context.caller, &closure.scope()?)?;
            process_unchanged(evaluator, closure.body, &bound, rest, state, depth + 1)
        }
        Binding::Definition {
            index,
            substitutions,
        } => process_unchanged_definition(
            evaluator,
            UnchangedCall {
                index: *index,
                arguments: context.arguments,
                caller: context.caller,
                substitutions: substitutions.as_ref().map(Rc::clone),
                node: context.node,
            },
            rest,
            state,
            depth + 1,
        ),
        Binding::Constant(index) => {
            if let Some(override_index) = evaluator.program().constants[*index].override_definition
            {
                process_unchanged_definition(
                    evaluator,
                    UnchangedCall {
                        index: override_index,
                        arguments: context.arguments,
                        caller: context.caller,
                        substitutions: None,
                        node: context.node,
                    },
                    rest,
                    state,
                    depth + 1,
                )
            } else {
                evaluate_unchanged_expression(evaluator, context.node, context.caller, rest, state)
            }
        }
        Binding::Parameter {
            identity,
            substitutions,
        } => {
            let target_environment =
                Environment::with_substitutions(substitutions.as_ref().map(Rc::clone));
            process_unchanged_parameter(
                evaluator,
                *identity,
                UnchangedContext {
                    arguments: context.arguments,
                    caller: context.caller,
                    target: &target_environment,
                    node: context.node,
                },
                rest,
                state,
                depth + 1,
            )
        }
        Binding::SubstitutedOperator(closure) => {
            let step_environment = Evaluator::enter_instance_steps(
                evaluator.program(),
                closure.steps,
                &closure.environment,
            )?;
            process_unchanged_operator_reference(
                evaluator,
                closure.inner,
                UnchangedContext {
                    arguments: context.arguments,
                    caller: context.caller,
                    target: &step_environment,
                    node: context.node,
                },
                rest,
                state,
                depth + 1,
            )
        }
        _ => evaluate_unchanged_expression(evaluator, context.node, context.caller, rest, state),
    }
}

fn process_unchanged_operator_reference<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    reference: &'program OperatorReference,
    context: UnchangedContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
    depth: usize,
) -> Result<ActionControl, EvaluationError> {
    if depth >= EXPANSION_LIMIT {
        return evaluate_unchanged_expression(evaluator, context.node, context.caller, rest, state);
    }
    match reference {
        OperatorReference::Callee(callee) => {
            process_unchanged_call(evaluator, callee, context, rest, state, depth)
        }
        OperatorReference::Lambda(body) => {
            let bound =
                Evaluator::bind_arguments(context.arguments, context.caller, context.target)?;
            process_unchanged(evaluator, body, &bound, rest, state, depth + 1)
        }
        OperatorReference::Substituted { steps, inner, .. } => {
            let step_environment =
                Evaluator::enter_instance_steps(evaluator.program(), steps, context.target)?;
            process_unchanged_operator_reference(
                evaluator,
                inner,
                UnchangedContext {
                    arguments: context.arguments,
                    caller: context.caller,
                    target: &step_environment,
                    node: context.node,
                },
                rest,
                state,
                depth + 1,
            )
        }
    }
}

fn process_unchanged_definition<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    call: UnchangedCall<'program, '_>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
    depth: usize,
) -> Result<ActionControl, EvaluationError> {
    let (resolved, status) = evaluator.program().resolve_definition_index(call.index);
    let body_substitutions = match status {
        OverrideStatus::Original => call.substitutions,
        OverrideStatus::Overridden => None,
    };
    let definition = &evaluator.program().definitions[resolved];
    if definition.parameters.len() != call.arguments.len() {
        return evaluate_unchanged_expression(evaluator, call.node, call.caller, rest, state);
    }
    match &definition.body {
        DefinitionBody::Expression(body) => {
            let target_environment = Environment::with_substitutions(body_substitutions);
            let bound =
                Evaluator::bind_arguments(call.arguments, call.caller, &target_environment)?;
            process_unchanged(evaluator, body, &bound, rest, state, depth)
        }
        DefinitionBody::Unsupported(message) => Err(EvaluationError::unsupported(message.clone())),
        DefinitionBody::BuiltIn(_)
        | DefinitionBody::Function { .. }
        | DefinitionBody::ConstantValue(_)
        | DefinitionBody::OperatorTable(_) => {
            evaluate_unchanged_expression(evaluator, call.node, call.caller, rest, state)
        }
    }
}

fn evaluate_unchanged_expression<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: &Environment<'program>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    let states = States::transition(state.current, state.next, state.scope);
    let before = evaluator.evaluate(node, environment, states.unprimed())?;
    let after = evaluator.evaluate_primed(node, environment, states)?;
    if before.equals(&after)? {
        step_action(evaluator, rest, state)
    } else {
        Ok(ActionControl::Continue)
    }
}

fn successor_failure(
    program: &Program,
    root: Option<usize>,
    error: &EvaluationError,
) -> EvaluationFailure {
    let ErrorKind::IncompleteSuccessor { action, multiple } = error.kind else {
        return failure_from_evaluation_error(error);
    };
    let source = if multiple {
        let name = action.or(root).map_or("UnnamedAction", |index| {
            program.definitions[index].name.as_str()
        });
        format!("action {name} of the next-state relation")
    } else {
        "the next-state action".to_owned()
    };
    EvaluationFailure::Tlc(vec![format!(
        "Error: Successor state is not completely specified by {source}. {}",
        error.message()
    )])
}

fn identify_action(node: &Node, error: &mut EvaluationError) {
    let ErrorKind::IncompleteSuccessor { action, multiple } = &mut error.kind else {
        return;
    };
    match &node.kind {
        NodeKind::Or(..) => *multiple = true,
        NodeKind::DisjunctionList(items) => *multiple |= items.len() > 1,
        NodeKind::Call {
            callee: Callee::Definition(_),
            ..
        }
        | NodeKind::Let { .. }
        | NodeKind::Quantified {
            junction: Junction::Disjunction,
            ..
        } => {}
        _ => {
            *action = None;
            *multiple = false;
        }
    }
}

fn run_action<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: Environment<'program>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    let previous = evaluator.deferred_action();
    let mut result = scoped_run_action(evaluator, node, environment, rest, state);
    if let Err(error) = &mut result {
        identify_action(node, error);
    }
    evaluator.restore_action(previous);
    result
}

fn scoped_run_action<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: Environment<'program>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    if state.choice.is_some()
        && matches!(
            node.kind,
            NodeKind::Or(..)
                | NodeKind::DisjunctionList(_)
                | NodeKind::Quantified {
                    junction: Junction::Disjunction,
                    ..
                }
        )
        && let Some(choice) = state.choice.take()
    {
        return simulation::sample(evaluator, node, &environment, &rest, state, choice);
    }
    if state.choice.is_some()
        && !matches!(
            node.kind,
            NodeKind::Call {
                callee: Callee::Definition(_) | Callee::Local(_),
                ..
            } | NodeKind::Let { .. }
                | NodeKind::Instance { .. }
                | NodeKind::Local(_)
                | NodeKind::Quantified {
                    junction: Junction::Disjunction,
                    ..
                }
        )
    {
        state.choice = None;
    }
    if !state.capture
        || matches!(
            node.kind,
            NodeKind::Or(..)
                | NodeKind::DisjunctionList(_)
                | NodeKind::Call { .. }
                | NodeKind::Let { .. }
                | NodeKind::Quantified {
                    junction: Junction::Disjunction,
                    ..
                }
        )
    {
        return run_action_inner(evaluator, node, environment, rest, state);
    }
    state.capture = false;
    let result = run_action_inner(evaluator, node, environment, rest, state);
    state.capture = true;
    result
}

fn run_action_alternatives<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: Environment<'program>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    match &node.kind {
        NodeKind::Or(left, right) => {
            if universal::active(evaluator, state.next) {
                universal::defer(
                    evaluator,
                    ActionItem::Predicate {
                        node: right,
                        environment: environment.clone(),
                    },
                    &rest,
                )?;
                return run_action(evaluator, left, environment, rest, state);
            }
            if run_action(evaluator, left, environment.clone(), rest.clone(), state)?
                == ActionControl::FoundWitness
            {
                return Ok(ActionControl::FoundWitness);
            }
            run_action(evaluator, right, environment, rest, state)
        }
        NodeKind::DisjunctionList(items) => {
            if universal::active(evaluator, state.next) {
                for item in items.iter().rev() {
                    universal::defer(
                        evaluator,
                        ActionItem::Predicate {
                            node: item,
                            environment: environment.clone(),
                        },
                        &rest,
                    )?;
                }
                return Ok(ActionControl::Continue);
            }
            for item in items {
                if run_action(evaluator, item, environment.clone(), rest.clone(), state)?
                    == ActionControl::FoundWitness
                {
                    return Ok(ActionControl::FoundWitness);
                }
            }
            Ok(ActionControl::Continue)
        }
        NodeKind::Square { action, subscript } => {
            if universal::active(evaluator, state.next) {
                universal::defer(
                    evaluator,
                    ActionItem::Unchanged {
                        node: subscript,
                        environment: environment.clone(),
                    },
                    &rest,
                )?;
                return run_action(evaluator, action, environment, rest, state);
            }
            if run_action(evaluator, action, environment.clone(), rest.clone(), state)?
                == ActionControl::FoundWitness
            {
                return Ok(ActionControl::FoundWitness);
            }
            process_unchanged(evaluator, subscript, &environment, rest, state, 0)
        }
        _ => unreachable!("action alternatives"),
    }
}

fn run_action_inner<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: Environment<'program>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    match &node.kind {
        NodeKind::ActionComposition(first, second) => {
            composition::generate(evaluator, first, second, &environment, &rest, state)
        }
        NodeKind::And(left, right) => {
            let mut extended = rest;
            push_item(
                &mut extended,
                ActionItem::Predicate {
                    node: right,
                    environment: environment.clone(),
                },
            );
            run_action(evaluator, left, environment, extended, state)
        }
        NodeKind::ConjunctionList(items) => {
            let Some((first, tail)) = items.split_first() else {
                return step_action(evaluator, rest, state);
            };
            let mut extended = rest;
            for item in tail.iter().rev() {
                push_item(
                    &mut extended,
                    ActionItem::Predicate {
                        node: item,
                        environment: environment.clone(),
                    },
                );
            }
            run_action(evaluator, first, environment, extended, state)
        }
        NodeKind::Or(..) | NodeKind::DisjunctionList(_) | NodeKind::Square { .. } => {
            run_action_alternatives(evaluator, node, environment, rest, state)
        }
        NodeKind::Implies(..) | NodeKind::If { .. } | NodeKind::Case { .. } => {
            run_action_conditional(evaluator, node, environment, rest, state)
        }
        NodeKind::Let { definitions, body } => {
            let inner = Evaluator::let_environment(definitions, &environment);
            run_action(evaluator, body, inner, rest, state)
        }
        NodeKind::Quantified {
            junction,
            bounds,
            body,
        } => run_action_quantified(
            evaluator,
            *junction,
            bounds,
            body,
            &environment,
            rest,
            state,
        ),
        NodeKind::Unchanged(inner) => {
            process_unchanged(evaluator, inner, &environment, rest, state, 0)
        }
        NodeKind::Angle { action, subscript } => {
            let mut with_changed = rest;
            push_item(
                &mut with_changed,
                ActionItem::Changed {
                    node: subscript,
                    environment: environment.clone(),
                },
            );
            run_action(evaluator, action, environment, with_changed, state)
        }
        _ => run_action_leaf(evaluator, node, &environment, rest, state),
    }
}

#[derive(Clone, Copy)]
struct ActionContext<'program, 'environment> {
    arguments: &'program [Argument],
    caller: &'environment Environment<'program>,
    target: &'environment Environment<'program>,
    node: &'program Node,
}

struct ActionDefinitionCall<'program, 'environment> {
    index: usize,
    arguments: &'program [Argument],
    caller: &'environment Environment<'program>,
    substitutions: Option<Rc<SubstitutionFrame<'program>>>,
    node: &'program Node,
}

fn run_action_instance<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    steps: &'program [crate::program::InstanceStep],
    target: &'program InstanceTarget,
    context: ActionContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    let step_environment =
        Evaluator::enter_instance_steps(evaluator.program(), steps, context.caller)?;
    match target {
        InstanceTarget::Call { callee, arguments } => run_action_call(
            evaluator,
            callee,
            ActionContext {
                arguments,
                caller: context.caller,
                target: &step_environment,
                node: context.node,
            },
            rest,
            state,
        ),
        InstanceTarget::DefinedFunction(index) => {
            let (resolved, resolution) = evaluator.program().resolve_definition_index(*index);
            if matches!(
                evaluator.program().definitions[resolved].body,
                DefinitionBody::Function { .. }
            ) {
                evaluate_action_boolean(evaluator, context.node, context.caller, rest, state)
            } else {
                let body_substitutions = match resolution {
                    OverrideStatus::Original => step_environment.substitutions,
                    OverrideStatus::Overridden => None,
                };
                run_action_definition(
                    evaluator,
                    ActionDefinitionCall {
                        index: resolved,
                        arguments: &[],
                        caller: context.caller,
                        substitutions: body_substitutions,
                        node: context.node,
                    },
                    rest,
                    state,
                )
            }
        }
    }
}

fn run_action_leaf<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: &Environment<'program>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    match &node.kind {
        NodeKind::Call { callee, arguments } => run_action_call(
            evaluator,
            callee,
            ActionContext {
                arguments,
                caller: environment,
                target: environment,
                node,
            },
            rest,
            state,
        ),
        NodeKind::Instance { steps, target } => run_action_instance(
            evaluator,
            steps,
            target,
            ActionContext {
                arguments: &[],
                caller: environment,
                target: environment,
                node,
            },
            rest,
            state,
        ),
        NodeKind::Local(depth) => {
            run_action_local(evaluator, *depth, environment, node, rest, state)
        }
        NodeKind::Constant(index) => {
            if let Some(target) = evaluator.program().constants[*index].override_definition {
                run_action_definition(
                    evaluator,
                    ActionDefinitionCall {
                        index: target,
                        arguments: &[],
                        caller: environment,
                        substitutions: None,
                        node,
                    },
                    rest,
                    state,
                )
            } else {
                evaluate_action_boolean(evaluator, node, environment, rest, state)
            }
        }
        NodeKind::Parameter(identity) => run_action_parameter(
            evaluator,
            *identity,
            ActionContext {
                arguments: &[],
                caller: environment,
                target: environment,
                node,
            },
            rest,
            state,
            0,
        ),
        NodeKind::Literal(Value::Boolean(holds)) => {
            if *holds {
                step_action(evaluator, rest, state)
            } else {
                Ok(ActionControl::Continue)
            }
        }
        NodeKind::Number { .. }
        | NodeKind::Literal(_)
        | NodeKind::SetOf(_)
        | NodeKind::Tuple(_)
        | NodeKind::Record(_)
        | NodeKind::Records(_)
        | NodeKind::Function { .. }
        | NodeKind::Functions(..)
        | NodeKind::Image { .. }
        | NodeKind::Filter { .. }
        | NodeKind::Product(_)
        | NodeKind::Except { .. } => {
            Err(evaluator.located(RelationKind::Next.not_boolean_message(), node))
        }
        NodeKind::Apply {
            function,
            arguments,
        } => {
            let states = States::transition(state.current, state.next, state.scope);
            if let Some(relation) =
                evaluator.relation_application(function, arguments, environment, states)?
            {
                relation.expand(evaluator, |engine, body, scope| {
                    run_action(engine, body, scope, rest, state)
                })
            } else {
                evaluate_action_boolean(evaluator, node, environment, rest, state)
            }
        }
        _ => evaluate_action_boolean(evaluator, node, environment, rest, state),
    }
}

fn run_action_conditional<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: Environment<'program>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    let states = States::transition(state.current, state.next, state.scope);
    match &node.kind {
        NodeKind::Implies(left, right) => match evaluator.boolean(left, &environment, states)? {
            Err(value) => Err(evaluator.connective("P => Q", "P", &value, node)),
            Ok(false) => step_action(evaluator, rest, state),
            Ok(true) => run_action(evaluator, right, environment, rest, state),
        },
        NodeKind::If {
            condition,
            then,
            otherwise,
        } => match evaluator.boolean(condition, &environment, states)? {
            Err(value) => Err(evaluator.located(
                &format!(
                    "A non-boolean expression ({}) was used as the condition of an IF.",
                    kind_string(&value)
                ),
                node,
            )),
            Ok(true) => run_action(evaluator, then, environment, rest, state),
            Ok(false) => run_action(evaluator, otherwise, environment, rest, state),
        },
        NodeKind::Case { arms, other } => {
            for (condition, body) in arms {
                match evaluator.boolean(condition, &environment, states)? {
                    Err(found) => {
                        return Err(EvaluationError::evaluation(format!(
                            "A non-boolean expression ({}) was used as a condition of a CASE. {}",
                            kind_string(&found),
                            evaluator.location(condition)
                        )));
                    }
                    Ok(true) => return run_action(evaluator, body, environment, rest, state),
                    Ok(false) => {}
                }
            }
            match other {
                Some(fallback) => run_action(evaluator, fallback, environment, rest, state),
                None => Err(evaluator.located(
                    "Attempted to evaluate a CASE with no conditions true.",
                    node,
                )),
            }
        }
        _ => evaluate_action_boolean(evaluator, node, &environment, rest, state),
    }
}

fn evaluate_action_boolean<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: &Environment<'program>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    let states = States::transition(state.current, state.next, state.scope);
    if evaluate_predicate(evaluator, node, environment, states, RelationKind::Next)?
        == ActionControl::FoundWitness
    {
        step_action(evaluator, rest, state)
    } else {
        Ok(ActionControl::Continue)
    }
}

fn run_action_quantified<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    junction: Junction,
    bounds: &'program [BoundNode],
    body: &'program Node,
    environment: &Environment<'program>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    let states = States::transition(state.current, state.next, state.scope);
    let slots = evaluator.slots(bounds, environment, states)?;
    match junction {
        Junction::Disjunction if !universal::active(evaluator, state.next) => {
            for choice in Evaluator::choices(&slots) {
                let bound = Evaluator::bind_choice(&slots, &choice, environment)?;
                let mut result = run_action(evaluator, body, bound, rest.clone(), state);
                if let Err(error) = &mut result
                    && let ErrorKind::IncompleteSuccessor { multiple, .. } = &mut error.kind
                    && Evaluator::choice_count(&slots) != Some(1)
                    && bounds
                        .iter()
                        .all(|bound| constant_operand(evaluator.program(), &bound.set, environment))
                {
                    *multiple = true;
                }
                if result? == ActionControl::FoundWitness {
                    return Ok(ActionControl::FoundWitness);
                }
            }
            Ok(ActionControl::Continue)
        }
        _ => {
            if junction == Junction::Disjunction && !Evaluator::has_choices(&slots) {
                return Ok(ActionControl::Continue);
            }
            let items = Choices::schedule(evaluator, junction, slots, body, environment, rest)?;
            step_action(evaluator, items, state)
        }
    }
}

fn run_action_call<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    callee: &'program Callee,
    context: ActionContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    match callee {
        Callee::BuiltIn(built_in) => run_action_built_in(
            evaluator,
            *built_in,
            context.arguments,
            context.caller,
            context.node,
            rest,
            state,
        ),
        Callee::Definition(index) => run_action_definition(
            evaluator,
            ActionDefinitionCall {
                index: *index,
                arguments: context.arguments,
                caller: context.caller,
                substitutions: context.target.substitutions.as_ref().map(Rc::clone),
                node: context.node,
            },
            rest,
            state,
        )
        .map_err(|mut error| {
            if let ErrorKind::IncompleteSuccessor { action, multiple } = &mut error.kind {
                if constant_arguments(evaluator.program(), context.arguments, context.caller) {
                    action.get_or_insert(*index);
                } else {
                    *multiple = false;
                    *action = Some(*index);
                }
            }
            error
        }),
        Callee::Constant(index) => {
            if let Some(target) = evaluator.program().constants[*index].override_definition {
                run_action_definition(
                    evaluator,
                    ActionDefinitionCall {
                        index: target,
                        arguments: context.arguments,
                        caller: context.caller,
                        substitutions: None,
                        node: context.node,
                    },
                    rest,
                    state,
                )
            } else {
                evaluate_action_boolean(evaluator, context.node, context.caller, rest, state)
            }
        }
        Callee::Parameter(identity) => {
            run_action_parameter(evaluator, *identity, context, rest, state, 0)
        }
        Callee::Local(depth) => {
            let found = Rc::clone(frame(context.target, *depth)?);
            run_action_binding(evaluator, &found.binding, context, rest, state, 0)
        }
    }
}

fn run_action_parameter<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    identity: usize,
    context: ActionContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
    depth: usize,
) -> Result<ActionControl, EvaluationError> {
    if depth >= EXPANSION_LIMIT {
        return evaluate_action_boolean(evaluator, context.node, context.caller, rest, state);
    }
    if let Some(binding) = context.target.substitution(identity).cloned() {
        return run_action_binding(evaluator, &binding, context, rest, state, depth + 1);
    }
    let parameter = &evaluator.program().parameters[identity];
    match parameter.root_fallback {
        Some(RootFallback::Constant(index)) => {
            if let Some(target) = evaluator.program().constants[index].override_definition {
                run_action_definition(
                    evaluator,
                    ActionDefinitionCall {
                        index: target,
                        arguments: context.arguments,
                        caller: context.caller,
                        substitutions: None,
                        node: context.node,
                    },
                    rest,
                    state,
                )
            } else {
                evaluate_action_boolean(evaluator, context.node, context.caller, rest, state)
            }
        }
        Some(RootFallback::Variable(_)) | None => {
            evaluate_action_boolean(evaluator, context.node, context.caller, rest, state)
        }
    }
}

fn run_action_binding<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    binding: &Binding<'program>,
    context: ActionContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
    depth: usize,
) -> Result<ActionControl, EvaluationError> {
    match binding {
        Binding::Lazy(lazy) if context.arguments.is_empty() => {
            run_action(evaluator, lazy.node, lazy.environment.clone(), rest, state)
        }
        Binding::Operator(closure) => {
            let bound =
                Evaluator::bind_arguments(context.arguments, context.caller, &closure.scope()?)?;
            run_action(evaluator, closure.body, bound, rest, state)
        }
        Binding::Definition {
            index,
            substitutions,
        } => run_action_definition(
            evaluator,
            ActionDefinitionCall {
                index: *index,
                arguments: context.arguments,
                caller: context.caller,
                substitutions: substitutions.as_ref().map(Rc::clone),
                node: context.node,
            },
            rest,
            state,
        ),
        Binding::Constant(index) => {
            if let Some(target) = evaluator.program().constants[*index].override_definition {
                run_action_definition(
                    evaluator,
                    ActionDefinitionCall {
                        index: target,
                        arguments: context.arguments,
                        caller: context.caller,
                        substitutions: None,
                        node: context.node,
                    },
                    rest,
                    state,
                )
            } else {
                evaluate_action_boolean(evaluator, context.node, context.caller, rest, state)
            }
        }
        Binding::Parameter {
            identity,
            substitutions,
        } => {
            let target_environment =
                Environment::with_substitutions(substitutions.as_ref().map(Rc::clone));
            run_action_parameter(
                evaluator,
                *identity,
                ActionContext {
                    arguments: context.arguments,
                    caller: context.caller,
                    target: &target_environment,
                    node: context.node,
                },
                rest,
                state,
                depth + 1,
            )
        }
        Binding::BuiltIn(built_in) => {
            if context.arguments.is_empty() {
                run_action_built_in_root(evaluator, *built_in, rest, state)
            } else {
                run_action_built_in(
                    evaluator,
                    *built_in,
                    context.arguments,
                    context.caller,
                    context.node,
                    rest,
                    state,
                )
            }
        }
        Binding::SubstitutedOperator(_)
        | Binding::Projected(_)
        | Binding::Value(_)
        | Binding::Function { .. }
        | Binding::Lazy(_)
        | Binding::Instance { .. } => {
            run_action_other_binding(evaluator, binding, context, rest, state, depth)
        }
    }
}

fn run_action_other_binding<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    binding: &Binding<'program>,
    context: ActionContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
    depth: usize,
) -> Result<ActionControl, EvaluationError> {
    match binding {
        Binding::SubstitutedOperator(closure) => {
            let step_environment = Evaluator::enter_instance_steps(
                evaluator.program(),
                closure.steps,
                &closure.environment,
            )?;
            run_action_operator_reference(
                evaluator,
                closure.inner,
                ActionContext {
                    arguments: context.arguments,
                    caller: context.caller,
                    target: &step_environment,
                    node: context.node,
                },
                rest,
                state,
                depth + 1,
            )
        }
        Binding::Value(Value::Boolean(holds)) if context.arguments.is_empty() => {
            if *holds {
                step_action(evaluator, rest, state)
            } else {
                Ok(ActionControl::Continue)
            }
        }
        Binding::Value(other) if context.arguments.is_empty() => Err(expected_boolean_error(
            evaluator,
            RelationKind::Next,
            other,
            context.node,
        )?),
        Binding::Function { .. } => {
            evaluate_action_boolean(evaluator, context.node, context.caller, rest, state)
        }
        _ => {
            if context.arguments.is_empty() {
                evaluate_action_boolean(evaluator, context.node, context.caller, rest, state)
            } else {
                Err(evaluator.located("Attempted to apply a value as an operator.", context.node))
            }
        }
    }
}

fn run_action_operator_reference<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    reference: &'program OperatorReference,
    context: ActionContext<'program, '_>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
    depth: usize,
) -> Result<ActionControl, EvaluationError> {
    if depth >= EXPANSION_LIMIT {
        return evaluate_action_boolean(evaluator, context.node, context.caller, rest, state);
    }
    match reference {
        OperatorReference::Callee(callee) => {
            run_action_call(evaluator, callee, context, rest, state)
        }
        OperatorReference::Lambda(body) => {
            let bound =
                Evaluator::bind_arguments(context.arguments, context.caller, context.target)?;
            run_action(evaluator, body, bound, rest, state)
        }
        OperatorReference::Substituted { steps, inner, .. } => {
            let step_environment =
                Evaluator::enter_instance_steps(evaluator.program(), steps, context.target)?;
            run_action_operator_reference(
                evaluator,
                inner,
                ActionContext {
                    arguments: context.arguments,
                    caller: context.caller,
                    target: &step_environment,
                    node: context.node,
                },
                rest,
                state,
                depth + 1,
            )
        }
    }
}

trait Candidates {
    fn incomplete(&mut self, _values: &[Option<Value>], _action: Option<Rc<Value>>) {}

    fn action_choice(&mut self) -> Option<crate::randomization::ActionChoice> {
        None
    }

    fn has_successor(&self) -> bool {
        false
    }

    fn emit(
        &mut self,
        evaluator: &mut Evaluator<'_, '_>,
        state: State,
    ) -> Result<(), EvaluationError>;
}

impl Candidates for Vec<State> {
    fn emit(
        &mut self,
        evaluator: &mut Evaluator<'_, '_>,
        state: State,
    ) -> Result<(), EvaluationError> {
        evaluator.reserve_output(self)?;
        self.push(state);
        Ok(())
    }
}

fn constant_scope(program: &Program, caller: &Environment<'_>) -> bool {
    let mut scopes = vec![caller];
    let mut seen = std::collections::HashSet::new();
    while let Some(scope) = scopes.pop() {
        if scope.substitutions.is_some() {
            return false;
        }
        let mut frame = scope.locals.as_ref();
        while let Some(local) = frame {
            if !seen.insert(Rc::as_ptr(local)) {
                break;
            }
            match &local.binding {
                Binding::Value(_) => {}
                Binding::Lazy(argument) if program.is_constant(argument.node) => {
                    scopes.push(&argument.environment);
                }
                Binding::Operator(operator) if program.is_constant(operator.body) => {
                    scopes.push(&operator.environment);
                }
                _ => return false,
            }
            frame = local.parent.as_ref();
        }
    }
    true
}

fn constant_operand(program: &Program, node: &Node, caller: &Environment<'_>) -> bool {
    if !program.is_constant(node) {
        return false;
    }
    if caller.locals.is_none() && caller.substitutions.is_none() {
        return true;
    }
    let mut pending = vec![node];
    while let Some(operand) = pending.pop() {
        match &operand.kind {
            NodeKind::Number { .. } | NodeKind::Literal(_) => {}
            NodeKind::Call {
                callee: Callee::BuiltIn(_) | Callee::Definition(_),
                arguments,
            } if caller.substitutions.is_none() => {
                for argument in arguments {
                    let Argument::Value(value) = argument else {
                        return constant_scope(program, caller);
                    };
                    pending.push(value);
                }
            }
            NodeKind::SetOf(items) | NodeKind::Tuple(items) | NodeKind::Product(items) => {
                pending.extend(items);
            }
            NodeKind::Local(depth) if caller.substitutions.is_none() => {
                let Ok(local) = frame(caller, *depth) else {
                    return false;
                };
                match &local.binding {
                    Binding::Value(_) => {}
                    Binding::Lazy(value)
                        if program.is_constant(value.node)
                            && constant_scope(program, &value.environment) => {}
                    Binding::Operator(value)
                        if program.is_constant(value.body)
                            && constant_scope(program, &value.environment) => {}
                    _ => return false,
                }
            }
            _ => return constant_scope(program, caller),
        }
    }
    true
}

fn constant_arguments(program: &Program, arguments: &[Argument], caller: &Environment<'_>) -> bool {
    arguments.iter().all(|argument| matches!(argument, Argument::Value(node) if constant_operand(program, node, caller)))
}

fn action_arguments<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    arguments: &'program [Argument],
    caller: &Environment<'program>,
) -> Option<Vec<Value>> {
    if !constant_arguments(evaluator.program(), arguments, caller) {
        return None;
    }
    if arguments.is_empty()
        || (evaluator.simulation_trace()
            && evaluator.program().simulation_actions == crate::program::SimulationActions::Names)
    {
        return Some(Vec::new());
    }
    arguments
        .iter()
        .map(|argument| match argument {
            Argument::Value(node) => evaluator.evaluate(node, caller, States::empty()).ok(),
            Argument::Operator(_) => None,
        })
        .collect()
}

fn run_action_definition<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    call: ActionDefinitionCall<'program, '_>,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    let (resolved, status) = evaluator.program().resolve_definition_index(call.index);
    if status == OverrideStatus::Overridden {
        return evaluator.expand_override(resolved, |engine| {
            run_action_definition(
                engine,
                ActionDefinitionCall {
                    index: resolved,
                    substitutions: None,
                    ..call
                },
                rest,
                state,
            )
        });
    }
    let body_substitutions = call.substitutions;
    match &evaluator.program().definitions[resolved].body {
        DefinitionBody::Expression(body) => {
            let target_environment = Environment::with_substitutions(body_substitutions);
            let bound =
                Evaluator::bind_arguments(call.arguments, call.caller, &target_environment)?;
            if state.choice.is_some()
                && !constant_arguments(evaluator.program(), call.arguments, call.caller)
            {
                state.choice = None;
            }
            if !state.capture || !evaluator.program().action_sources.contains_key(&resolved) {
                return run_action(evaluator, body, bound, rest, state);
            }
            let arguments = action_arguments(evaluator, call.arguments, call.caller);
            state.capture = arguments.is_some();
            let incoming = if arguments.is_none() && evaluator.simulation_trace() {
                IncomingAction::branch(evaluator.program(), call.node, Some(resolved), Vec::new())
            } else {
                Some(Rc::new(IncomingAction::Named {
                    definition: resolved,
                    arguments: arguments.unwrap_or_default(),
                }))
            };
            let previous = std::mem::replace(&mut state.incoming, incoming);
            let saved = evaluator.enter_action(state.incoming.as_deref())?;
            let result = run_action(evaluator, body, bound, rest, state);
            evaluator.leave_action(saved);
            state.capture = true;
            state.incoming = previous;
            result
        }
        DefinitionBody::BuiltIn(built_in) => run_action_built_in(
            evaluator,
            *built_in,
            call.arguments,
            call.caller,
            call.node,
            rest,
            state,
        ),
        DefinitionBody::Function { .. }
        | DefinitionBody::ConstantValue(_)
        | DefinitionBody::OperatorTable(_) => {
            evaluate_action_boolean(evaluator, call.node, call.caller, rest, state)
        }
        DefinitionBody::Unsupported(message) => Err(EvaluationError::unsupported(message.clone())),
    }
}

fn run_action_local<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    depth: usize,
    environment: &Environment<'program>,
    node: &'program Node,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    let found = Rc::clone(frame(environment, depth)?);
    run_action_binding(
        evaluator,
        &found.binding,
        ActionContext {
            arguments: &[],
            caller: environment,
            target: environment,
            node,
        },
        rest,
        state,
        0,
    )
}

fn run_action_built_in_root<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    built_in: BuiltIn,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    match built_in {
        BuiltIn::True => step_action(evaluator, rest, state),
        BuiltIn::False => Ok(ActionControl::Continue),
        _ => Err(EvaluationError::evaluation(
            RelationKind::Next.not_boolean_message().to_owned(),
        )),
    }
}

fn run_action_built_in<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    built_in: BuiltIn,
    arguments: &'program [Argument],
    environment: &Environment<'program>,
    node: &'program Node,
    rest: ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
) -> Result<ActionControl, EvaluationError> {
    match (built_in, arguments) {
        (BuiltIn::True, []) => step_action(evaluator, rest, state),
        (BuiltIn::False, []) => Ok(ActionControl::Continue),
        (BuiltIn::Equal, [Argument::Value(left), Argument::Value(right)]) => {
            if let Some(index) = resolve_primed_variable(
                evaluator.program(),
                left,
                environment,
                PrimeContext::Unprimed(state.scope),
                0,
            ) && state.next[index].is_none()
            {
                let states = States::transition(state.current, state.next, state.scope);
                let value = evaluator.evaluate(right, environment, states)?;
                state.next[index] = Some(value);
                let control = step_action(evaluator, rest, state);
                state.next[index] = None;
                return control;
            }
            evaluate_action_boolean(evaluator, node, environment, rest, state)
        }
        (BuiltIn::In, [Argument::Value(left), Argument::Value(right)]) => {
            if let Some(index) = resolve_primed_variable(
                evaluator.program(),
                left,
                environment,
                PrimeContext::Unprimed(state.scope),
                0,
            ) && state.next[index].is_none()
            {
                let states = States::transition(state.current, state.next, state.scope);
                let set = evaluator.evaluate(right, environment, states)?;
                if !set.is_enumerable() {
                    return Err(evaluator.located(
                        "In computing next states, the right side of \\IN is not enumerable.",
                        node,
                    ));
                }
                for element in sets::Domain::new(&set)?.iter() {
                    state.next[index] = Some(element);
                    let control = step_action(evaluator, rest.clone(), state);
                    state.next[index] = None;
                    if control? == ActionControl::FoundWitness {
                        return Ok(ActionControl::FoundWitness);
                    }
                }
                return Ok(ActionControl::Continue);
            }
            evaluate_action_boolean(evaluator, node, environment, rest, state)
        }
        (BuiltIn::SubsetOf, [Argument::Value(left), Argument::Value(right)]) => {
            if let Some(index) = resolve_primed_variable(
                evaluator.program(),
                left,
                environment,
                PrimeContext::Unprimed(state.scope),
                0,
            ) && state.next[index].is_none()
            {
                let states = States::transition(state.current, state.next, state.scope);
                let set = evaluator.evaluate(right, environment, states)?;
                let power_set = set.power_set();
                let _ = power_set.size()?;
                let elements = sets::elements(&power_set)?;
                for element in elements {
                    state.next[index] = Some(element);
                    let control = step_action(evaluator, rest.clone(), state);
                    state.next[index] = None;
                    if control? == ActionControl::FoundWitness {
                        return Ok(ActionControl::FoundWitness);
                    }
                }
                return Ok(ActionControl::Continue);
            }
            evaluate_action_boolean(evaluator, node, environment, rest, state)
        }
        _ => evaluate_action_boolean(evaluator, node, environment, rest, state),
    }
}

#[cfg(test)]
mod tests {
    use earnest_tla_syntax::{parse_config, read};
    use earnest_tla_values::Value;

    use super::SpecificationEvaluator;

    #[test]
    fn evaluates_in_state_and_transition_and_collects_prints_without_memoizing() {
        let module_text = "\
---- MODULE SideEffects ----
EXTENDS Naturals, TLC
VARIABLE x
Log == PrintT(\"tick\")
Check == Assert(x < 2, \"limit\")
Inv == x >= 0
Step == x' > x
Init == x = 0 /\\ Log
Next == x < 2 /\\ x' = x + 1 /\\ Log /\\ Check
====";
        let configuration_text = "INIT Init\nNEXT Next\n";
        let load = |_: &str| None;
        let specification = read(module_text, &load).expect("spec reads");
        let configuration = parse_config(configuration_text).expect("config reads");
        let mut evaluator = SpecificationEvaluator::new(&specification, &configuration)
            .expect("evaluator initializes");

        assert_eq!(
            evaluator.variables(),
            &["x".to_owned()],
            "variable names match"
        );
        assert!(evaluator.has_next(), "next action is present");

        let initial = evaluator.initial_states().expect("initial states compute");
        assert_eq!(initial.len(), 1, "one initial state");
        assert_eq!(evaluator.take_printed(), vec!["\"tick\""], "Init printed");
        assert_eq!(
            initial[0].get(0).and_then(|value| match value {
                Value::Integer(number) => Some(*number),
                _ => None,
            }),
            Some(0),
            "x starts at 0"
        );

        let invariant = evaluator
            .evaluate_in_state("Inv", &initial[0])
            .expect("Inv evaluates in state");
        assert!(
            matches!(invariant, Value::Boolean(true)),
            "Inv holds on x = 0"
        );

        let successors = evaluator
            .next_states(&initial[0])
            .expect("successors compute from x = 0");
        assert_eq!(successors.len(), 1, "one successor state");
        assert_eq!(
            evaluator.take_printed(),
            vec!["\"tick\""],
            "zero-arity Log re-executed in Next"
        );

        let step = evaluator
            .evaluate_in_transition("Step", &initial[0], &successors[0])
            .expect("Step evaluates on transition");
        assert!(
            matches!(step, Value::Boolean(true)),
            "Step holds from 0 to 1"
        );

        let second = evaluator
            .next_states(&successors[0])
            .expect("successors compute from x = 1");
        assert_eq!(second.len(), 1, "one successor from x = 1");
        assert_eq!(
            evaluator.take_printed(),
            vec!["\"tick\""],
            "zero-arity Log re-executed again"
        );

        let failure = evaluator
            .next_states(&second[0])
            .expect("x < 2 short-circuits before Check");
        assert!(failure.is_empty(), "x = 2 stops at x < 2");
        assert!(
            evaluator.take_printed().is_empty(),
            "short-circuited step did not print"
        );
    }

    #[test]
    fn assert_in_zero_arity_definition_is_not_memoized() {
        let module_text = "\
---- MODULE AssertSideEffect ----
EXTENDS Naturals, TLC
VARIABLE x
Guard == Assert(x = 0, \"failed\")
Init == x = 0 /\\ Guard
Next == x' = 1 /\\ Guard
====";
        let configuration_text = "INIT Init\nNEXT Next\n";
        let load = |_: &str| None;
        let specification = read(module_text, &load).expect("spec reads");
        let configuration = parse_config(configuration_text).expect("config reads");
        let mut evaluator = SpecificationEvaluator::new(&specification, &configuration)
            .expect("evaluator initializes");

        let initial = evaluator.initial_states().expect("Init succeeds");
        assert_eq!(initial.len(), 1, "one initial state");
        let next_from_zero = evaluator
            .next_states(&initial[0])
            .expect("Guard passes when current x = 0");
        assert_eq!(next_from_zero.len(), 1, "one successor state");

        let failure = evaluator
            .next_states(&next_from_zero[0])
            .expect_err("Guard must re-run and fail when x = 1");
        assert!(
            failure.unsupported().is_none(),
            "failure is a TLC assertion error"
        );
        let lines = failure.tlc_lines().expect("has TLC error lines");
        assert!(
            lines
                .iter()
                .any(|line| line.contains("The first argument of Assert evaluated to FALSE")),
            "unexpected assertion lines: {lines:?}"
        );
    }
}
