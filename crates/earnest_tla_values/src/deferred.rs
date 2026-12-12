use crate::{Value, ValueError};
use std::rc::Rc;

type Body = dyn Fn(&Value) -> Result<Value, ValueError>;

/// A function or predicate whose domain cannot be listed. Applications compute
/// only the requested result and never use the closure's address as a state key.
#[derive(Clone)]
pub struct Deferred {
    pub(crate) changes: Vec<(Value, Value)>,
    domain: Value,
    pub(crate) binder: String,
    pub(crate) location: String,
    body: Rc<Body>,
}

impl std::fmt::Debug for Deferred {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Deferred")
            .field("domain", &self.domain)
            .finish_non_exhaustive()
    }
}

impl Deferred {
    /// Retains the domain and the computation for a single argument.
    pub fn new(
        domain: Value,
        binder: String,
        location: String,
        body: impl Fn(&Value) -> Result<Value, ValueError> + 'static,
    ) -> Self {
        Self {
            domain,
            binder,
            location,
            changes: Vec::new(),
            body: Rc::new(body),
        }
    }

    /// Returns the set over which the expression was bound.
    #[must_use]
    pub fn domain(&self) -> &Value {
        &self.domain
    }

    /// Copies a function with the result for an existing argument replaced.
    ///
    /// # Errors
    ///
    /// Reports a comparison failure when matching earlier changes.
    pub fn updated(&self, key: &Value, value: Value) -> Result<Self, ValueError> {
        let mut updated = self.clone();
        for (argument, result) in &mut updated.changes {
            if argument.equals(key)? {
                *result = value;
                return Ok(updated);
            }
        }
        updated.changes.push((key.clone(), value));
        Ok(updated)
    }

    /// Computes the body for an argument, or returns None outside the domain.
    ///
    /// # Errors
    ///
    /// Reports a failed domain test or an error evaluating the body.
    pub fn select(&self, argument: &Value) -> Result<Option<Value>, ValueError> {
        if self.domain.contains(argument)? {
            for (key, result) in &self.changes {
                if key.equals(argument)? {
                    return Ok(Some(result.clone()));
                }
            }
            (self.body)(argument).map(Some)
        } else {
            Ok(None)
        }
    }
}
