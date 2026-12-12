use crate::{FunctionDomain, LazySet, Value, ValueError};
use std::rc::Rc;

type Body = dyn Fn(&Value) -> Result<Value, ValueError>;

/// A function or predicate whose domain cannot be listed. Applications compute
/// only the requested result and never use the closure's address as a state key.
#[derive(Clone)]
pub struct Deferred {
    pub(crate) changes: Vec<(Value, Value)>,
    depth: usize,
    base_depth: usize,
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
    ///
    /// # Errors
    ///
    /// Rejects captures too deep to evaluate or drop safely.
    pub fn new(
        domain: Value,
        captures: Vec<Value>,
        binder: String,
        location: String,
        body: impl Fn(&Value, &[Value]) -> Result<Value, ValueError> + 'static,
    ) -> Result<Self, ValueError> {
        let depth = nesting(std::iter::once(&domain).chain(&captures))?;
        Ok(Self {
            depth,
            base_depth: depth,
            domain,
            binder,
            location,
            changes: Vec::new(),
            body: Rc::new(move |argument| body(argument, &captures)),
        })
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
        let mut position = None;
        for (index, (argument, _)) in self.changes.iter().enumerate() {
            if argument.equals(key)? {
                position = Some(index);
                break;
            }
        }
        if let Some(index) = position {
            updated.changes[index].1 = value;
        } else {
            updated.changes.push((key.clone(), value));
        }
        updated.depth = self.base_depth.max(nesting(
            updated
                .changes
                .iter()
                .flat_map(|(argument, result)| [argument, result]),
        )?);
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

fn nesting<'a>(values: impl Iterator<Item = &'a Value>) -> Result<usize, ValueError> {
    let mut pending = values.map(|value| (value, 1usize)).collect::<Vec<_>>();
    let mut maximum = 1;
    let mut remaining = 1_000_000usize;
    while let Some((value, level)) = pending.pop() {
        if level > 64 || remaining == 0 {
            return Err(ValueError::unsupported(
                "Deferred value nesting or capture size exceeds the evaluation limit".to_owned(),
            ));
        }
        remaining -= 1;
        let mut push = |item| {
            if pending.len() <= remaining {
                pending.push((item, level + 1));
            }
        };
        match value {
            Value::DeferredFunction(inner) | Value::DeferredFilter(inner) => {
                maximum = maximum.max(level + inner.depth);
            }
            Value::Sequences(base) => push(base),
            Value::Tuple(values) => values.iter().for_each(push),
            Value::Set(set) => set.elements().iter().for_each(push),
            Value::Record(record) => record.values().iter().for_each(push),
            Value::Function(function) => {
                if let FunctionDomain::Listed(keys) = function.domain() {
                    keys.iter().for_each(&mut push);
                }
                function.values().iter().for_each(push);
            }
            Value::Lazy(set) => match set.as_ref() {
                LazySet::PowerSet(base) | LazySet::BigUnion(base) => push(base),
                LazySet::Records { sets, .. } | LazySet::Product(sets) => {
                    sets.iter().for_each(push);
                }
                LazySet::Functions {
                    domain: left,
                    range: right,
                }
                | LazySet::Union(left, right)
                | LazySet::Difference(left, right)
                | LazySet::Intersection(left, right) => {
                    push(left);
                    push(right);
                }
            },
            Value::Interval(_)
            | Value::Infinite(_)
            | Value::Boolean(_)
            | Value::Integer(_)
            | Value::String(_)
            | Value::Model(_) => {}
        }
        if maximum > 64 {
            return Err(ValueError::unsupported(
                "Deferred value nesting exceeds the evaluation limit".to_owned(),
            ));
        }
    }
    Ok(maximum)
}
