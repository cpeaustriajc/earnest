use super::{SampleIndices, sampling_domain};
use crate::built_in::Surroundings;
use crate::error::EvaluationError;
use crate::evaluate::Evaluated;
use crate::sets::Domain;
use earnest_tla_values::{FunctionValue, LazySet, RecordValue, SetValue, Text, Value};
use std::rc::Rc;

pub(super) enum Factor<'a> {
    Scalar(Domain),
    Fields(Option<&'a [Text]>, Vec<Self>),
    Functions(Box<Self>, usize, Box<Self>),
}

impl<'a> Factor<'a> {
    pub(super) fn new(set: &'a Value) -> Result<Self, EvaluationError> {
        if let Value::Lazy(lazy) = set {
            match lazy.as_ref() {
                LazySet::Product(sets) | LazySet::Records { sets, .. } => {
                    let names = match lazy.as_ref() {
                        LazySet::Records { names, .. } => Some(names.as_slice()),
                        _ => None,
                    };
                    return Ok(Self::Fields(
                        names,
                        sets.iter().map(Self::new).collect::<Result<_, _>>()?,
                    ));
                }
                LazySet::Functions { domain, range } => {
                    if domain.is_empty_set()? {
                        return Ok(Self::Fields(None, Vec::new()));
                    }
                    let keys = Self::new(domain)?;
                    let count = keys.length()?;
                    return Ok(Self::Functions(
                        Box::new(keys),
                        count,
                        Box::new(Self::new(range)?),
                    ));
                }
                _ => {}
            }
        }
        Ok(Self::Scalar(sampling_domain(set)?))
    }

    fn size(&self) -> Option<usize> {
        match self {
            Self::Scalar(domain) => Some(domain.len()),
            Self::Fields(_, fields) => fields
                .iter()
                .try_fold(1_usize, |size, field| size.checked_mul(field.size()?)),
            Self::Functions(_, count, targets) => targets
                .size()?
                .checked_pow(u32::try_from(*count).unwrap_or(u32::MAX)),
        }
    }

    pub(super) fn length(&self) -> Result<usize, EvaluationError> {
        self.size().ok_or_else(|| {
            EvaluationError::unsupported("Sampling domain exceeds platform capacity".to_owned())
        })
    }

    pub(super) fn function(
        &self,
        values: Vec<Value>,
        surroundings: &mut dyn Surroundings,
    ) -> Evaluated {
        let function = if let Self::Scalar(Domain::Interval(interval)) = self {
            FunctionValue::over_interval(*interval, values)
        } else {
            let mut arguments = Vec::new();
            for index in 0..values.len() {
                surroundings.reserve_draw(&mut arguments)?;
                arguments.push(self.at(index, surroundings)?);
            }
            FunctionValue::over_listed(arguments, values)
        };
        Ok(Value::Function(Rc::new(function)))
    }

    pub(super) fn at(&self, index: usize, surroundings: &mut dyn Surroundings) -> Evaluated {
        let mut cursor = Cursor {
            index: i128::try_from(index).expect("index fits i128"),
            shifts: None,
            place: 0,
        };
        self.read(&mut cursor, surroundings)
    }

    fn read(&self, cursor: &mut Cursor<'_>, surroundings: &mut dyn Surroundings) -> Evaluated {
        match self {
            Self::Scalar(domain) => {
                let radix = i128::try_from(domain.len()).expect("domain size fits i128");
                let mut digit = cursor.index.rem_euclid(radix);
                if let Some(shifts) = &mut cursor.shifts {
                    if cursor.place == shifts.len() {
                        shifts.push(surroundings.random_index(domain.len()));
                    }
                    digit = (digit
                        + i128::try_from(shifts[cursor.place]).expect("offset fits i128"))
                        % radix;
                    cursor.place += 1;
                }
                cursor.index = cursor.index.div_euclid(radix);
                Ok(domain.at(usize::try_from(digit).expect("digit fits usize")))
            }
            Self::Fields(names, fields) => {
                let mut values = Vec::new();
                for field in fields.iter().rev() {
                    surroundings.reserve_draw(&mut values)?;
                    values.push(field.read(cursor, surroundings)?);
                }
                values.reverse();
                Ok(match names {
                    Some(names) => Value::Record(Rc::new(RecordValue::new(names.to_vec(), values))),
                    None => Value::Tuple(values.into()),
                })
            }
            Self::Functions(keys, count, targets) => {
                let mut values = Vec::new();
                for _ in 0..*count {
                    surroundings.reserve_draw(&mut values)?;
                    values.push(targets.read(cursor, surroundings)?);
                }
                values.reverse();
                keys.function(values, surroundings)
            }
        }
    }
}

struct Cursor<'a> {
    index: i128,
    shifts: Option<&'a mut Vec<usize>>,
    place: usize,
}

pub(super) fn sample(
    requested: usize,
    set: &Value,
    surroundings: &mut dyn Surroundings,
) -> Evaluated {
    if matches!(set, Value::Lazy(lazy) if matches!(lazy.as_ref(),
        LazySet::Product(_) | LazySet::Records { .. } | LazySet::Functions { .. }))
        && set.is_empty_set()?
    {
        return Ok(Value::Set(Rc::new(SetValue::new(Vec::new()))));
    }
    let product = Factor::new(set)?;
    let cardinality = product.size();
    let size = cardinality.unwrap_or(usize::MAX);
    let mut selected = Vec::new();
    if size == 0 {
        return Ok(Value::Set(Rc::new(SetValue::new(selected))));
    }
    let mut indices = SampleIndices::new(size, surroundings);
    let shift = cardinality.is_none() && matches!(indices, SampleIndices::Unseeded(_));
    let mut offsets = Vec::new();
    for position in 0..requested.min(size) {
        surroundings.reserve_draw(&mut selected)?;
        let mut cursor = Cursor {
            index: indices.draw(position, size, surroundings),
            shifts: shift.then_some(&mut offsets),
            place: 0,
        };
        selected.push(product.read(&mut cursor, surroundings)?);
    }
    Ok(Value::Set(Rc::new(SetValue::new(selected)).normalized()?))
}
