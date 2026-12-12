use std::cmp::Ordering;
use std::rc::Rc;

use crate::error::ValueError;
use crate::value::{FunctionDomain, FunctionValue, RecordValue, SetValue, Value};

impl SetValue {
    /// The set sorted in TLC's order with each element once.
    ///
    /// Integers sort by their numeric value. Other sets use TLC's binary insertion order
    /// so that comparisons report the same errors and the first equal element stays.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when two elements can't be compared, such as an integer and a string.
    pub fn normalized(self: &Rc<Self>) -> Result<Rc<Self>, ValueError> {
        if self.normalized {
            return Ok(Rc::clone(self));
        }
        let elements = sorted_without_repeats(self.elements.clone())?;
        Ok(Rc::new(Self {
            elements,
            normalized: true,
        }))
    }
}

fn sorted_without_repeats(mut elements: Vec<Value>) -> Result<Vec<Value>, ValueError> {
    if elements
        .iter()
        .all(|value| matches!(value, Value::Integer(_)))
    {
        let integer = |value: &Value| match value {
            Value::Integer(number) => *number,
            _ => unreachable!("all elements are integers"),
        };
        elements.sort_unstable_by_key(integer);
        elements.dedup_by_key(|value| integer(value));
        return Ok(elements);
    }
    let mut placed = usize::from(!elements.is_empty());
    for i in 1..elements.len() {
        let element = elements[i].clone();
        let mut comparison = Ordering::Equal;
        let mut index = 0;
        let mut low = 0;
        let mut high = placed;
        while low < high {
            index = low + (high - low) / 2;
            comparison = element.compare(&elements[index])?;
            match comparison {
                Ordering::Equal => break,
                Ordering::Less => high = index,
                Ordering::Greater => low = index + 1,
            }
        }
        if comparison != Ordering::Equal {
            if comparison == Ordering::Greater {
                index += 1;
            }
            for j in (index + 1..=placed).rev() {
                elements[j] = elements[j - 1].clone();
            }
            elements[index] = element;
            placed += 1;
        }
    }
    elements.truncate(placed);
    Ok(elements)
}

impl RecordValue {
    /// The record with its fields sorted in TLC's order of their names.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when a field name occurs twice.
    pub fn normalized(self: &Rc<Self>) -> Result<Rc<Self>, ValueError> {
        if self.normalized {
            return Ok(Rc::clone(self));
        }
        let mut names = self.names.clone();
        let mut values = self.values.clone();
        let repeated = |name: &crate::text::Text| {
            ValueError::new(format!(
                "Field name {name} occurs multiple times in record."
            ))
        };
        for i in 1..names.len() {
            match names[0].cmp(&names[i]) {
                Ordering::Equal => return Err(repeated(&names[i])),
                Ordering::Greater => {
                    names.swap(0, i);
                    values.swap(0, i);
                }
                Ordering::Less => {}
            }
        }
        for i in 2..names.len() {
            let name = names[i].clone();
            let value = values[i].clone();
            let mut j = i;
            let mut comparison = name.cmp(&names[j - 1]);
            while comparison == Ordering::Less {
                names[j] = names[j - 1].clone();
                values[j] = values[j - 1].clone();
                j -= 1;
                comparison = name.cmp(&names[j - 1]);
            }
            if comparison == Ordering::Equal {
                return Err(repeated(&names[i]));
            }
            names[j] = name;
            values[j] = value;
        }
        Ok(Rc::new(Self {
            names,
            values,
            normalized: true,
        }))
    }
}

impl FunctionValue {
    /// The function with its domain sorted in TLC's order.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when a value occurs twice in the domain, or two domain values can't be
    /// compared.
    pub fn normalized(self: &Rc<Self>) -> Result<Rc<Self>, ValueError> {
        if self.normalized {
            return Ok(Rc::clone(self));
        }
        let FunctionDomain::Listed(domain) = &self.domain else {
            return Ok(Rc::clone(self));
        };
        let mut domain = domain.clone();
        let mut values = self.values.clone();
        let repeated = |value: &Value| -> Result<ValueError, ValueError> {
            Ok(ValueError::new(format!(
                "The value\n{}\noccurs multiple times in the function domain.",
                value.print()?
            )))
        };
        for i in 1..domain.len() {
            match domain[0].compare(&domain[i])? {
                Ordering::Equal => return Err(repeated(&domain[i])?),
                Ordering::Greater => {
                    domain.swap(0, i);
                    values.swap(0, i);
                }
                Ordering::Less => {}
            }
        }
        for i in 2..domain.len() {
            let element = domain[i].clone();
            let value = values[i].clone();
            let mut j = i;
            let mut comparison = Ordering::Less;
            while j > 0 {
                comparison = element.compare(&domain[j - 1])?;
                if comparison != Ordering::Less {
                    break;
                }
                domain[j] = domain[j - 1].clone();
                values[j] = values[j - 1].clone();
                j -= 1;
            }
            if comparison == Ordering::Equal {
                return Err(repeated(&domain[i])?);
            }
            domain[j] = element;
            values[j] = value;
        }
        Ok(Rc::new(Self {
            domain: FunctionDomain::Listed(domain),
            values,
            normalized: true,
        }))
    }
}

impl Value {
    /// The value with every set, record and function in it normalized, as TLC normalizes a value
    /// before `Print` and `PrintT` print it.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when a set, record or function in the value can't be normalized.
    pub fn deep_normalized(&self) -> Result<Value, ValueError> {
        let value = match self {
            Value::Set(set) => {
                let elements = deep_normalized_all(&set.elements)?;
                let set = Rc::new(SetValue::new(elements));
                Value::Set(set.normalized()?)
            }
            Value::Tuple(elements) => Value::Tuple(deep_normalized_all(elements)?.into()),
            Value::Record(record) => {
                let values = deep_normalized_all(&record.values)?;
                let record = Rc::new(RecordValue {
                    names: record.names.clone(),
                    values,
                    normalized: record.normalized,
                });
                Value::Record(record.normalized()?)
            }
            Value::Function(function) => {
                let values = deep_normalized_all(&function.values)?;
                let function = Rc::new(FunctionValue {
                    domain: function.domain.clone(),
                    values,
                    normalized: function.normalized,
                });
                Value::Function(function.normalized()?)
            }
            Value::Boolean(_)
            | Value::Integer(_)
            | Value::String(_)
            | Value::Model(_)
            | Value::Interval(_)
            | Value::Infinite(_)
            | Value::DeferredFunction(_)
            | Value::DeferredFilter(_)
            | Value::Sequences(_)
            | Value::Lazy(_) => self.clone(),
        };
        Ok(value)
    }
}

fn deep_normalized_all(values: &[Value]) -> Result<Vec<Value>, ValueError> {
    values.iter().map(Value::deep_normalized).collect()
}
