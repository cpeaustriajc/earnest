use super::{EvaluationFailure, Evaluator, Search, SpecificationEvaluator, State};
use crate::error::EvaluationError;
use crate::state::Candidates;

type DeferredActions =
    std::collections::HashMap<usize, std::rc::Rc<crate::evaluate::DeferredAction>>;

#[derive(Default)]
pub(super) struct Buffers {
    deferred: DeferredActions,
    current: Vec<earnest_tla_values::Value>,
    next: Vec<Option<earnest_tla_values::Value>>,
}

struct AdmissionStream<'search, 'configuration> {
    search: &'search mut Search<'configuration>,
    parent: Option<usize>,
    level: usize,
    sampled: Vec<State>,
    incomplete: Option<super::Incomplete>,
    deferred: &'search mut DeferredActions,
    choice: Option<crate::randomization::ActionChoice>,
    stopped: Option<Result<(), EvaluationFailure>>,
}

impl Search<'_> {
    pub(super) fn execute_deferred(
        &mut self,
        parent: usize,
        choice: usize,
        next: &State,
    ) -> Result<(), EvaluationFailure> {
        let Some(action) = self.buffers.deferred.remove(&choice) else {
            return Ok(());
        };
        let session = &mut self.evaluator;
        let level = session.runtime.level;
        session.set_candidate_action(next, level)?;
        if let Some(history) = &mut session.runtime.history {
            history.tip = Some(parent);
        }
        session.runtime.level = level - 1;
        let mut engine = Evaluator::new(
            &session.program,
            &mut session.table,
            &mut session.printed,
            &mut session.definition_values,
            &mut session.runtime,
        );
        let result = action.execute(&mut engine, self.states[parent].values(), next.values());
        session.runtime.level = level;
        session.runtime.deferred_action = None;
        if let Some(history) = &mut session.runtime.history {
            history.tip = None;
        }
        result.map_err(|error| super::failure_from_evaluation_error(&error))
    }

    pub(super) fn generate(
        &mut self,
        generator: &mut SpecificationEvaluator,
        parent: Option<usize>,
        level: usize,
        choice: Option<crate::randomization::ActionChoice>,
    ) -> Result<Vec<State>, EvaluationFailure> {
        if let Some(history) = &mut self.evaluator.runtime.history {
            history.tip = parent;
        }
        let mut buffers = std::mem::take(&mut self.buffers);
        if let Some(index) = parent {
            buffers.current.clear();
            buffers
                .current
                .extend_from_slice(self.states[index].values());
            buffers.next.clear();
            buffers.next.resize(buffers.current.len(), None);
        }
        std::mem::swap(generator, &mut self.evaluator);
        buffers.deferred.clear();
        generator.runtime.collecting_actions =
            parent.is_some() && self.limits.strategy.simulation().is_some();
        let mut stream = AdmissionStream {
            search: self,
            parent,
            level,
            choice,
            stopped: None,
            sampled: Vec::new(),
            incomplete: None,
            deferred: &mut buffers.deferred,
        };
        let result = match parent {
            None => generator.generate_initial(&mut stream),
            Some(_) => generator.generate_next(&buffers.current, &mut buffers.next, &mut stream),
        };
        generator.runtime.collecting_actions = false;
        generator.runtime.deferred_action = None;
        let incomplete = stream.incomplete.take();
        let result = stream.stopped.unwrap_or(result).map(|()| stream.sampled);
        std::mem::swap(generator, &mut self.evaluator);
        if let Some(history) = &mut self.evaluator.runtime.history {
            history.tip = None;
        }
        self.buffers = buffers;
        if let Some(partial) = incomplete
            && let Err(error) = result
        {
            if self.limits.strategy.simulation().is_none() {
                self.report.generated += 1;
            }
            self.report.failure = Some(error.to_string().trim_start_matches("Error: ").to_owned());
            self.report.evaluation_error = Some(error);
            self.report.violation = Some(super::Violation::IncompleteSuccessor);
            if self.limits.strategy.terminal_only() {
                self.report.standalone_error = true;
                self.report.trace = vec![super::render_incomplete(
                    &mut self.evaluator,
                    None,
                    crate::state::StateFrame::Partial(&partial.values),
                    &partial.values,
                    level,
                )?];
            } else {
                self.render_path(parent, None, super::TraceEnd::Incomplete(&partial))?;
            }
            return Ok(Vec::new());
        }
        result
    }
}

impl Candidates for AdmissionStream<'_, '_> {
    fn incomplete(
        &mut self,
        values: &[Option<earnest_tla_values::Value>],
        action: Option<std::rc::Rc<earnest_tla_values::Value>>,
    ) {
        self.incomplete = Some(super::Incomplete {
            values: values.to_vec(),
            action,
        });
    }

    fn action_choice(&mut self) -> Option<crate::randomization::ActionChoice> {
        self.choice.take()
    }

    fn has_successor(&self) -> bool {
        !self.sampled.is_empty()
    }

    fn emit(
        &mut self,
        engine: &mut Evaluator<'_, '_>,
        state: State,
    ) -> Result<(), EvaluationError> {
        let search = &mut *self.search;
        let session = &mut search.evaluator;
        engine.exchange_session(
            &mut session.table,
            &mut session.printed,
            &mut session.definition_values,
            &mut session.runtime,
        );
        let previous = std::mem::replace(&mut session.runtime.level, self.level);
        let result = if search.limits.strategy.simulation().is_some() {
            let original = session.runtime.deferred_action.clone();
            let index = self.sampled.len();
            let result = search.simulation_candidate(self.parent, state, &mut self.sampled);
            let action = std::mem::replace(&mut search.evaluator.runtime.deferred_action, original);
            if self.sampled.len() > index
                && let Some(action) = action
            {
                self.deferred.insert(index, action);
            }
            result
        } else {
            search.visit(self.parent, [state])
        };
        let session = &mut search.evaluator;
        session.runtime.level = previous;
        let exiting = session.runtime.exit_requested;
        engine.exchange_session(
            &mut session.table,
            &mut session.printed,
            &mut session.definition_values,
            &mut session.runtime,
        );
        if exiting || result.is_err() || search.report.failure.is_some() {
            self.stopped = Some(result);
            return Err(EvaluationError::evaluation(
                "State exploration stopped".to_owned(),
            ));
        }
        Ok(())
    }
}
