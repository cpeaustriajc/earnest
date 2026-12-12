use std::rc::Rc;

use earnest_tla_values::{FunctionValue, Value};

use crate::built_in::function_domain_values;
use crate::error::EvaluationError;
use crate::evaluate::{Evaluated, shown};

const BAGS_NULL_POINTER_MESSAGE: &str =
    "Cannot invoke \"tlc2.value.impl.Value.toFcnRcd()\" because \"b\" is null";

pub(crate) fn is_a_bag(value: &Value) -> Evaluated {
    let Some(function) = value.as_function()? else {
        return Ok(Value::Boolean(false));
    };
    Ok(Value::Boolean(all_positive_integers(function.values())))
}

pub(crate) fn bag_cardinality(value: &Value) -> Evaluated {
    let Some(function) = value.as_function()? else {
        return Err(EvaluationError::evaluation(format!(
            "Applying BagCardinality to the following value,\nwhich is not a function with a finite domain:\n{}",
            shown(value)?
        )));
    };
    let mut total: i32 = 0;
    for entry in function.values() {
        let Value::Integer(count) = entry else {
            return Err(EvaluationError::evaluation(format!(
                "Applying BagCardinality to the following value,\nwhich is not a bag:\n{}",
                shown(value)?
            )));
        };
        if *count <= 0 {
            return Err(EvaluationError::evaluation(format!(
                "Applying BagCardinality to the following value,\nwhich is not a bag:\n{}",
                shown(value)?
            )));
        }
        total = add_counts(total, *count)?;
    }
    Ok(Value::Integer(total))
}

pub(crate) fn bag_in(element: &Value, bag: &Value) -> Evaluated {
    let Some(function) = bag.as_function()? else {
        return Err(EvaluationError::assertion(
            BAGS_NULL_POINTER_MESSAGE.to_owned(),
        ));
    };
    for (domain_element, count_value) in function_domain_values(&function)
        .iter()
        .zip(function.values())
    {
        if element.equals(domain_element)? {
            let Value::Integer(count) = count_value else {
                return Err(EvaluationError::evaluation(format!(
                    "The second argument of BagIn should be a bag, but instead it is:\n{}",
                    shown(bag)?
                )));
            };
            return Ok(Value::Boolean(*count > 0));
        }
    }
    Ok(Value::Boolean(false))
}

pub(crate) fn copies_in(element: &Value, bag: &Value) -> Evaluated {
    let Some(function) = bag.as_function()? else {
        return Err(EvaluationError::assertion(
            BAGS_NULL_POINTER_MESSAGE.to_owned(),
        ));
    };
    for (domain_element, count_value) in function_domain_values(&function)
        .iter()
        .zip(function.values())
    {
        if element.equals(domain_element)? {
            let Value::Integer(count) = count_value else {
                return Err(EvaluationError::evaluation(format!(
                    "The second argument of CopiesIn should be a bag, but instead it is:\n{}",
                    shown(bag)?
                )));
            };
            return Ok(Value::Integer(*count));
        }
    }
    Ok(Value::Integer(0))
}

pub(crate) fn bag_cup(first: &Value, second: &Value) -> Evaluated {
    let Some(first_function) = first.as_function()? else {
        return Err(EvaluationError::assertion(
            BAGS_NULL_POINTER_MESSAGE.to_owned(),
        ));
    };
    if !all_positive_integers(first_function.values()) {
        return Err(EvaluationError::evaluation(format!(
            "The first argument of (+) should be a bag, but instead it is:\n{}",
            shown(first)?
        )));
    }
    let Some(second_function) = second.as_function()? else {
        return Err(EvaluationError::assertion(
            BAGS_NULL_POINTER_MESSAGE.to_owned(),
        ));
    };
    if !all_positive_integers(second_function.values()) {
        return Err(EvaluationError::evaluation(format!(
            "The second argument of (+) should be a bag, but instead it is:\n{}",
            shown(second)?
        )));
    }
    let mut domain = function_domain_values(&first_function);
    let mut counts = first_function.values().to_vec();
    let initial_length = domain.len();
    for (key, value) in function_domain_values(&second_function)
        .into_iter()
        .zip(second_function.values())
    {
        let mut matched = false;
        for index in 0..initial_length {
            if key.equals(&domain[index])? {
                let first_count = integer_count(&counts[index])?;
                let second_count = integer_count(value)?;
                counts[index] = Value::Integer(add_counts(first_count, second_count)?);
                matched = true;
                break;
            }
        }
        if !matched {
            domain.push(key);
            counts.push(value.clone());
        }
    }
    Ok(Value::Function(Rc::new(FunctionValue::over_listed(
        domain, counts,
    ))))
}

pub(crate) fn bag_diff(first: &Value, second: &Value) -> Evaluated {
    let Some(first_function) = first.as_function()? else {
        return Err(EvaluationError::evaluation(format!(
            "The first argument of (-) should be a bag, but instead it is:\n{}",
            shown(first)?
        )));
    };
    let Some(second_function) = second.as_function()? else {
        return Err(EvaluationError::evaluation(format!(
            "The second argument of (-) should be a bag, but instead it is:\n{}",
            shown(second)?
        )));
    };
    let first_domain = function_domain_values(&first_function);
    let second_domain = function_domain_values(&second_function);
    let mut result_domain = Vec::new();
    let mut result_counts = Vec::new();
    for (key, value) in first_domain.iter().zip(first_function.values()) {
        let mut remaining = i64::from(integer_count(value)?);
        for (other_key, other_value) in second_domain.iter().zip(second_function.values()) {
            if key.equals(other_key)? {
                remaining -= i64::from(integer_count(other_value)?);
                break;
            }
        }
        if remaining > 0 {
            let count = i32::try_from(remaining).unwrap_or(i32::MAX);
            result_domain.push(key.clone());
            result_counts.push(Value::Integer(count));
        }
    }
    Ok(Value::Function(Rc::new(FunctionValue::over_listed(
        result_domain,
        result_counts,
    ))))
}

pub(crate) fn bag_union(set: &Value) -> Evaluated {
    let Some(listed) = set.enumerated()? else {
        return Err(EvaluationError::evaluation(format!(
            "Applying BagUnion to the following value,\nwhich is not a finite enumerable set:\n{}",
            shown(set)?
        )));
    };
    let elements = listed.elements();
    if elements.is_empty() {
        return Ok(empty_bag());
    }
    if elements.len() == 1 {
        return Ok(elements[0].clone());
    }
    let Some(first_bag) = elements[0].as_function()? else {
        return Err(EvaluationError::evaluation(format!(
            "Attempted to apply BagUnion to the following set, whose\nelement is not a bag:\n{}",
            shown(set)?
        )));
    };
    let mut domain = function_domain_values(&first_bag);
    let mut counts = first_bag.values().to_vec();
    for member in &elements[1..] {
        let Some(bag) = member.as_function()? else {
            return Err(EvaluationError::evaluation(format!(
                "Attempted to apply BagUnion to the following set, whose\nelement is not a bag:\n{}",
                shown(set)?
            )));
        };
        for (key, value) in function_domain_values(&bag).into_iter().zip(bag.values()) {
            let mut matched = false;
            for (existing, existing_count) in domain.iter().zip(counts.iter_mut()) {
                if key.equals(existing)? {
                    let current = integer_count(existing_count)?;
                    let added = integer_count(value)?;
                    *existing_count = Value::Integer(add_counts(current, added)?);
                    matched = true;
                    break;
                }
            }
            if !matched {
                domain.push(key);
                counts.push(value.clone());
            }
        }
    }
    Ok(Value::Function(Rc::new(FunctionValue::over_listed(
        domain, counts,
    ))))
}

pub(crate) fn square_subset_equal(first: &Value, second: &Value) -> Evaluated {
    let Some(first_function) = first.as_function()? else {
        return Err(EvaluationError::evaluation(format!(
            "Applying \\sqsubseteq to the following value,\nwhich is not a function with a finite domain:\n{}",
            shown(first)?
        )));
    };
    let Some(second_function) = second.as_function()? else {
        return Err(EvaluationError::evaluation(format!(
            "Applying \\sqsubseteq to the following value,\nwhich is not a function with a finite domain:\n{}",
            shown(second)?
        )));
    };
    let first_domain = function_domain_values(&first_function);
    let second_domain = function_domain_values(&second_function);
    for (key, value) in first_domain.iter().zip(first_function.values()) {
        let mut remaining = i64::from(integer_count(value)?);
        for (other_key, other_value) in second_domain.iter().zip(second_function.values()) {
            if key.equals(other_key)? {
                remaining -= i64::from(integer_count(other_value)?);
                break;
            }
        }
        if remaining > 0 {
            return Ok(Value::Boolean(false));
        }
    }
    Ok(Value::Boolean(true))
}

pub(crate) fn bag_to_set(value: &Value) -> Evaluated {
    let Some(function) = value.as_function()? else {
        return Err(EvaluationError::evaluation(format!(
            "Applying BagToSet to the following value,\nwhich is not a function with a finite domain:\n{}",
            shown(value)?
        )));
    };
    let set = earnest_tla_values::SetValue::new(function_domain_values(&function));
    Ok(Value::Set(Rc::new(set).normalized()?))
}

pub(crate) fn set_to_bag(value: &Value) -> Evaluated {
    let Some(listed) = value.enumerated()? else {
        return Err(EvaluationError::evaluation(format!(
            "Applying BagToSet to the following value,\nwhich is not a function with a finite domain:\n{}",
            shown(value)?
        )));
    };
    let domain = listed.elements().to_vec();
    let counts = vec![Value::Integer(1); domain.len()];
    Ok(Value::Function(Rc::new(FunctionValue::over_listed(
        domain, counts,
    ))))
}

pub(crate) fn empty_bag() -> Value {
    Value::Function(Rc::new(FunctionValue::over_listed(Vec::new(), Vec::new())))
}

pub(crate) fn add_counts(first: i32, second: i32) -> Result<i32, EvaluationError> {
    first.checked_add(second).ok_or_else(|| {
        EvaluationError::evaluation(format!("Overflow when computing {first}+{second}"))
    })
}

pub(crate) fn integer_count(value: &Value) -> Result<i32, EvaluationError> {
    let Value::Integer(count) = value else {
        return Err(EvaluationError::assertion(format!(
            "Cannot cast {} to IntValue",
            crate::built_in::java_class(value)
        )));
    };
    Ok(*count)
}

fn all_positive_integers(values: &[Value]) -> bool {
    values
        .iter()
        .all(|value| matches!(value, Value::Integer(count) if *count > 0))
}
