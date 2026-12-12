use super::{EvaluationFailure, Evaluator, Search, SpecificationEvaluator, State};
use crate::error::EvaluationError;
use crate::state::Candidates;

struct AdmissionStream<'search, 'configuration> {
    search: &'search mut Search<'configuration>,
    parent: Option<usize>,
    level: usize,
    sampled: Vec<State>,
    choice: Option<crate::randomization::ActionChoice>,
    stopped: Option<Result<(), EvaluationFailure>>,
}

impl Search<'_> {
    pub(super) fn generate(
        &mut self,
        generator: &mut SpecificationEvaluator,
        parent: Option<usize>,
        level: usize,
        choice: Option<crate::randomization::ActionChoice>,
    ) -> Result<Vec<State>, EvaluationFailure> {
        let current = parent.map(|index| self.states[index].clone());
        std::mem::swap(generator, &mut self.evaluator);
        let mut stream = AdmissionStream {
            search: self,
            parent,
            level,
            choice,
            stopped: None,
            sampled: Vec::new(),
        };
        let result = match current {
            None => generator.generate_initial(&mut stream),
            Some(state) => generator.generate_next(&state, &mut stream),
        };
        let result = stream.stopped.unwrap_or(result).map(|()| stream.sampled);
        std::mem::swap(generator, &mut self.evaluator);
        result
    }
}

impl Candidates for AdmissionStream<'_, '_> {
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
            search.simulation_candidate(self.parent, state, &mut self.sampled)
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
