//! TLA+ expressions evaluated as TLC 1.8.0 evaluates them, with TLC's values and TLC's messages.
//!
//! This first part evaluates a spec's constant definitions and its `ASSUME`s, the work TLC does
//! before it computes any state.

mod built_in;
mod error;
mod evaluate;
mod lower;
mod program;
mod sets;

use std::fmt;

use earnest_tla_syntax::{Config, Specification};
use earnest_tla_values::InternTable;

use crate::error::ErrorKind;
use crate::evaluate::Evaluator;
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

/// Checks a spec's assumptions as TLC checks them when it starts, and gives the lines TLC
/// prints: what `Print` and `PrintT` print, then TLC's error when an assumption is false or
/// can't be evaluated.
///
/// The constants take their values from the configuration. TLC stops at the first assumption
/// that fails, and so does this.
///
/// # Errors
///
/// Gives [`Unsupported`] when the spec uses a part of TLA+ that earnest can't evaluate yet.
pub fn check_assumptions(
    specification: &Specification,
    config: &Config,
) -> Result<Vec<String>, Unsupported> {
    let mut table = InternTable::new();
    let program = match lower::lower(specification, config, &mut table) {
        Ok(lowered) => lowered,
        Err(Refusal::Tlc(lines)) => return Ok(lines),
        Err(Refusal::Unsupported(message)) => return Err(Unsupported { message }),
    };
    let mut evaluator = Evaluator::new(&program, &mut table);
    let mut lines = Vec::new();
    for assumption in &program.assumptions {
        let outcome = evaluator.assumption(&assumption.body);
        lines.extend(evaluator.take_printed());
        let location = evaluator.location(&assumption.body);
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
