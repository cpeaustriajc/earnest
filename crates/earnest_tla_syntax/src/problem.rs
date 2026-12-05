use std::fmt;

/// Why a module can't be read, at the place it was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// What is wrong.
    pub message: String,
    /// Counted from 1.
    pub line: usize,
    /// Counted from 1 along the line, in characters.
    pub column: usize,
}

impl Problem {
    pub(crate) fn at(message: impl Into<String>, place: crate::Place) -> Self {
        Self {
            message: message.into(),
            line: place.line,
            column: place.column,
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}:{} {}", self.line, self.column, self.message)
    }
}
