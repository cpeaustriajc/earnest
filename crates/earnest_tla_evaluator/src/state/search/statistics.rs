use super::super::{SpecificationEvaluator, States};
use super::{EvaluationFailure, Search, State, Violation, invalid, predicate, unsupported};
use earnest_tla_syntax::{Config, Specification};
use earnest_tla_values::{RecordValue, SetValue, Value};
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

pub(super) fn integer(count: usize) -> Result<Value, EvaluationFailure> {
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
            if (possibility.level == 2) != parent.is_some() {
                continue;
            }
            let value = if let Some(index) = parent {
                self.evaluator.evaluate_at_level(
                    name,
                    &self.states[index],
                    state,
                    self.evaluator.runtime.level - 1,
                )?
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
        engine.runtime.level = 0;
        if let Some(statistics) = &mut engine.runtime.statistics {
            statistics.generated = self.report.generated;
            statistics.distinct = self.report.distinct;
            statistics.queue = self.report.remaining;
            statistics.diameter = self.report.depth;
        }
        for (name, count) in [
            ("generated", self.report.generated),
            ("distinct", self.report.distinct),
            ("diameter", self.report.depth),
            ("queue", self.report.remaining),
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
        if self.report.failure.is_none()
            && let Some(item) = self.possibilities.iter().find(|item| item.count == 0)
        {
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
        if !self.possibilities.is_empty() {
            engine.runtime.set_statistic("s:_possible", record);
        }
        if self.report.trace.is_empty() {
            counterexample(engine, &[], None, self.configuration, |_| None)?;
        }
        for name in &self.configuration.postconditions {
            let result = engine
                .evaluate_operator(name, States::empty())
                .and_then(|value| predicate(name, &value));
            let (violation, message) = match result {
                Ok(true) => continue,
                Ok(false) if self.report.failure.is_some() => {
                    self.report.failed_postconditions.push(name.clone());
                    continue;
                }
                Ok(false) => (
                    Violation::Postcondition(name.clone()),
                    format!("Postcondition {name} is false."),
                ),
                Err(error) => {
                    let reason = error.to_string();
                    let message = format!(
                        "Evaluating postcondition {name} failed.\n{}",
                        reason.trim_start_matches("Error: ")
                    );
                    if self.report.failure.is_some() {
                        self.report.postcondition_errors.push(message);
                        continue;
                    }
                    (Violation::PostconditionError, message)
                }
            };
            self.report.violation = Some(violation);
            self.report.failure = Some(message);
        }
        self.report.printed.extend(engine.take_printed());
        Ok(())
    }
}

pub(super) fn counterexample<'action>(
    engine: &mut SpecificationEvaluator,
    path: &[&State],
    loop_start: Option<usize>,
    configuration: &Config,
    incoming: impl Fn(usize) -> Option<&'action super::super::IncomingAction>,
) -> Result<(), EvaluationFailure> {
    let names: Vec<_> = engine
        .program
        .variables
        .iter()
        .map(|name| engine.table.intern(name))
        .collect();
    let mut states = Vec::with_capacity(path.len());
    for (index, state) in path.iter().enumerate() {
        let record = Value::Record(Rc::new(RecordValue::new(
            names.clone(),
            state.values().to_vec(),
        )));
        states.push(Value::Tuple(vec![integer(index + 1)?, record].into()));
    }
    let fallback = Value::Record(Rc::new(RecordValue::new(
        vec![engine.table.intern("name")],
        vec![Value::String(
            engine
                .table
                .intern(configuration.next.as_deref().unwrap_or("Next")),
        )],
    )));
    let mut actions = Vec::new();
    for (index, (source, target)) in states
        .iter()
        .zip(
            states
                .iter()
                .skip(1)
                .chain(loop_start.map(|index| &states[index])),
        )
        .enumerate()
    {
        let action = match incoming(index) {
            Some(incoming) => super::metadata::action(engine, incoming)?,
            _ => fallback.clone(),
        };
        actions.push(Value::Tuple(
            vec![source.clone(), action, target.clone()].into(),
        ));
    }
    let graph = Value::Record(Rc::new(RecordValue::new(
        vec![engine.table.intern("state"), engine.table.intern("action")],
        vec![
            Value::Set(Rc::new(SetValue::new(states))),
            Value::Set(Rc::new(SetValue::new(actions))),
        ],
    )));
    engine.runtime.set_statistic("CounterExample", graph);
    Ok(())
}
