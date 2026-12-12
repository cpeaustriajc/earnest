mod product;

use std::collections::HashMap;
use std::rc::Rc;

use earnest_tla_values::{LazySet, SetValue, Value};

use crate::built_in::Surroundings;
use crate::error::EvaluationError;
use crate::evaluate::{Evaluated, shown};
use crate::sets::Domain;

#[derive(Debug)]
pub(crate) struct ElementRandom {
    pub(crate) seed: u64,
    state: u64,
}

impl ElementRandom {
    const MULTIPLIER: u64 = 0x5DEE_CE66D;
    const MASK: u64 = (1 << 48) - 1;
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            seed,
            state: (seed ^ Self::MULTIPLIER) & Self::MASK,
        }
    }

    pub(crate) fn begin_state(&mut self, word: u64) {
        self.state = (self.seed ^ word ^ Self::MULTIPLIER) & Self::MASK;
    }

    fn skip_fractions(&mut self, mut count: u64) {
        let mut multiplier = Self::MULTIPLIER.wrapping_mul(Self::MULTIPLIER);
        let mut increment = 11 * (Self::MULTIPLIER + 1);
        while count != 0 {
            if count & 1 != 0 {
                self.state =
                    self.state.wrapping_mul(multiplier).wrapping_add(increment) & Self::MASK;
            }
            increment = increment.wrapping_mul(multiplier.wrapping_add(1));
            multiplier = multiplier.wrapping_mul(multiplier);
            count >>= 1;
        }
    }

    pub(crate) fn worker(seed: u64, aril: u64) -> Self {
        let mut source = Self::new(seed);
        source.skip_fractions(aril);
        Self::new(source.next_long())
    }

    fn next_long(&mut self) -> u64 {
        let high = self.next(32) << 32;
        let low = u32::try_from(self.next(32)).expect("32 bits").cast_signed();
        high.wrapping_add_signed(i64::from(low))
    }

    fn next(&mut self, bits: u32) -> u64 {
        self.state = self.state.wrapping_mul(Self::MULTIPLIER).wrapping_add(11) & Self::MASK;
        self.state >> (48 - bits)
    }

    fn fraction(&mut self) -> u64 {
        (self.next(26) << 27) + self.next(27)
    }

    pub(crate) fn index(&mut self, length: usize) -> usize {
        Self::scale(self.fraction(), length)
    }

    pub(crate) fn action(&mut self) -> ActionChoice {
        let fraction = self.fraction();
        let primes = subset_indices::increments();
        let stride = usize::try_from(primes[self.index(primes.len())]).expect("prime fits usize");
        ActionChoice { fraction, stride }
    }

    fn scale(fraction: u64, length: usize) -> usize {
        let product = u128::from(fraction) * u128::try_from(length).expect("length fits u128");
        let discarded = (128 - product.leading_zeros()).saturating_sub(53);
        let rounded = if discarded == 0 {
            product
        } else {
            let half = 1_u128 << (discarded - 1);
            let odd = (product >> discarded) & 1;
            (product + half - 1 + odd) >> discarded << discarded
        };
        usize::try_from(rounded >> 53)
            .expect("draw fits the domain")
            .min(length.saturating_sub(1))
    }

    fn bounded(&mut self, bound: u64) -> u64 {
        if bound.is_power_of_two() {
            return (self.next(31) * bound) >> 31;
        }
        loop {
            let bits = self.next(31);
            let index = bits % bound;
            if bits - index + bound <= 1 << 31 {
                return index;
            }
        }
    }
}

pub(crate) struct ActionChoice {
    fraction: u64,
    stride: usize,
}

impl ActionChoice {
    pub(crate) fn order(self, count: usize) -> impl Iterator<Item = usize> {
        let start = ElementRandom::scale(self.fraction, count);
        let stride = if count.is_multiple_of(self.stride) {
            1
        } else {
            self.stride
        };
        let stride = stride % count.max(1);
        let wrap = count - stride;
        std::iter::successors(Some(start), move |&index| {
            Some(if index >= wrap {
                index - wrap
            } else {
                index + stride
            })
        })
        .take(count)
    }
}

mod subset_indices;
use subset_indices::SubsetIndices;

fn indexed(set: &Value) -> bool {
    matches!(set, Value::Interval(_))
        || matches!(set, Value::Lazy(lazy) if matches!(lazy.as_ref(),LazySet::PowerSet(_)))
}

pub(crate) fn random_element(set: &Value, surroundings: &mut dyn Surroundings) -> Evaluated {
    if let Value::Lazy(lazy) = set {
        match lazy.as_ref() {
            LazySet::Product(sets) => {
                let values = draw_fields(sets, surroundings)?;
                return Ok(Value::Tuple(values.into()));
            }
            LazySet::Records { names, sets } => {
                let values = draw_fields(sets, surroundings)?;
                return Ok(Value::Record(Rc::new(
                    earnest_tla_values::RecordValue::new(names.clone(), values),
                )));
            }
            LazySet::Functions { domain, range } => {
                if domain.is_empty_set()? {
                    return Ok(Value::Tuple(Vec::new().into()));
                }
                let keys = product::Factor::new(domain)?;
                let mut values = Vec::new();
                for _ in 0..keys.key_count()? {
                    surroundings.reserve_draw(&mut values)?;
                    values.push(random_element(range, surroundings)?);
                }
                return keys.function(values, surroundings);
            }
            _ => {}
        }
    }
    if !set.is_enumerable() {
        return Err(EvaluationError::evaluation(format!(
            "Applying RandomElement to the following value,\nwhich is not a finite set:\n{}",
            shown(set)?
        )));
    }
    let domain = sampling_domain(set)?;
    if domain.len() == 0 {
        return Err(EvaluationError::assertion(
            "Index 0 out of bounds for length 0".to_owned(),
        ));
    }
    Ok(domain.at(surroundings.element_index(domain.len())))
}

fn draw_fields(
    sets: &[Value],
    surroundings: &mut dyn Surroundings,
) -> Result<Vec<Value>, EvaluationError> {
    sets.iter()
        .map(|set| random_element(set, surroundings))
        .collect()
}

fn sampling_domain(set: &Value) -> Result<Domain, EvaluationError> {
    if indexed(set) {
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
    if let Some(generator) = surroundings.element_random()
        && matches!(set_value, Value::Interval(_) | Value::Set(_))
    {
        let domain = sampling_domain(set_value)?;
        if let Ok(size) = i32::try_from(domain.len())
            && size > 0
        {
            let mut indices = SubsetIndices::new(generator, size.unsigned_abs().into());
            let mut selected = Vec::new();
            for _ in 0..requested.min(domain.len()) {
                surroundings.reserve_draw(&mut selected)?;
                selected.push(domain.at(indices.draw()));
            }
            return Ok(Value::Set(Rc::new(SetValue::new(selected)).normalized()?));
        }
    }
    if requested == 0 && surroundings.element_random().is_none() {
        return Ok(Value::Set(Rc::new(SetValue::new(Vec::new()))));
    }
    if let Value::Lazy(lazy) = set_value
        && matches!(
            lazy.as_ref(),
            LazySet::Product(_) | LazySet::Records { .. } | LazySet::Functions { .. }
        )
    {
        return product::sample(requested, set_value, surroundings);
    }
    if requested == 0 {
        return Ok(Value::Set(Rc::new(SetValue::new(Vec::new()))));
    }
    if indexed(set_value) {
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

enum ProductIndices {
    Small(SubsetIndices),
    Large(i128),
    Unseeded(HashMap<usize, usize>),
}

impl ProductIndices {
    fn new(size: usize, surroundings: &mut dyn Surroundings) -> Self {
        match surroundings.element_random() {
            Some(generator) if i32::try_from(size).is_ok() => {
                let indices =
                    SubsetIndices::new(generator, u64::try_from(size).expect("32-bit size"));
                ProductIndices::Small(indices)
            }
            Some(generator) => ProductIndices::Large(i128::from(
                generator.next_long().cast_signed().wrapping_abs(),
            )),
            None => ProductIndices::Unseeded(HashMap::new()),
        }
    }

    fn draw(&mut self, position: usize, size: usize, surroundings: &mut dyn Surroundings) -> i128 {
        match self {
            Self::Small(indices) => i128::try_from(indices.draw()).expect("index fits i128"),
            Self::Large(offset) => {
                *offset
                    + ((1_i128 << 63) - 25) * i128::try_from(position).expect("position fits i128")
            }
            Self::Unseeded(swaps) => {
                i128::try_from(draw_index(swaps, position, size, surroundings))
                    .expect("index fits i128")
            }
        }
    }
}

fn draw_index(
    swaps: &mut HashMap<usize, usize>,
    index: usize,
    size: usize,
    surroundings: &mut dyn Surroundings,
) -> usize {
    let position = index + surroundings.random_index(size - index);
    let replacement = swaps.remove(&index).unwrap_or(index);
    if position == index {
        replacement
    } else {
        swaps.insert(position, replacement).unwrap_or(position)
    }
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
        surroundings.reserve_draw(&mut selected)?;
        let chosen = draw_index(&mut swaps, index, size, surroundings);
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

#[cfg(test)]
mod tests {
    use super::ElementRandom;

    #[test]
    fn skipping_simulation_draws_matches_consuming_each_fraction() {
        for seed in [0, 1, 417, u64::MAX, 1 << 63] {
            let mut sequential = ElementRandom::new(seed);
            for count in 0..1000 {
                let mut skipped = ElementRandom::new(seed);
                skipped.skip_fractions(count);
                assert_eq!(skipped.fraction(), sequential.fraction());
            }
            let mut wrapped = ElementRandom::new(seed);
            wrapped.skip_fractions((1 << 47) + 1000);
            assert_eq!(wrapped.fraction(), sequential.fraction());
        }
    }
}
