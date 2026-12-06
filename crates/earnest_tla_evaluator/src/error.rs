use std::fmt;

use earnest_tla_values::ValueError;

/// An error TLC stops with while it evaluates an expression, with TLC's message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EvaluationError {
    message: String,
    pub(crate) kind: ErrorKind,
}

/// TLC throws two kinds of error, and an operator TLC implements in Java passes one on as it is
/// while it wraps the other in a message that names the Java method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ErrorKind {
    Evaluation,
    Assertion,
    Unsupported,
}

impl EvaluationError {
    pub(crate) fn evaluation(message: String) -> Self {
        Self {
            message,
            kind: ErrorKind::Evaluation,
        }
    }

    pub(crate) fn assertion(message: String) -> Self {
        Self {
            message,
            kind: ErrorKind::Assertion,
        }
    }

    pub(crate) fn unsupported(message: String) -> Self {
        Self {
            message,
            kind: ErrorKind::Unsupported,
        }
    }

    /// TLC's message for the error, word for word.
    #[must_use]
    pub(crate) fn message(&self) -> &str {
        &self.message
    }
}

impl From<ValueError> for EvaluationError {
    fn from(error: ValueError) -> Self {
        Self::assertion(error.message().to_owned())
    }
}

impl fmt::Display for EvaluationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for EvaluationError {}
