use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use earnest_tla_values::{
    FunctionDomain, FunctionValue, ModelValue, RecordValue, SetValue, Text, Value,
};

use super::{EvaluationFailure, State, invalid, unsupported};

#[derive(Default, Clone, PartialOrd, Ord, PartialEq, Eq)]
pub(super) struct Permutation(BTreeMap<Text, Text>);

impl Permutation {
    fn image(&self, name: &Text) -> Text {
        self.0.get(name).unwrap_or(name).clone()
    }

    fn compose(&self, other: &Self) -> Self {
        let mut product = BTreeMap::new();
        for key in self.0.keys().chain(other.0.keys()) {
            let target = self.image(&other.image(key));
            if target != *key {
                product.insert(key.clone(), target);
            }
        }
        Self(product)
    }

    fn read(value: &Value) -> Result<Self, EvaluationFailure> {
        let invalid_permutation = || unsupported("SYMMETRY requires permutations of model values");
        let function = value
            .as_function()
            .map_err(|error| invalid(&error))?
            .ok_or_else(invalid_permutation)?;
        if function.values().is_empty() {
            return Ok(Self::default());
        }
        let FunctionDomain::Listed(domain) = function.domain() else {
            return Err(invalid_permutation());
        };
        let mut mapping = BTreeMap::new();
        for (source, target) in domain.iter().zip(function.values()) {
            let (Value::Model(from), Value::Model(to)) = (source, target) else {
                return Err(invalid_permutation());
            };
            mapping.insert(from.name().clone(), to.name().clone());
        }
        if mapping.keys().collect::<BTreeSet<_>>() != mapping.values().collect() {
            return Err(invalid_permutation());
        }
        mapping.retain(|source, target| *source != *target);
        Ok(Self(mapping))
    }

    fn apply_all(&self, values: &[Value]) -> Result<Vec<Value>, EvaluationFailure> {
        values.iter().map(|value| self.apply(value)).collect()
    }

    fn apply(&self, value: &Value) -> Result<Value, EvaluationFailure> {
        Ok(match value {
            Value::Model(model) => Value::Model(ModelValue::new(self.image(model.name()))),
            Value::Tuple(items) => Value::Tuple(self.apply_all(items)?.into()),
            Value::Record(record) => Value::Record(Rc::new(RecordValue::new(
                record.names().to_vec(),
                self.apply_all(record.values())?,
            ))),
            Value::Function(function) => {
                let values = self.apply_all(function.values())?;
                let mapped = match function.domain() {
                    FunctionDomain::Listed(keys) => {
                        FunctionValue::over_listed(self.apply_all(keys)?, values)
                    }
                    FunctionDomain::Interval(range) => FunctionValue::over_interval(*range, values),
                    _ => return Err(unsupported("Unsupported function domain in SYMMETRY")),
                };
                Value::Function(Rc::new(mapped))
            }
            Value::Set(_) | Value::Lazy(_) => {
                let set = value
                    .enumerated()
                    .map_err(|error| invalid(&error))?
                    .ok_or_else(|| unsupported("SYMMETRY needs a finite set"))?;
                Value::Set(Rc::new(SetValue::new(self.apply_all(set.elements())?)))
            }
            _ => value.clone(),
        })
    }
}

pub(super) fn group(value: &Value) -> Result<Vec<Permutation>, EvaluationFailure> {
    let set = value
        .enumerated()
        .map_err(|error| invalid(&error))?
        .ok_or_else(|| unsupported("SYMMETRY requires a finite set"))?;
    let mut known = BTreeSet::from([Permutation::default()]);
    let mut generators = Vec::new();
    for element in set.elements() {
        let permutation = Permutation::read(element)?;
        if known.contains(&permutation) {
            continue;
        }
        generators.push(permutation);
        let mut pending = known.iter().cloned().collect::<Vec<_>>();
        while let Some(current) = pending.pop() {
            for generator in &generators {
                let combined = current.compose(generator);
                if known.insert(combined.clone()) {
                    pending.push(combined);
                }
            }
        }
    }
    known.remove(&Permutation::default());
    Ok(known.into_iter().collect())
}

pub(super) fn representative(
    state: &State,
    group: &[Permutation],
) -> Result<State, EvaluationFailure> {
    let mut least = state.clone();
    for permutation in group {
        let candidate = permutation.apply_all(state.values())?;
        for (left, right) in candidate.iter().zip(least.values()) {
            match left.compare(right).map_err(|error| invalid(&error))? {
                Ordering::Equal => {}
                Ordering::Less => {
                    least = State {
                        values: candidate.into_boxed_slice(),
                        incoming: None,
                    };
                    break;
                }
                Ordering::Greater => break,
            }
        }
    }
    Ok(least)
}
