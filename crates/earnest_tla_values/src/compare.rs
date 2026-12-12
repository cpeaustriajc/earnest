use std::cmp::Ordering;
use std::rc::Rc;

use crate::convert::{interval_as_set, tuple_as_function};
use crate::error::ValueError;
use crate::value::{
    FunctionDomain, FunctionValue, InfiniteSet, Interval, LazySet, ModelValue, RecordValue,
    SetValue, Value,
};

impl Value {
    /// Compares two values as TLC's `compareTo` does, which decides the order of sets, of
    /// function domains and of `CHOOSE`.
    ///
    /// TLC asks the left value, so the order of the two matters for the errors: an integer
    /// compared with a set fails as an integer, a set compared with an integer fails as a set.
    /// A tuple, a record and a function compare as functions when their domains allow it.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when the two values are of kinds TLC doesn't compare, such as an
    /// integer and a string, or when a set, record or function in them can't be normalized.
    pub fn compare(&self, other: &Value) -> Result<Ordering, ValueError> {
        match self {
            Value::Boolean(left) => match other {
                Value::Boolean(right) => Ok(left.cmp(right)),
                _ => compare_with_other_kind(self, other, "boolean", "non-boolean"),
            },
            Value::Integer(left) => match other {
                Value::Integer(right) => Ok(left.cmp(right)),
                _ => compare_with_other_kind(self, other, "integer", "non-integer"),
            },
            Value::String(left) => match other {
                Value::String(right) => Ok(left.cmp(right)),
                _ => compare_with_other_kind(self, other, "string", "non-string"),
            },
            Value::Model(model) => compare_model(model, self, other),
            Value::Set(set) => compare_set(set, self, other),
            Value::Interval(interval) => compare_interval(*interval, other),
            Value::Tuple(elements) => compare_tuple(elements, other),
            Value::Record(record) => compare_record(record, self, other),
            Value::Function(function) => compare_function(function, self, other),
            Value::DeferredFunction(_) | Value::DeferredFilter(_) => {
                self.equals(other).map(|_| Ordering::Equal)
            }
            Value::Infinite(_) | Value::Sequences(_) => compare_overridden(self, other),
            Value::Lazy(lazy) => compare_lazy(lazy, self, other),
        }
    }

    /// Whether two values are equal, as TLC's `equals` decides it for `=`, `#` and `\in`.
    ///
    /// A value of one kind is never silently unequal to a value of another: TLC stops with an
    /// error, apart from an untyped model value, which is unequal to every other value.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when the two values are of kinds TLC doesn't compare, or when a set,
    /// record or function in them can't be normalized.
    pub fn equals(&self, other: &Value) -> Result<bool, ValueError> {
        match self {
            Value::Boolean(left) => match other {
                Value::Boolean(right) => Ok(left == right),
                _ => equals_other_kind(self, other, "compare equality of boolean", "non-boolean"),
            },
            Value::Integer(left) => match other {
                Value::Integer(right) => Ok(left == right),
                _ => equals_other_kind(self, other, "check equality of integer", "non-integer"),
            },
            Value::String(left) => match other {
                Value::String(right) => Ok(left == right),
                _ => equals_other_kind(self, other, "check equality of string", "non-string"),
            },
            Value::Model(model) => equals_model(model, self, other),
            Value::Set(set) => equals_set(set, self, other),
            Value::Interval(interval) => equals_interval(*interval, other),
            Value::Tuple(elements) => equals_tuple(elements, other),
            Value::Record(record) => equals_record(record, self, other),
            Value::Function(function) => equals_function(function, self, other),
            Value::DeferredFunction(_) | Value::DeferredFilter(_) => match (self, other) {
                (Value::DeferredFunction(left), Value::DeferredFunction(right))
                | (Value::DeferredFilter(left), Value::DeferredFilter(right))
                    if Rc::ptr_eq(left, right) =>
                {
                    Ok(true)
                }
                _ => Err(ValueError::new(
                    "Cannot decide equality over a non-enumerable domain".to_owned(),
                )),
            },
            Value::Infinite(_) | Value::Sequences(_) => {
                Ok(compare_overridden(self, other)? == Ordering::Equal)
            }
            Value::Lazy(lazy) => equals_lazy(lazy, self, other),
        }
    }
}

fn error(message: String) -> ValueError {
    ValueError::new(message)
}

fn shown(value: &Value) -> Result<String, ValueError> {
    value.describe()
}

fn compare_with_other_kind(
    value: &Value,
    other: &Value,
    kind: &str,
    other_kind: &str,
) -> Result<Ordering, ValueError> {
    if let Value::Model(model) = other {
        return model_compared_by_other(model, value);
    }
    Err(error(format!(
        "Attempted to compare {kind} {} with {other_kind}:\n{}",
        shown(value)?,
        shown(other)?
    )))
}

fn equals_other_kind(
    value: &Value,
    other: &Value,
    attempt: &str,
    other_kind: &str,
) -> Result<bool, ValueError> {
    if let Value::Model(model) = other {
        return model_equaled_by_other(model, value);
    }
    Err(error(format!(
        "Attempted to {attempt} {} with {other_kind}:\n{}",
        shown(value)?,
        shown(other)?
    )))
}

fn model_compared_by_other(model: &ModelValue, other: &Value) -> Result<Ordering, ValueError> {
    if model.kind().is_some() {
        return Err(error(format!(
            "Attempted to compare the typed model value {} and the non-model value\n{}",
            model.name(),
            shown(other)?
        )));
    }
    Ok(Ordering::Greater)
}

fn model_equaled_by_other(model: &ModelValue, other: &Value) -> Result<bool, ValueError> {
    if model.kind().is_some() {
        return Err(error(format!(
            "Attempted to check equality of the typed model value {} and the non-model value\n{}",
            model.name(),
            shown(other)?
        )));
    }
    Ok(false)
}

fn compare_model(model: &ModelValue, value: &Value, other: &Value) -> Result<Ordering, ValueError> {
    let Some(kind) = model.kind() else {
        return match other {
            Value::Model(other_model) => Ok(model.name().cmp(other_model.name())),
            _ => Ok(Ordering::Less),
        };
    };
    if let Value::Model(other_model) = other {
        let other_kind = other_model.kind();
        if other_kind == Some(kind) || other_kind.is_none() {
            return Ok(model.name().cmp(other_model.name()));
        }
        return Err(error(format!(
            "Attempted to compare the differently-typed model values {} and {}",
            shown(value)?,
            shown(other)?
        )));
    }
    Err(error(format!(
        "Attempted to compare the typed model value {} and non-model value\n{}",
        shown(value)?,
        shown(other)?
    )))
}

fn equals_model(model: &ModelValue, value: &Value, other: &Value) -> Result<bool, ValueError> {
    let Some(kind) = model.kind() else {
        return match other {
            Value::Model(other_model) => Ok(model.name() == other_model.name()),
            _ => Ok(false),
        };
    };
    if let Value::Model(other_model) = other {
        let other_kind = other_model.kind();
        if other_kind == Some(kind) || other_kind.is_none() {
            return Ok(model.name() == other_model.name());
        }
        return Err(error(format!(
            "Attempted to check equality of the differently-typed model values {} and {}",
            shown(value)?,
            shown(other)?
        )));
    }
    Err(error(format!(
        "Attempted to check equality of typed model value {} and non-model value\n{}",
        shown(value)?,
        shown(other)?
    )))
}

fn compare_set(set: &Rc<SetValue>, value: &Value, other: &Value) -> Result<Ordering, ValueError> {
    let Some(other_set) = other.enumerated()? else {
        if let Value::Model(model) = other {
            return model_compared_by_other(model, value);
        }
        return Err(error(format!(
            "Attempted to compare the set {} with the value:\n{}",
            shown(value)?,
            shown(other)?
        )));
    };
    let set = set.normalized()?;
    let other_set = other_set.normalized()?;
    let size_order = set.elements.len().cmp(&other_set.elements.len());
    if size_order != Ordering::Equal {
        return Ok(size_order);
    }
    compare_each(&set.elements, &other_set.elements)
}

fn equals_set(set: &Rc<SetValue>, value: &Value, other: &Value) -> Result<bool, ValueError> {
    let Some(other_set) = other.enumerated()? else {
        if let Value::Model(model) = other {
            return model_equaled_by_other(model, value);
        }
        return Err(error(format!(
            "Attempted to check equality of the set {} with the value:\n{}",
            shown(value)?,
            shown(other)?
        )));
    };
    let set = set.normalized()?;
    let other_set = other_set.normalized()?;
    if set.elements.len() != other_set.elements.len() {
        return Ok(false);
    }
    equals_each(&set.elements, &other_set.elements)
}

fn compare_interval(interval: Interval, other: &Value) -> Result<Ordering, ValueError> {
    if let Value::Interval(other_interval) = other {
        let size_order = interval.size().cmp(&other_interval.size());
        if size_order != Ordering::Equal {
            return Ok(size_order);
        }
        if interval.size() == 0 {
            return Ok(Ordering::Equal);
        }
        return Ok(interval.low.cmp(&other_interval.low));
    }
    Value::Set(interval_as_set(interval)).compare(other)
}

fn equals_interval(interval: Interval, other: &Value) -> Result<bool, ValueError> {
    if let Value::Interval(other_interval) = other {
        if interval.size() == 0 {
            return Ok(other_interval.size() == 0);
        }
        return Ok(interval == *other_interval);
    }
    Value::Set(interval_as_set(interval)).equals(other)
}

fn compare_tuple(elements: &Rc<[Value]>, other: &Value) -> Result<Ordering, ValueError> {
    let Some(other_elements) = other.as_tuple() else {
        return Value::Function(tuple_as_function(elements)).compare(other);
    };
    let length_order = elements.len().cmp(&other_elements.len());
    if length_order != Ordering::Equal {
        return Ok(length_order);
    }
    compare_each(elements, &other_elements)
}

fn equals_tuple(elements: &Rc<[Value]>, other: &Value) -> Result<bool, ValueError> {
    let Some(other_elements) = other.as_tuple() else {
        return Value::Function(tuple_as_function(elements)).equals(other);
    };
    if elements.len() != other_elements.len() {
        return Ok(false);
    }
    equals_each(elements, &other_elements)
}

fn compare_record(
    record: &Rc<RecordValue>,
    value: &Value,
    other: &Value,
) -> Result<Ordering, ValueError> {
    if let Value::Tuple(elements) = other
        && record.names.len() != elements.len()
    {
        return Ok(record.names.len().cmp(&elements.len()));
    }
    let Some(other_record) = other.as_record()? else {
        if let Value::Model(model) = other {
            return model_compared_by_other(model, value);
        }
        return Err(error(format!(
            "Attempted to compare record:\n{}\nwith non-record\n{}",
            shown(value)?,
            shown(other)?
        )));
    };
    let record = record.normalized()?;
    let other_record = other_record.normalized()?;
    let length_order = record.names.len().cmp(&other_record.names.len());
    if length_order != Ordering::Equal {
        return Ok(length_order);
    }
    let names_order = record.names.cmp(&other_record.names);
    if names_order != Ordering::Equal {
        return Ok(names_order);
    }
    compare_each(&record.values, &other_record.values)
}

fn equals_record(
    record: &Rc<RecordValue>,
    value: &Value,
    other: &Value,
) -> Result<bool, ValueError> {
    if let Value::Tuple(elements) = other
        && record.names.len() != elements.len()
    {
        return Ok(false);
    }
    let Some(other_record) = other.as_record()? else {
        if let Value::Model(model) = other {
            return model_equaled_by_other(model, value);
        }
        return Err(error(format!(
            "Attempted to check equality of record:\n{}\nwith non-record\n{}",
            shown(value)?,
            shown(other)?
        )));
    };
    let record = record.normalized()?;
    let other_record = other_record.normalized()?;
    if record.names != other_record.names {
        return Ok(false);
    }
    equals_each(&record.values, &other_record.values)
}

fn compare_function(
    function: &Rc<FunctionValue>,
    value: &Value,
    other: &Value,
) -> Result<Ordering, ValueError> {
    let Some(other_function) = other.as_function()? else {
        if let Value::Model(model) = other {
            return model_compared_by_other(model, value);
        }
        return Err(error(format!(
            "Attempted to compare the function {} with the value:\n{}",
            shown(value)?,
            shown(other)?
        )));
    };
    let function = function.normalized()?;
    let other_function = other_function.normalized()?;
    let size_order = function.values.len().cmp(&other_function.values.len());
    if size_order != Ordering::Equal {
        return Ok(size_order);
    }
    match &function.domain {
        FunctionDomain::Interval(interval) => {
            compare_interval_function(*interval, &function, &other_function)
        }
        FunctionDomain::Listed(domain) => {
            compare_listed_function(domain, &function, &other_function)
        }
    }
}

fn compare_interval_function(
    interval: Interval,
    function: &FunctionValue,
    other: &FunctionValue,
) -> Result<Ordering, ValueError> {
    if function.values.is_empty() {
        return Ok(Ordering::Equal);
    }
    match &other.domain {
        FunctionDomain::Interval(other_interval) => {
            let low_order = interval.low.cmp(&other_interval.low);
            if low_order != Ordering::Equal {
                return Ok(low_order);
            }
        }
        FunctionDomain::Listed(other_domain) => {
            for (index, element) in other_domain.iter().enumerate() {
                let Value::Integer(integer) = element else {
                    return Err(error(format!(
                        "Attempted to compare integer with non-integer:\n{}.",
                        shown(element)?
                    )));
                };
                let order = interval.element(index).cmp(&i64::from(*integer));
                if order != Ordering::Equal {
                    return Ok(order);
                }
            }
        }
    }
    compare_each(&function.values, &other.values)
}

fn compare_listed_function(
    domain: &[Value],
    function: &FunctionValue,
    other: &FunctionValue,
) -> Result<Ordering, ValueError> {
    match &other.domain {
        FunctionDomain::Interval(other_interval) => {
            for (index, element) in domain.iter().enumerate() {
                let Value::Integer(integer) = element else {
                    return Err(error(format!(
                        "Attempted to compare integer with non-integer\n{}.",
                        shown(element)?
                    )));
                };
                let order = i64::from(*integer).cmp(&other_interval.element(index));
                if order != Ordering::Equal {
                    return Ok(order);
                }
            }
        }
        FunctionDomain::Listed(other_domain) => {
            let domain_order = compare_each(domain, other_domain)?;
            if domain_order != Ordering::Equal {
                return Ok(domain_order);
            }
        }
    }
    compare_each(&function.values, &other.values)
}

fn equals_function(
    function: &Rc<FunctionValue>,
    value: &Value,
    other: &Value,
) -> Result<bool, ValueError> {
    let Some(other_function) = other.as_function()? else {
        if let Value::Model(model) = other {
            return model_equaled_by_other(model, value);
        }
        return Err(error(format!(
            "Attempted to check equality of the function {} with the value:\n{}",
            shown(value)?,
            shown(other)?
        )));
    };
    let function = function.normalized()?;
    let other_function = other_function.normalized()?;
    let domains_equal = match (&function.domain, &other_function.domain) {
        (FunctionDomain::Interval(interval), FunctionDomain::Interval(other_interval)) => {
            equals_interval(*interval, &Value::Interval(*other_interval))?
        }
        (FunctionDomain::Interval(interval), FunctionDomain::Listed(other_domain)) => {
            other_domain.len() == interval.size()
                && listed_domain_is_interval(other_domain, *interval)?
        }
        (FunctionDomain::Listed(domain), FunctionDomain::Interval(other_interval)) => {
            function.values.len() == other_function.values.len()
                && listed_domain_is_interval(domain, *other_interval)?
        }
        (FunctionDomain::Listed(domain), FunctionDomain::Listed(other_domain)) => {
            function.values.len() == other_function.values.len()
                && equals_each(domain, other_domain)?
        }
    };
    if !domains_equal {
        return Ok(false);
    }
    equals_each(&function.values, &other_function.values)
}

fn listed_domain_is_interval(domain: &[Value], interval: Interval) -> Result<bool, ValueError> {
    for (index, element) in domain.iter().enumerate() {
        let Value::Integer(integer) = element else {
            return Err(error(format!(
                "Attempted to compare an integer with non-integer:\n{}.",
                shown(element)?
            )));
        };
        if i64::from(*integer) != interval.element(index) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `Nat`, `Int`, `STRING` or `Seq(S)` compared as TLC's Java classes for them compare.
fn compare_overridden(value: &Value, other: &Value) -> Result<Ordering, ValueError> {
    if !matches!(other, Value::Infinite(_) | Value::Sequences(_)) {
        if let Value::Model(_) = other {
            return Ok(Ordering::Greater);
        }
        return Err(error(format!(
            "Attempted to compare overridden value {} with non-overridden value:\n{}",
            shown(value)?,
            shown(other)?
        )));
    }
    let order = match (value, other) {
        (Value::Infinite(set), Value::Infinite(other_set)) => match (set, other_set) {
            (InfiniteSet::Naturals, InfiniteSet::Naturals)
            | (InfiniteSet::Integers, InfiniteSet::Integers)
            | (InfiniteSet::Strings, InfiniteSet::Strings) => Some(Ordering::Equal),
            (InfiniteSet::Naturals, InfiniteSet::Integers) => Some(Ordering::Less),
            (InfiniteSet::Integers, InfiniteSet::Naturals) => Some(Ordering::Greater),
            _ => None,
        },
        (Value::Sequences(range), Value::Sequences(other_range)) => {
            Some(range.compare(other_range)?)
        }
        _ => None,
    };
    if let Some(order) = order {
        return Ok(order);
    }
    Err(ValueError::from_override(format!(
        "Attempted to compare {} with the value\n{}",
        shown(value)?,
        shown(other)?
    )))
}

/// A lazy set compares as its elements, but `SUBSET S` with `SUBSET T` compares `S` with `T`.
fn compare_lazy(lazy: &LazySet, value: &Value, other: &Value) -> Result<Ordering, ValueError> {
    if let (LazySet::PowerSet(base), Value::Lazy(other_lazy)) = (lazy, other)
        && let LazySet::PowerSet(other_base) = other_lazy.as_ref()
    {
        return base.compare(other_base);
    }
    listed(lazy, value)?.compare(other)
}

/// A lazy set equals by its elements, but two of one kind compare the sets that make them.
fn equals_lazy(lazy: &LazySet, value: &Value, other: &Value) -> Result<bool, ValueError> {
    let Value::Lazy(other_lazy) = other else {
        return listed(lazy, value)?.equals(other);
    };
    match (lazy, other_lazy.as_ref()) {
        (LazySet::PowerSet(base), LazySet::PowerSet(other_base)) => base.equals(other_base),
        (
            LazySet::Functions { domain, range },
            LazySet::Functions {
                domain: other_domain,
                range: other_range,
            },
        ) => {
            let unit = domain.is_empty_set()?;
            let other_unit = other_domain.is_empty_set()?;
            if unit || other_unit {
                return Ok(unit == other_unit);
            }
            let empty = range.is_empty_set()?;
            let other_empty = other_range.is_empty_set()?;
            if empty || other_empty {
                return Ok(empty == other_empty);
            }
            Ok(domain.equals(other_domain)? && range.equals(other_range)?)
        }
        (
            LazySet::Records { names, sets },
            LazySet::Records {
                names: other_names,
                sets: other_sets,
            },
        ) => {
            let empty = value.is_empty_set()?;
            if empty {
                return other.is_empty_set();
            }
            if other.is_empty_set()? {
                return Ok(false);
            }
            if names != other_names {
                return Ok(false);
            }
            equals_each(sets, other_sets)
        }
        (LazySet::Product(sets), LazySet::Product(other_sets)) => {
            let empty = value.is_empty_set()?;
            if empty {
                return other.is_empty_set();
            }
            if other.is_empty_set()? {
                return Ok(false);
            }
            if sets.len() != other_sets.len() {
                return Ok(false);
            }
            equals_each(sets, other_sets)
        }
        (LazySet::Records { names, .. }, LazySet::Product(sets))
        | (LazySet::Product(sets), LazySet::Records { names, .. })
            if !names.is_empty() || !sets.is_empty() =>
        {
            Ok(value.is_empty_set()? && other.is_empty_set()?)
        }
        _ => listed(lazy, value)?.equals(other),
    }
}

fn listed(lazy: &LazySet, value: &Value) -> Result<Value, ValueError> {
    Ok(Value::Set(crate::sets::listed_lazy(lazy, value)?))
}

fn compare_each(values: &[Value], other_values: &[Value]) -> Result<Ordering, ValueError> {
    for (value, other_value) in values.iter().zip(other_values) {
        let order = value.compare(other_value)?;
        if order != Ordering::Equal {
            return Ok(order);
        }
    }
    Ok(Ordering::Equal)
}

fn equals_each(values: &[Value], other_values: &[Value]) -> Result<bool, ValueError> {
    for (value, other_value) in values.iter().zip(other_values) {
        if !value.equals(other_value)? {
            return Ok(false);
        }
    }
    Ok(true)
}
