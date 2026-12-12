use std::rc::Rc;

use earnest_tla_values::{FunctionDomain, FunctionValue, LazySet, SetValue, Value};

use crate::built_in::function_domain_values;
use crate::error::EvaluationError;

fn shown(value: &Value) -> Result<String, EvaluationError> {
    Ok(value.describe()?)
}

#[derive(Clone)]
pub(crate) enum Domain {
    Interval(earnest_tla_values::Interval),
    Listed(Rc<[Value]>),
    Subsets(Rc<Subsets>),
}

pub(crate) struct Subsets {
    elements: Vec<Value>,
    counts: Vec<Vec<usize>>,
}

impl Subsets {
    fn new(base: &Value) -> Result<Self, EvaluationError> {
        if u32::try_from(base.size()?).unwrap_or(u32::MAX) >= usize::BITS {
            return Err(EvaluationError::unsupported(
                "Power set length exceeds platform capacity".to_owned(),
            ));
        }
        let Some(listed) = base.enumerated()? else {
            return Err(EvaluationError::evaluation(format!(
                "Attempted to compute the value of an expression of form\nSUBSET S, but S is a non-enumerable value:\n{}",
                shown(base)?
            )));
        };
        let elements = listed.elements().to_vec();
        let mut counts = vec![vec![1usize]];
        for size in 1..=elements.len() {
            let mut row = vec![1; size + 1];
            for (position, pair) in counts[size - 1].windows(2).enumerate() {
                row[position + 1] = pair[0] + pair[1];
            }
            counts.push(row);
        }
        Ok(Self { elements, counts })
    }

    fn at(&self, mut index: usize) -> Value {
        let total = self.elements.len();
        let mut size = 0;
        while index >= self.counts[total][size] {
            index -= self.counts[total][size];
            size += 1;
        }
        let mut chosen = Vec::with_capacity(size);
        for (position, element) in self.elements.iter().enumerate() {
            if size == 0 {
                break;
            }
            let with_element = self.counts[total - position - 1][size - 1];
            if index < with_element {
                chosen.push(element.clone());
                size -= 1;
            } else {
                index -= with_element;
            }
        }
        Value::Set(Rc::new(SetValue::new(chosen)))
    }
}

impl Domain {
    pub(crate) fn new(set: &Value) -> Result<Self, EvaluationError> {
        match set {
            Value::Interval(interval) => {
                if interval.low == i32::MIN && interval.high == i32::MAX && usize::BITS < 33 {
                    return Err(EvaluationError::unsupported(
                        "Interval length exceeds platform capacity".to_owned(),
                    ));
                }
                Ok(Self::Interval(*interval))
            }
            Value::Lazy(lazy) if let LazySet::PowerSet(base) = lazy.as_ref() => {
                Ok(Self::Subsets(Rc::new(Subsets::new(base)?)))
            }
            _ => Ok(Self::Listed(set.enumerate()?.into())),
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Interval(interval) => interval.size(),
            Self::Listed(values) => values.len(),
            Self::Subsets(subsets) => 1 << subsets.elements.len(),
        }
    }

    pub(crate) fn at(&self, index: usize) -> Value {
        match self {
            Self::Interval(interval) => Value::Integer(
                interval
                    .low
                    .wrapping_add_unsigned(u32::try_from(index).unwrap_or(u32::MAX)),
            ),
            Self::Listed(values) => values[index].clone(),
            Self::Subsets(subsets) => subsets.at(index),
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = Value> {
        (0..self.len()).map(|index| self.at(index))
    }
}

/// The elements of a set in the order TLC goes through them.
pub(crate) fn elements(set: &Value) -> Result<Vec<Value>, EvaluationError> {
    Ok(set.enumerate()?)
}

/// Whether `element` is in `set`, asked as TLC asks each kind of set.
pub(crate) fn member(element: &Value, set: &Value) -> Result<bool, EvaluationError> {
    Ok(set.contains(element)?)
}

/// `left \subseteq right`, which TLC decides only for a set it can go through.
pub(crate) fn subset_of(left: &Value, right: &Value) -> Result<Value, EvaluationError> {
    if let Some(result) = sequence_subset(left, right)? {
        return Ok(result);
    }
    if !left.is_enumerable() {
        return Err(EvaluationError::evaluation(
            "Attempted to evaluate an expression of form S \\subseteq T, but S was not enumerable."
                .to_owned(),
        ));
    }
    Ok(Value::Boolean(left.is_subset_of(right)?))
}

pub(crate) fn domain(function: &Value) -> Result<Value, EvaluationError> {
    match function {
        Value::DeferredFunction(function) => Ok(function.domain().clone()),
        Value::Tuple(elements) => {
            let length = i32::try_from(elements.len()).unwrap_or(i32::MAX);
            Ok(Value::Interval(earnest_tla_values::Interval {
                low: 1,
                high: length,
            }))
        }
        Value::Record(record) => {
            let record = record.normalized()?;
            let names = record.names().iter().cloned().map(Value::String).collect();
            Ok(Value::Set(Rc::new(SetValue::new(names)).normalized()?))
        }
        Value::Function(function) => {
            if let FunctionDomain::Interval(interval) = function.domain() {
                return Ok(Value::Interval(*interval));
            }
            let function = function.normalized()?;
            let set = Rc::new(SetValue::new(function_domain_values(&function)));
            Ok(Value::Set(set.normalized()?))
        }
        _ => Err(EvaluationError::evaluation(format!(
            "Attempted to apply the operator DOMAIN to a non-function\n({})",
            shown(function)?
        ))),
    }
}

pub(crate) fn combine_functions(first: &Value, second: &Value) -> Result<Value, EvaluationError> {
    let Some(first_function) = first.as_function()? else {
        return Err(EvaluationError::evaluation(format!(
            "The first argument of @@ should be a function, but instead it is:\n{}",
            shown(first)?
        )));
    };
    let Some(second_function) = second.as_function()? else {
        return Err(EvaluationError::evaluation(format!(
            "The second argument of @@ should be a function, but instead it is:\n{}",
            shown(second)?
        )));
    };
    let mut domain = function_domain_values(&first_function);
    let mut values = first_function.values().to_vec();
    let first_length = domain.len();
    for (element, value) in function_domain_values(&second_function)
        .into_iter()
        .zip(second_function.values())
    {
        let mut found = false;
        for known in &domain[..first_length] {
            if element.equals(known)? {
                found = true;
                break;
            }
        }
        if !found {
            domain.push(element);
            values.push(value.clone());
        }
    }
    Ok(Value::Function(Rc::new(FunctionValue::over_listed(
        domain, values,
    ))))
}

pub(crate) fn cardinality(set: &Value) -> Result<Value, EvaluationError> {
    let size = match set {
        Value::Set(_) | Value::Interval(_) | Value::Lazy(_) => set.size()?,
        _ => {
            return Err(EvaluationError::evaluation(format!(
                "Attempted to compute cardinality of the value\n{}",
                shown(set)?
            )));
        }
    };
    Ok(Value::Integer(i32::try_from(size).unwrap_or(i32::MAX)))
}

fn sequence(value: &Value, form: &str) -> Result<Rc<[Value]>, EvaluationError> {
    value.as_tuple().ok_or_else(|| {
        let shown = value.describe().unwrap_or_default();
        EvaluationError::evaluation(format!(
            "Evaluating an expression of the form {form} when s is not a sequence:\n{shown}"
        ))
    })
}

pub(crate) fn length(value: &Value) -> Result<Value, EvaluationError> {
    if let Value::String(text) = value {
        let units = text.content().encode_utf16().count();
        return Ok(Value::Integer(i32::try_from(units).unwrap_or(i32::MAX)));
    }
    let Some(elements) = value.as_tuple() else {
        return Err(EvaluationError::evaluation(format!(
            "The argument of Len should be a sequence, but instead it is:\n{}",
            shown(value)?
        )));
    };
    Ok(Value::Integer(
        i32::try_from(elements.len()).unwrap_or(i32::MAX),
    ))
}

pub(crate) fn append(value: &Value, element: &Value) -> Result<Value, EvaluationError> {
    let elements = sequence(value, "Append(s, v)")?;
    let mut appended = elements.to_vec();
    appended.push(element.clone());
    Ok(Value::Tuple(appended.into()))
}

pub(crate) fn head(value: &Value) -> Result<Value, EvaluationError> {
    let Some(elements) = value.as_tuple() else {
        return Err(EvaluationError::evaluation(format!(
            "The argument of Head should be a sequence, but instead it is:\n{}",
            shown(value)?
        )));
    };
    elements.first().cloned().ok_or_else(|| {
        EvaluationError::evaluation("Attempted to apply Head to the empty sequence.".to_owned())
    })
}

fn string_slice(
    text: &str,
    range: std::ops::Range<usize>,
    surroundings: &mut dyn crate::built_in::Surroundings,
) -> Result<Value, EvaluationError> {
    let units = text
        .encode_utf16()
        .skip(range.start)
        .take(range.len())
        .collect::<Vec<_>>();
    let result = String::from_utf16(&units).map_err(|_| {
        EvaluationError::unsupported("String slice splits a UTF-16 surrogate pair".to_owned())
    })?;
    Ok(surroundings.intern(&result))
}

pub(crate) fn tail(
    value: &Value,
    surroundings: &mut dyn crate::built_in::Surroundings,
) -> Result<Value, EvaluationError> {
    if let Value::String(text) = value {
        if text.content().is_empty() {
            return Err(EvaluationError::evaluation(
                "Attempted to apply Tail to the empty sequence.".to_owned(),
            ));
        }
        return string_slice(
            text.content(),
            1..text.content().encode_utf16().count(),
            surroundings,
        );
    }
    let Some(elements) = value.as_tuple() else {
        return Err(EvaluationError::evaluation(format!(
            "The argument of Tail should be a sequence, but instead it is:\n{}",
            shown(value)?
        )));
    };
    if elements.is_empty() {
        return Err(EvaluationError::evaluation(
            "Attempted to apply Tail to the empty sequence.".to_owned(),
        ));
    }
    Ok(Value::Tuple(elements[1..].to_vec().into()))
}

pub(crate) fn concatenate(
    first: &Value,
    second: &Value,
    surroundings: &mut dyn crate::built_in::Surroundings,
) -> Result<Value, EvaluationError> {
    if let Value::String(left) = first {
        let Value::String(right) = second else {
            return Err(EvaluationError::evaluation(format!(
                "Evaluating an expression of the form t \\o s when s is not a string:\n{}",
                shown(second)?
            )));
        };
        return Ok(surroundings.intern(&format!("{}{}", left.content(), right.content())));
    }
    let first_elements = sequence(first, "s \\o t")?;
    let second_elements = sequence(second, "t \\o s")?;
    if first_elements.is_empty() {
        return Ok(Value::Tuple(second_elements));
    }
    if second_elements.is_empty() {
        return Ok(Value::Tuple(first_elements));
    }
    let mut joined = first_elements.to_vec();
    joined.extend(second_elements.iter().cloned());
    Ok(Value::Tuple(joined.into()))
}

pub(crate) fn sub_sequence(
    value: &Value,
    from: &Value,
    to: &Value,
    surroundings: &mut dyn crate::built_in::Surroundings,
) -> Result<Value, EvaluationError> {
    let elements = value.as_tuple();
    let size = if let Value::String(text) = value {
        text.content().encode_utf16().count()
    } else if let Some(tuple) = &elements {
        tuple.len()
    } else {
        return Err(EvaluationError::evaluation(format!(
            "The first argument of SubSeq should be a sequence, but instead it is:\n{}",
            shown(value)?
        )));
    };
    let Value::Integer(begin) = from else {
        return Err(EvaluationError::evaluation(format!(
            "The second argument of SubSeq should be a natural number, but instead it is:\n{}",
            shown(from)?
        )));
    };
    let Value::Integer(end) = to else {
        return Err(EvaluationError::evaluation(format!(
            "The third argument of SubSeq should be a natural number, but instead it is:\n{}",
            shown(to)?
        )));
    };
    if begin > end {
        return Ok(if elements.is_some() {
            Value::Tuple(Rc::from([]))
        } else {
            surroundings.intern("")
        });
    }
    let length = i32::try_from(size).unwrap_or(i32::MAX);
    let outside = |position: &str, index: &Value| -> Result<EvaluationError, EvaluationError> {
        Ok(EvaluationError::evaluation(format!(
            "The {position} argument of SubSeq must be in the domain of its first argument:\n{}\n, but instead it is\n{}",
            shown(value)?,
            shown(index)?
        )))
    };
    if *begin < 1 || *begin > length {
        return Err(outside("second", from)?);
    }
    if *end < 1 || *end > length {
        return Err(outside("third", to)?);
    }
    let start = usize::try_from(*begin - 1).unwrap_or(0);
    let stop = usize::try_from(*end).unwrap_or(0);
    if let Value::String(text) = value {
        return string_slice(text.content(), start..stop, surroundings);
    }
    Ok(Value::Tuple(
        elements.expect("non-string input already validated as a tuple")[start..stop]
            .to_vec()
            .into(),
    ))
}

fn known_empty(set: &Value, remaining: &mut usize) -> Option<bool> {
    *remaining = remaining.checked_sub(1)?;
    match set {
        Value::Set(list) => Some(list.elements().is_empty()),
        Value::Interval(interval) => Some(interval.size() == 0),
        Value::Sequences(_) | Value::Infinite(_) => Some(false),
        Value::Lazy(lazy) => match lazy.as_ref() {
            LazySet::PowerSet(_) => Some(false),
            LazySet::Product(sets) | LazySet::Records { sets, .. } => {
                let mut result = Some(false);
                for factor in sets {
                    match known_empty(factor, remaining) {
                        Some(true) => return Some(true),
                        Some(false) => {}
                        None => result = None,
                    }
                }
                result
            }
            LazySet::Functions { domain, range } => {
                if known_empty(range, remaining)? {
                    known_empty(domain, remaining).map(|empty| !empty)
                } else {
                    Some(false)
                }
            }
            LazySet::Union(left, right) => {
                Some(known_empty(left, remaining)? && known_empty(right, remaining)?)
            }
            LazySet::Intersection(left, right) => (known_empty(left, remaining) == Some(true)
                || known_empty(right, remaining) == Some(true))
            .then_some(true),
            LazySet::Difference(left, _) | LazySet::BigUnion(left) => {
                known_empty(left, remaining).filter(|empty| *empty)
            }
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn sequences(range: &Value) -> Value {
    let mut remaining = crate::state::EXPANSION_LIMIT;
    if known_empty(range, &mut remaining) == Some(true) {
        Value::Set(Rc::new(SetValue::new(vec![Value::Tuple(Rc::from([]))])))
    } else {
        Value::Sequences(Rc::new(range.clone()))
    }
}

fn alphabet(value: &Value) -> Option<Value> {
    match value {
        Value::Interval(_) => Some(value.clone()),
        Value::Set(set)
            if set.elements().iter().all(|element| {
                matches!(
                    element,
                    Value::Boolean(_) | Value::Integer(_) | Value::String(_) | Value::Model(_)
                )
            }) =>
        {
            Some(Value::Set(set.normalized().ok()?))
        }
        _ => None,
    }
}

fn common_alphabet(first: &Value, second: &Value) -> Option<Value> {
    match (alphabet(first)?, alphabet(second)?) {
        (Value::Interval(left), Value::Interval(right)) => {
            Some(Value::Interval(earnest_tla_values::Interval {
                low: left.low.max(right.low),
                high: left.high.min(right.high),
            }))
        }
        (set @ Value::Set(_), other) | (other, set @ Value::Set(_)) => {
            set.intersection(&other).ok()
        }
        _ => None,
    }
}

pub(crate) fn intersection(left: &Value, right: &Value) -> Result<Value, EvaluationError> {
    if let (Value::Sequences(first), Value::Sequences(second)) = (left, right)
        && let Some(common) = common_alphabet(first, second)
    {
        return Ok(sequences(&common));
    }
    Ok(left.intersection(right)?)
}

pub(crate) fn sequence_subset(
    left: &Value,
    right: &Value,
) -> Result<Option<Value>, EvaluationError> {
    let Value::Sequences(first) = left else {
        return Ok(None);
    };
    let Value::Sequences(second) = right else {
        let mut remaining = crate::state::EXPANSION_LIMIT;
        return Ok(
            (right.is_reducible() && known_empty(first, &mut remaining) == Some(false))
                .then_some(Value::Boolean(false)),
        );
    };
    let (Some(first), Some(second)) = (alphabet(first), alphabet(second)) else {
        return Ok(None);
    };
    let result = match (&first, &second) {
        (Value::Interval(left), Value::Interval(right)) => {
            left.size() == 0 || (right.low <= left.low && left.high <= right.high)
        }
        (Value::Interval(left), Value::Set(right)) if left.size() > right.elements().len() => false,
        (Value::Interval(_), Value::Set(_)) | (Value::Set(_), _) => first.is_subset_of(&second)?,
        _ => return Ok(None),
    };
    Ok(Some(Value::Boolean(result)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_subsets_follow_enumeration_order() {
        for size in 0..=9 {
            let base = Value::Set(Rc::new(SetValue::new(
                (0..size).rev().map(Value::Integer).collect(),
            )));
            let power = base.power_set();
            let expected = power.enumerate().expect("small power set");
            let domain = Domain::new(&power).expect("indexed power set");
            assert_eq!(domain.len(), expected.len());
            for (index, item) in expected.iter().enumerate() {
                assert!(domain.at(index).equals(item).expect("comparable subsets"));
            }
        }
    }
}
