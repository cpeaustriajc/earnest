//! TLA+ expressions and state relations evaluated as TLC 1.8.0 evaluates them, with TLC's
//! values and TLC's messages.
//!
//! [`check_assumptions`] evaluates a specification's constants and `ASSUME`s at startup.
//! [`SpecificationEvaluator`] generates initial and next states, evaluates state and transition
//! operators, computes `FP64` state fingerprints, and collects `Print` and `PrintT` output.

mod bags;
mod built_in;
mod error;
mod evaluate;
mod json;
mod lower;
mod memory;
mod program;
mod randomization;
mod sets;
mod state;

use std::collections::HashMap;
use std::fmt;

use earnest_tla_syntax::{Config, Specification};
use earnest_tla_values::InternTable;

pub use earnest_tla_values::FingerprintPolynomial;
pub use state::search::{
    InvariantPolicy, Limits, Report, SearchOptions, Strategy, TraceMode, Violation, check,
    check_with_options, check_with_progress, check_with_successor_policy,
};
pub use state::{EvaluationFailure, SpecificationEvaluator, State, SuccessorPolicy};

use crate::error::ErrorKind;
use crate::evaluate::{Evaluator, RuntimeState};
use crate::lower::Refusal;

/// A part of TLA+ that earnest can't evaluate yet, though TLC can.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsupported {
    message: String,
}

impl Unsupported {
    /// What earnest can't evaluate, and where.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for Unsupported {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Unsupported {}

/// Checks a spec's `ASSUME`s as TLC does at startup, and gives the lines TLC prints.
///
/// TLC stops at the first assumption that fails, and so does this.
///
/// # Errors
///
/// Gives [`Unsupported`] when the spec uses a part of TLA+ that earnest can't evaluate yet.
pub fn check_assumptions(
    specification: &Specification,
    config: &Config,
) -> Result<Vec<String>, Unsupported> {
    let mut table = InternTable::new();
    let program = match lower::lower(specification, config, &mut table, Strategy::BreadthFirst) {
        Ok(lowered) => lowered,
        Err(Refusal::Tlc(lines)) => return Ok(lines),
        Err(Refusal::Unsupported(message)) => return Err(Unsupported { message }),
    };
    let mut printed = Vec::new();
    let mut definition_values = HashMap::new();
    let mut runtime = Box::new(RuntimeState::new());
    let mut evaluator = Evaluator::new(
        &program,
        &mut table,
        &mut printed,
        &mut definition_values,
        &mut runtime,
    );
    let mut lines = Vec::new();
    for assumption in &program.assumptions {
        let outcome = evaluator.assumption(&assumption.body);
        for printed in evaluator.take_printed() {
            lines.extend(printed.lines().map(str::to_owned));
        }
        let location = evaluator.location_span(&assumption.body, assumption.end);
        match outcome {
            Ok(true) => {}
            Ok(false) => {
                lines.push(format!("Error: Assumption {location} is false."));
                break;
            }
            Err(error) if error.kind == ErrorKind::Unsupported => {
                return Err(Unsupported {
                    message: error.message().to_owned(),
                });
            }
            Err(error) => {
                lines.push(format!("Error: Evaluating assumption {location} failed."));
                lines.extend(error.message().lines().map(str::to_owned));
                break;
            }
        }
    }
    Ok(lines)
}
