use std::rc::Rc;

use crate::error::ValueError;
use crate::value::{FunctionDomain, FunctionValue, Interval, RecordValue, SetValue, Value};

impl Value {
    /// The value as a set given by its elements, when it is a set TLC can list.
    #[must_use]
    pub fn as_set(&self) -> Option<Rc<SetValue>> {
        match self {
            Value::Set(set) => Some(Rc::clone(set)),
            Value::Interval(interval) => Some(interval_as_set(*interval)),
            _ => None,
        }
    }

    /// The value as a tuple, when it is a function TLC takes for one: a tuple, an empty record, or a
    /// function whose domain is `1..n`.
    #[must_use]
    pub fn as_tuple(&self) -> Option<Rc<[Value]>> {
        match self {
            Value::Tuple(elements) => Some(Rc::clone(elements)),
            Value::Record(record) if record.names.is_empty() => Some(Rc::from([])),
            Value::Function(function) => function_as_tuple(function),
            _ => None,
        }
    }

    /// The value as a record, when it is a function TLC takes for one.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when the domain of a function can't be normalized.
    pub fn as_record(&self) -> Result<Option<Rc<RecordValue>>, ValueError> {
        match self {
            Value::Record(record) => Ok(Some(Rc::clone(record))),
            Value::Tuple(elements) if elements.is_empty() => {
                Ok(Some(Rc::new(RecordValue::new(Vec::new(), Vec::new()))))
            }
            Value::Function(function) => function_as_record(function),
            _ => Ok(None),
        }
    }

    /// The value as a function, when it is a tuple, a record or a function.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when the fields of a record can't be normalized.
    pub fn as_function(&self) -> Result<Option<Rc<FunctionValue>>, ValueError> {
        match self {
            Value::Function(function) => Ok(Some(Rc::clone(function))),
            Value::Tuple(elements) => Ok(Some(tuple_as_function(elements))),
            Value::Record(record) => Ok(Some(record_as_function(record)?)),
            _ => Ok(None),
        }
    }
}

pub(crate) fn interval_as_set(interval: Interval) -> Rc<SetValue> {
    Rc::new(SetValue {
        elements: interval.elements(),
        normalized: true,
    })
}

pub(crate) fn tuple_as_function(elements: &Rc<[Value]>) -> Rc<FunctionValue> {
    let length = i32::try_from(elements.len()).unwrap_or(i32::MAX);
    let interval = Interval {
        low: 1,
        high: length,
    };
    Rc::new(FunctionValue::over_interval(interval, elements.to_vec()))
}

fn record_as_function(record: &Rc<RecordValue>) -> Result<Rc<FunctionValue>, ValueError> {
    let record = record.normalized()?;
    let domain = record.names.iter().cloned().map(Value::String).collect();
    Ok(Rc::new(FunctionValue {
        domain: FunctionDomain::Listed(domain),
        values: record.values.clone(),
        normalized: true,
    }))
}

fn function_as_tuple(function: &FunctionValue) -> Option<Rc<[Value]>> {
    let domain = match &function.domain {
        FunctionDomain::Interval(interval) => {
            if interval.low != 1 && interval.size() != 0 {
                return None;
            }
            return Some(function.values.clone().into());
        }
        FunctionDomain::Listed(domain) => domain,
    };
    let length = function.values.len();
    let mut elements: Vec<Option<Value>> = vec![None; length];
    for (element, value) in domain.iter().zip(&function.values) {
        let Value::Integer(integer) = element else {
            return None;
        };
        let position = usize::try_from(*integer).ok()?;
        if position == 0 || position > length {
            return None;
        }
        let slot = &mut elements[position - 1];
        if slot.is_some() {
            return None;
        }
        *slot = Some(value.clone());
    }
    elements
        .into_iter()
        .collect::<Option<Vec<Value>>>()
        .map(Into::into)
}

fn function_as_record(function: &Rc<FunctionValue>) -> Result<Option<Rc<RecordValue>>, ValueError> {
    if let FunctionDomain::Interval(_) = function.domain {
        return Ok(None);
    }
    let function = function.normalized()?;
    let FunctionDomain::Listed(domain) = &function.domain else {
        return Ok(None);
    };
    let mut names = Vec::with_capacity(domain.len());
    for element in domain {
        let Value::String(name) = element else {
            return Ok(None);
        };
        names.push(name.clone());
    }
    Ok(Some(Rc::new(RecordValue {
        names,
        values: function.values.clone(),
        normalized: true,
    })))
}
