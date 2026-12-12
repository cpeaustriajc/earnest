use super::super::States;
use super::{EvaluationFailure, Search, State, Violation, invalid, predicate, unsupported};
use earnest_tla_syntax::{Config, Specification};
use earnest_tla_values::{RecordValue, Value};
use std::rc::Rc;

pub(super) struct Possibility {
    name: String,
    level: u8,
    count: usize,
}

pub(super) fn possibilities(
    specification: &Specification,
    configuration: &Config,
) -> Result<Vec<Possibility>, EvaluationFailure> {
    configuration
        .possible
        .iter()
        .map(|name| {
            let Some(level @ 0..=2) = specification.operator_level(name) else {
                return Err(EvaluationFailure::Configuration(format!(
                    "Expected a state or action predicate for _POSSIBLE {name}"
                )));
            };
            Ok(Possibility {
                name: name.clone(),
                level,
                count: 0,
            })
        })
        .collect()
}

fn integer(count: usize) -> Result<Value, EvaluationFailure> {
    i32::try_from(count)
        .map(Value::Integer)
        .map_err(|_| unsupported("Statistic exceeds TLC integer range"))
}

impl Search<'_> {
    pub(super) fn witness(
        &mut self,
        parent: Option<usize>,
        state: &State,
    ) -> Result<(), EvaluationFailure> {
        for possibility in &mut self.possibilities {
            let name = &possibility.name;
            let value = if possibility.level == 2 {
                let Some(index) = parent else { continue };
                self.evaluator
                    .evaluate_in_transition(name, &self.states[index], state)?
            } else {
                self.evaluator.evaluate_in_state(name, state)?
            };
            if predicate(name, &value)? {
                possibility.count += 1;
            }
        }
        Ok(())
    }

    pub(super) fn finish(&mut self) -> Result<(), EvaluationFailure> {
        let engine = &mut self.evaluator;
        for (name, count) in [
            ("generated", self.report.generated),
            ("distinct", self.report.distinct),
            ("diameter", self.report.depth),
        ] {
            engine.runtime.set_statistic(name, integer(count)?);
        }
        let names = self
            .possibilities
            .iter()
            .map(|item| engine.table.intern(&item.name))
            .collect();
        let counts = self
            .possibilities
            .iter()
            .map(|item| integer(item.count))
            .collect::<Result<Vec<_>, _>>()?;
        let record = Value::Record(Rc::new(RecordValue::new(names, counts)));
        if let Some(item) = self.possibilities.iter().find(|item| item.count == 0) {
            self.report
                .printed
                .push(record.print_pretty().map_err(|error| invalid(&error))?);
            self.report.failure = Some(format!(
                "The _POSSIBLE predicate {} was never witnessed.",
                item.name
            ));
            self.report.violation = Some(Violation::Unwitnessed(item.name.clone()));
            return Ok(());
        }
        let possible = Value::Tuple(vec![record].into());
        engine
            .runtime
            .set_statistic("s:_possible", possible.clone());
        let registers = Value::Record(Rc::new(RecordValue::new(
            vec![engine.table.intern("s:_possible")],
            vec![possible],
        )));
        engine.runtime.set_statistic("all:named", registers);
        for name in &self.configuration.postconditions {
            if !predicate(name, &engine.evaluate_operator(name, States::empty())?)? {
                self.report.violation = Some(Violation::Postcondition(name.clone()));
                self.report.failure = Some(format!("Postcondition {name} is false."));
                break;
            }
        }
        self.report.printed.extend(engine.take_printed());
        Ok(())
    }
}
