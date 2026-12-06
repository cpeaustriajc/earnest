use std::rc::Rc;

use earnest_tla_values::{FunctionDomain, FunctionValue, InfiniteSet, SetValue, Value};

use crate::built_in::function_domain_values;
use crate::error::EvaluationError;

fn shown(value: &Value) -> Result<String, EvaluationError> {
    Ok(value.print()?)
}

fn set_of(elements: Vec<Value>) -> Value {
    Value::Set(Rc::new(SetValue::new(elements)))
}

/// The elements of a set TLC can list, in the order TLC goes through them: a set as it is kept,
/// an interval from its low end.
pub(crate) fn elements(set: &Value) -> Result<Vec<Value>, EvaluationError> {
    match set {
        Value::Set(set) => Ok(set.normalized()?.elements().to_vec()),
        Value::Interval(interval) => {
            if interval.high < interval.low {
                return Ok(Vec::new());
            }
            Ok((interval.low..=interval.high).map(Value::Integer).collect())
        }
        _ => Err(EvaluationError::evaluation(format!(
            "Attempted to enumerate a value that is not a finite set:\n{}",
            shown(set)?
        ))),
    }
}

/// Whether `element` is in `set`, asked as TLC asks each kind of set.
pub(crate) fn member(element: &Value, set: &Value) -> Result<bool, EvaluationError> {
    match set {
        Value::Set(set) => {
            if set.is_normalized() {
                return binary_search(element, set.elements());
            }
            for candidate in set.elements() {
                if candidate.equals(element)? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        Value::Interval(interval) => {
            if let Value::Integer(integer) = element {
                return Ok(interval.low <= *integer && *integer <= interval.high);
            }
            let untyped_model = matches!(element, Value::Model(model) if model.kind().is_none());
            if interval.low <= interval.high && !untyped_model {
                return Err(EvaluationError::assertion(format!(
                    "Attempted to check if the value:\n{}\nis in the integer interval {}",
                    shown(element)?,
                    shown(&Value::Interval(*interval))?
                )));
            }
            Ok(false)
        }
        Value::Infinite(infinite) => match element {
            Value::Integer(integer) => Ok(match infinite {
                InfiniteSet::Naturals => *integer >= 0,
                _ => true,
            }),
            Value::Model(model) => {
                if model.kind().is_some() {
                    return Err(EvaluationError::assertion(format!(
                        "Attempted to check if the typed model value {} is an element of\n{}",
                        model.name(),
                        infinite.name()
                    )));
                }
                Ok(false)
            }
            _ => Err(EvaluationError::evaluation(format!(
                "Attempted to check if the value:\n{}\nis an element of {}.",
                shown(element)?,
                infinite.name()
            ))),
        },
        _ => Err(EvaluationError::assertion(format!(
            "Attempted to check if the value:\n{}\nis an element of\n{}",
            shown(element)?,
            shown(set)?
        ))),
    }
}

fn binary_search(element: &Value, elements: &[Value]) -> Result<bool, EvaluationError> {
    let mut low = 0;
    let mut high = elements.len();
    while low < high {
        let middle = low + (high - low) / 2;
        match element.compare(&elements[middle])? {
            std::cmp::Ordering::Less => high = middle,
            std::cmp::Ordering::Greater => low = middle + 1,
            std::cmp::Ordering::Equal => return Ok(true),
        }
    }
    Ok(false)
}

pub(crate) fn union(left: &Value, right: &Value) -> Result<Value, EvaluationError> {
    let mut joined = elements(left)?;
    joined.extend(elements(right)?);
    Ok(set_of(joined))
}

pub(crate) fn intersection(left: &Value, right: &Value) -> Result<Value, EvaluationError> {
    let mut kept = Vec::new();
    for element in elements(left)? {
        if member(&element, right)? {
            kept.push(element);
        }
    }
    Ok(set_of(kept))
}

pub(crate) fn difference(left: &Value, right: &Value) -> Result<Value, EvaluationError> {
    let mut kept = Vec::new();
    for element in elements(left)? {
        if !member(&element, right)? {
            kept.push(element);
        }
    }
    Ok(set_of(kept))
}

pub(crate) fn subset_of(left: &Value, right: &Value) -> Result<bool, EvaluationError> {
    for element in elements(left)? {
        if !member(&element, right)? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn power_set(set: &Value) -> Result<Value, EvaluationError> {
    let members = elements(set)?;
    let mut subsets = vec![Vec::new()];
    for element in members {
        let mut grown = Vec::with_capacity(subsets.len() * 2);
        for subset in subsets {
            let mut with_element = subset.clone();
            with_element.push(element.clone());
            grown.push(subset);
            grown.push(with_element);
        }
        subsets = grown;
    }
    Ok(set_of(subsets.into_iter().map(set_of).collect()))
}

pub(crate) fn big_union(set: &Value) -> Result<Value, EvaluationError> {
    let mut joined = Vec::new();
    for member_set in elements(set)? {
        joined.extend(elements(&member_set)?);
    }
    Ok(set_of(joined))
}

pub(crate) fn domain(function: &Value) -> Result<Value, EvaluationError> {
    match function {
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
        Value::Set(set) => set.normalized()?.elements().len(),
        Value::Interval(interval) => interval.size(),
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
        let shown = value.print().unwrap_or_default();
        EvaluationError::evaluation(format!(
            "Evaluating an expression of the form {form} when s is not a sequence:\n{shown}"
        ))
    })
}

pub(crate) fn length(value: &Value) -> Result<Value, EvaluationError> {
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

pub(crate) fn tail(value: &Value) -> Result<Value, EvaluationError> {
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

pub(crate) fn concatenate(first: &Value, second: &Value) -> Result<Value, EvaluationError> {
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
) -> Result<Value, EvaluationError> {
    let Some(elements) = value.as_tuple() else {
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
        return Ok(Value::Tuple(Rc::from([])));
    }
    let length = i32::try_from(elements.len()).unwrap_or(i32::MAX);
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
    Ok(Value::Tuple(elements[start..stop].to_vec().into()))
}
