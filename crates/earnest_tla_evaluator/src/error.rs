use std::fmt;

use earnest_tla_values::ValueError;

/// An error TLC stops with while it evaluates an expression, with TLC's message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EvaluationError {
    message: String,
    pub(crate) kind: ErrorKind,
}

/// Which errors a Java override wraps in a message naming its method: only assertions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ErrorKind {
    Evaluation,
    MissingState,
    IncompleteSuccessor {
        action: Option<usize>,
        multiple: bool,
    },
    UnavailableRegister,
    Assertion,
    FailedAssert,
    Unsupported,
}

impl EvaluationError {
    pub(crate) fn evaluation(message: String) -> Self {
        Self {
            message,
            kind: ErrorKind::Evaluation,
        }
    }

    pub(crate) fn failed_assert(message: String) -> Self {
        Self {
            message,
            kind: ErrorKind::FailedAssert,
        }
    }

    pub(crate) fn assertion(message: String) -> Self {
        Self {
            message,
            kind: ErrorKind::Assertion,
        }
    }

    pub(crate) fn unavailable_register(message: String) -> Self {
        Self {
            message,
            kind: ErrorKind::UnavailableRegister,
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
        let message = error.message().to_owned();
        if error.is_unsupported() {
            return Self::unsupported(message);
        }
        if error.is_raised_by_override() {
            return Self::evaluation(message);
        }
        Self::assertion(message)
    }
}

impl fmt::Display for EvaluationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for EvaluationError {}
