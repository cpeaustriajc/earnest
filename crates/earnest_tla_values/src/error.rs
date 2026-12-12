use std::fmt;

/// An error TLC stops with while it compares, normalizes or prints values, with TLC's message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValueError {
    message: String,
    raised_by_override: bool,
    unsupported: bool,
}

impl ValueError {
    pub(crate) fn new(message: String) -> Self {
        Self {
            message,
            unsupported: false,
            raised_by_override: false,
        }
    }

    /// An operation the checker cannot decide on a symbolic value.
    pub fn unsupported(message: String) -> Self {
        Self {
            message,
            raised_by_override: false,
            unsupported: true,
        }
    }

    /// An error computing the body of a symbolic value.
    pub fn evaluation(message: String) -> Self {
        Self::new(message)
    }

    /// Whether the operation needs support beyond the current evaluator.
    #[must_use]
    pub fn is_unsupported(&self) -> bool {
        self.unsupported
    }

    /// An error a standard module's Java code raises, such as asking whether a string is in
    /// `Nat`. TLC reports these differently from its other errors in some places.
    pub(crate) fn from_override(message: String) -> Self {
        Self {
            message,
            unsupported: false,
            raised_by_override: true,
        }
    }

    /// Whether a standard module's Java code raised the error rather than TLC's own checks.
    #[must_use]
    pub fn is_raised_by_override(&self) -> bool {
        self.raised_by_override
    }

    /// TLC's message for the error, word for word.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ValueError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ValueError {}
