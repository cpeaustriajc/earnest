use std::fmt;

/// Why a module can't be read, at the place it was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// What is wrong.
    pub message: String,
    /// The module the place is in, or empty when the text read has one module only.
    pub module: String,
    /// Counted from 1.
    pub line: usize,
    /// Counted from 1 along the line, in characters.
    pub column: usize,
}

impl Problem {
    pub(crate) fn at(message: impl Into<String>, place: crate::Place) -> Self {
        Self {
            message: message.into(),
            module: String::new(),
            line: place.line,
            column: place.column,
        }
    }

    pub(crate) fn in_module(mut self, module: &str) -> Self {
        if self.module.is_empty() {
            module.clone_into(&mut self.module);
        }
        self
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.module.is_empty() {
            write!(formatter, "{} ", self.module)?;
        }
        write!(formatter, "{}:{} {}", self.line, self.column, self.message)
    }
}
