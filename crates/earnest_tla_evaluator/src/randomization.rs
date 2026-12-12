use std::collections::HashMap;
use std::rc::Rc;

use earnest_tla_values::{FunctionValue, LazySet, SetValue, Value};

use crate::built_in::Surroundings;
use crate::error::EvaluationError;
use crate::evaluate::{Evaluated, shown};
use crate::sets::Domain;

fn sampling_domain(set: &Value) -> Result<Domain, EvaluationError> {
    if matches!(set, Value::Interval(_)) {
        return Domain::new(set);
    }
    let listed = set.enumerated()?.ok_or_else(|| {
        EvaluationError::unsupported("RandomSubset needs an enumerable domain".to_owned())
    })?;
    Ok(Domain::Listed(listed.elements().into()))
}

pub(crate) fn random_subset(
    count_value: &Value,
    set_value: &Value,
    surroundings: &mut dyn Surroundings,
) -> Evaluated {
    let Value::Integer(count) = count_value else {
        return Err(EvaluationError::evaluation(format!(
            "The first argument of RandomSubset should be a nonnegative integer, but instead it is:\n{}",
            shown(count_value)?
        )));
    };
    if !set_value.is_enumerable() || !set_value.is_finite()? {
        return Err(EvaluationError::evaluation(format!(
            "The second argument of RandomSubset should be a finite set, but instead it is:\n{}",
            shown(set_value)?
        )));
    }
    let Ok(requested) = usize::try_from(*count) else {
        return Err(EvaluationError::assertion(count.to_string()));
    };
    if requested == 0 {
        return Ok(Value::Set(Rc::new(SetValue::new(Vec::new()))));
    }
    if let Value::Lazy(lazy) = set_value {
        match lazy.as_ref() {
            LazySet::Product(factors) => {
                if set_value.is_empty_set()? {
                    return Ok(Value::Set(Rc::new(SetValue::new(Vec::new()))));
                }
                let domains = factors
                    .iter()
                    .map(sampling_domain)
                    .collect::<Result<Vec<_>, _>>()?;
                return sample_product(requested, &domains, surroundings, |values| {
                    Value::Tuple(values.into())
                });
            }
            LazySet::Functions { domain, range } if !domain.is_empty_set()? => {
                if range.is_empty_set()? {
                    return Ok(Value::Set(Rc::new(SetValue::new(Vec::new()))));
                }
                let keys = sampling_domain(domain)?;
                let targets = sampling_domain(range)?;
                let count = keys.len();
                if targets.len() > 1 && u32::try_from(count).unwrap_or(u32::MAX) >= usize::BITS {
                    return Err(product_too_large());
                }
                return sample_product(requested, &vec![targets; count], surroundings, |values| {
                    let function = if let Value::Interval(interval) = domain {
                        FunctionValue::over_interval(*interval, values)
                    } else {
                        FunctionValue::over_listed(keys.iter().collect(), values)
                    };
                    Value::Function(Rc::new(function))
                });
            }
            _ => {}
        }
    }
    if matches!(set_value, Value::Interval(_)) {
        let domain = Domain::new(set_value)?;
        return sample_indices(requested, domain.len(), surroundings, |index| {
            domain.at(index)
        });
    }
    let Some(listed) = set_value.enumerated()? else {
        return Err(EvaluationError::evaluation(format!(
            "The second argument of RandomSubset should be a finite set, but instead it is:\n{}",
            shown(set_value)?
        )));
    };
    let mut pool = listed.elements().to_vec();
    let target = requested.min(pool.len());
    for i in 0..target {
        let offset = surroundings.random_index(pool.len() - i);
        pool.swap(i, i + offset);
    }
    pool.truncate(target);
    Ok(Value::Set(Rc::new(SetValue::new(pool)).normalized()?))
}

fn product_too_large() -> EvaluationError {
    EvaluationError::unsupported("RandomSubset product exceeds platform index capacity".to_owned())
}

fn sample_product(
    requested: usize,
    domains: &[Domain],
    surroundings: &mut dyn Surroundings,
    construct: impl Fn(Vec<Value>) -> Value,
) -> Evaluated {
    let size = domains.iter().try_fold(1_usize, |size, domain| {
        size.checked_mul(domain.len()).ok_or_else(product_too_large)
    })?;
    sample_indices(requested, size, surroundings, |mut index| {
        let mut values = Vec::with_capacity(domains.len());
        for domain in domains.iter().rev() {
            values.push(domain.at(index % domain.len()));
            index /= domain.len();
        }
        values.reverse();
        construct(values)
    })
}

fn sample_indices(
    requested: usize,
    size: usize,
    surroundings: &mut dyn Surroundings,
    element: impl Fn(usize) -> Value,
) -> Evaluated {
    let mut swaps = HashMap::new();
    let mut selected = Vec::new();
    for index in 0..requested.min(size) {
        let position = index + surroundings.random_index(size - index);
        let replacement = swaps.remove(&index).unwrap_or(index);
        let chosen = if position == index {
            replacement
        } else {
            swaps.insert(position, replacement).unwrap_or(position)
        };
        selected.push(element(chosen));
    }
    Ok(Value::Set(Rc::new(SetValue::new(selected)).normalized()?))
}

pub(crate) fn random_set_of_subsets(
    subset_count_value: &Value,
    expected_size_value: &Value,
    set_value: &Value,
    surroundings: &mut dyn Surroundings,
) -> Evaluated {
    let subset_count = nonnegative_integer(subset_count_value, "first")?;
    let expected_size = nonnegative_integer(expected_size_value, "second")?;
    let Some(listed) = set_value.enumerated()? else {
        return Err(EvaluationError::evaluation(format!(
            "The third argument of RandomSetOfSubsets should be finite set, but instead it is:\n{}",
            shown(set_value)?
        )));
    };
    let elements = listed.elements();
    let cardinality = elements.len();
    let requested_subsets = usize::try_from(subset_count).unwrap_or(usize::MAX);
    if cardinality < 31 && requested_subsets > (1usize << cardinality) {
        return Err(EvaluationError::evaluation(format!(
            "The first argument of RandomSetOfSubsets should be a nonnegative integer that is smaller than the subset's size of 2^{cardinality}, but instead it is:\n{subset_count}"
        )));
    }
    let requested_size = usize::try_from(expected_size).unwrap_or(usize::MAX);
    if requested_size > cardinality {
        return Err(EvaluationError::evaluation(format!(
            "The second argument of RandomSetOfSubsets should be a nonnegative integer in range 0..Cardinality(S), but instead it is:\n{expected_size}"
        )));
    }
    let threshold = if cardinality == 0 {
        0.0
    } else {
        f64::from(u32::try_from(expected_size).unwrap_or(u32::MAX))
            / f64::from(u32::try_from(cardinality).unwrap_or(u32::MAX))
    };
    let mut subsets = Vec::with_capacity(requested_subsets.min(1024));
    for _ in 0..requested_subsets {
        let mut chosen = Vec::new();
        for element in elements {
            if surroundings.random_unit_float() < threshold {
                chosen.push(element.clone());
            }
        }
        subsets.push(Value::Set(Rc::new(SetValue::new(chosen)).normalized()?));
    }
    Ok(Value::Set(Rc::new(SetValue::new(subsets)).normalized()?))
}

fn nonnegative_integer(value: &Value, position: &str) -> Result<i32, EvaluationError> {
    let Value::Integer(integer) = value else {
        return Err(EvaluationError::evaluation(format!(
            "The {position} argument of RandomSetOfSubsets should be a nonnegative integer, but instead it is:\n{}",
            shown(value)?
        )));
    };
    if *integer < 0 {
        return Err(EvaluationError::evaluation(format!(
            "The {position} argument of RandomSetOfSubsets should be a nonnegative integer, but instead it is:\n{}",
            shown(value)?
        )));
    }
    Ok(*integer)
}
