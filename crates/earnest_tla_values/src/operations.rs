use std::rc::Rc;

use crate::error::ValueError;
use crate::value::{LazySet, SetValue, Value};

type Answer<T> = Result<T, ValueError>;

impl Value {
    /// Whether TLC computes `\cup`, `\cap` and `\` at once: for a listed set or an interval.
    #[must_use]
    pub fn is_reducible(&self) -> bool {
        matches!(self, Value::Set(_) | Value::Interval(_))
    }

    /// `self \cup other`, listed when either set can be, as TLC computes it.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when an element of one set can't be compared with the other's.
    pub fn union(&self, other: &Value) -> Answer<Value> {
        if self.is_reducible() {
            return reducible_union(self, other);
        }
        if other.is_reducible() {
            return reducible_union(other, self);
        }
        Ok(lazy(LazySet::Union(self.clone(), other.clone())))
    }

    /// `self \cap other`, listed when either set can be, as TLC computes it.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when an element of one set can't be looked up in the other.
    pub fn intersection(&self, other: &Value) -> Answer<Value> {
        if self.is_reducible() {
            return kept_elements(self, other, Keep::Inside);
        }
        if other.is_reducible() {
            return kept_elements(other, self, Keep::Inside);
        }
        Ok(lazy(LazySet::Intersection(self.clone(), other.clone())))
    }

    /// `self \ other`, listed when `self` can be, as TLC computes it.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when an element of `self` can't be looked up in `other`.
    pub fn difference(&self, other: &Value) -> Answer<Value> {
        if self.is_reducible() {
            return kept_elements(self, other, Keep::Outside);
        }
        Ok(lazy(LazySet::Difference(self.clone(), other.clone())))
    }

    /// `UNION self`, listed when `self` and each of its elements are sets given by their
    /// elements, as TLC computes it.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when two elements can't be compared.
    pub fn big_union(&self) -> Answer<Value> {
        let Value::Set(sets) = self else {
            return Ok(lazy(LazySet::BigUnion(self.clone())));
        };
        let all_listed = sets
            .elements
            .iter()
            .all(|element| matches!(element, Value::Set(_)));
        if !all_listed {
            return Ok(lazy(LazySet::BigUnion(self.clone())));
        }
        let mut joined = Rc::new(SetValue::new(Vec::new()));
        for member_set in &sets.elements {
            let Value::Set(member_set) = member_set else {
                continue;
            };
            for element in &member_set.elements {
                if !Value::Set(Rc::clone(&joined)).contains(element)? {
                    Rc::make_mut(&mut joined).elements.push(element.clone());
                }
            }
        }
        Ok(Value::Set(joined))
    }

    /// `SUBSET self`, kept lazy as TLC keeps it.
    #[must_use]
    pub fn power_set(&self) -> Value {
        lazy(LazySet::PowerSet(self.clone()))
    }

    /// `self \subseteq other` as TLC decides it, `SUBSET S` against `SUBSET T` as `S` against `T`.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when an element can't be looked up in `other`.
    pub fn is_subset_of(&self, other: &Value) -> Answer<bool> {
        if let (Value::Lazy(left), Value::Lazy(right)) = (self, other)
            && let (LazySet::PowerSet(base), LazySet::PowerSet(other_base)) =
                (left.as_ref(), right.as_ref())
            && base.is_enumerable()
        {
            return base.is_subset_of(other_base);
        }
        if let Value::Lazy(lazy) = self
            && matches!(
                lazy.as_ref(),
                LazySet::Functions { .. } | LazySet::Product(_) | LazySet::Records { .. }
            )
            && self.is_empty_set()?
        {
            return Ok(true);
        }
        for element in self.enumerate()? {
            if !other.contains(&element)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Which elements an intersection or a difference keeps.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keep {
    Inside,
    Outside,
}

fn lazy(set: LazySet) -> Value {
    Value::Lazy(Rc::new(set))
}

/// The elements of a reducible set as they are kept, with whether they are kept in order.
fn kept_as_is(set: &Value) -> (Vec<Value>, bool) {
    match set {
        Value::Set(set) => (set.elements.clone(), set.normalized),
        Value::Interval(interval) => (interval.elements(), true),
        _ => (Vec::new(), false),
    }
}

fn reducible_union(set: &Value, other: &Value) -> Answer<Value> {
    if set.is_empty_set()? {
        return Ok(other.clone());
    }
    if !other.is_reducible() {
        return Ok(lazy(LazySet::Union(set.clone(), other.clone())));
    }
    let (mut joined, _) = kept_as_is(set);
    for element in other.enumerate()? {
        if !set.contains(&element)? {
            joined.push(element);
        }
    }
    Ok(Value::Set(Rc::new(SetValue::new(joined))))
}

/// The elements of `set` that are in `other`, or that are not, in the order `set` keeps them.
fn kept_elements(set: &Value, other: &Value, keep: Keep) -> Answer<Value> {
    let (elements, normalized) = kept_as_is(set);
    let mut kept = Vec::new();
    for element in elements {
        let inside = other.contains(&element)?;
        if inside == (keep == Keep::Inside) {
            kept.push(element);
        }
    }
    Ok(Value::Set(Rc::new(SetValue {
        elements: kept,
        normalized,
    })))
}
