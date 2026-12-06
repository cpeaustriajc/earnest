use std::fmt::Write as _;
use std::rc::Rc;

use crate::error::ValueError;
use crate::value::{FunctionDomain, FunctionValue, Value};

const RECORD_ARROW: &str = " |-> ";

impl Value {
    /// The value written as TLC writes it on one line, the text `PrintT` and TLC's messages
    /// start from before they wrap a long value.
    ///
    /// A set is normalized before it is printed. A record, and a function whose domain is all
    /// record field names, print their fields in the order they are kept. A function with domain
    /// `1..n` prints as a tuple, an empty function as `<<>>`, and any other function as
    /// `(d :> v @@ ...)`.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when a set or a function domain in the value can't be normalized.
    pub fn print(&self) -> Result<String, ValueError> {
        let mut output = String::new();
        self.write_to(&mut output)?;
        Ok(output)
    }

    /// The value printed and then laid out by [`pretty`](crate::pretty), as `PrintT` and TLC's
    /// messages show it.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when a set or a function domain in the value can't be normalized.
    pub fn print_pretty(&self) -> Result<String, ValueError> {
        Ok(crate::pretty(&self.print()?))
    }

    fn write_to(&self, output: &mut String) -> Result<(), ValueError> {
        match self {
            Value::Boolean(true) => output.push_str("TRUE"),
            Value::Boolean(false) => output.push_str("FALSE"),
            Value::Integer(integer) => {
                let _ = write!(output, "{integer}");
            }
            Value::String(text) => write_string(text.content(), output),
            Value::Model(model) => output.push_str(model.name().content()),
            Value::Set(set) => {
                let set = set.normalized()?;
                output.push('{');
                write_separated(&set.elements, ", ", output)?;
                output.push('}');
            }
            Value::Interval(interval) => {
                if interval.low <= interval.high {
                    let _ = write!(output, "{}..{}", interval.low, interval.high);
                } else {
                    output.push_str("{}");
                }
            }
            Value::Tuple(elements) => {
                output.push_str("<<");
                write_separated(elements, ", ", output)?;
                output.push_str(">>");
            }
            Value::Record(record) => {
                output.push('[');
                for (i, (name, value)) in record.names.iter().zip(&record.values).enumerate() {
                    if i > 0 {
                        output.push_str(", ");
                    }
                    output.push_str(name.content());
                    output.push_str(RECORD_ARROW);
                    value.write_to(output)?;
                }
                output.push(']');
            }
            Value::Function(function) => write_function(function, output)?,
            Value::Infinite(set) => output.push_str(set.name()),
        }
        Ok(())
    }
}

fn write_separated(
    values: &[Value],
    separator: &str,
    output: &mut String,
) -> Result<(), ValueError> {
    for (i, value) in values.iter().enumerate() {
        if i > 0 {
            output.push_str(separator);
        }
        value.write_to(output)?;
    }
    Ok(())
}

fn write_string(content: &str, output: &mut String) {
    output.push('"');
    for character in content.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\t' => output.push_str("\\t"),
            '\n' => output.push_str("\\n"),
            '\u{c}' => output.push_str("\\f"),
            '\r' => output.push_str("\\r"),
            _ => output.push(character),
        }
    }
    output.push('"');
}

fn write_function(function: &Rc<FunctionValue>, output: &mut String) -> Result<(), ValueError> {
    if function.values.is_empty() {
        output.push_str("<<>>");
        return Ok(());
    }
    if let FunctionDomain::Listed(domain) = &function.domain
        && domain.iter().all(is_record_field)
    {
        output.push('[');
        for (i, (element, value)) in domain.iter().zip(&function.values).enumerate() {
            if i > 0 {
                output.push_str(", ");
            }
            if let Value::String(name) = element {
                output.push_str(name.content());
            }
            output.push_str(RECORD_ARROW);
            value.write_to(output)?;
        }
        output.push(']');
        return Ok(());
    }
    let (is_tuple, function) = tuple_shape(function)?;
    if is_tuple {
        output.push_str("<<");
        write_separated(&function.values, ", ", output)?;
        output.push_str(">>");
        return Ok(());
    }
    output.push('(');
    for (i, value) in function.values.iter().enumerate() {
        if i > 0 {
            output.push_str(" @@ ");
        }
        function.domain_value(i).write_to(output)?;
        output.push_str(" :> ");
        value.write_to(output)?;
    }
    output.push(')');
    Ok(())
}

fn tuple_shape(function: &Rc<FunctionValue>) -> Result<(bool, Rc<FunctionValue>), ValueError> {
    let domain = match &function.domain {
        FunctionDomain::Interval(interval) => {
            let is_tuple = interval.low == 1 || interval.size() == 0;
            return Ok((is_tuple, Rc::clone(function)));
        }
        FunctionDomain::Listed(domain) => domain,
    };
    let all_integers = domain
        .iter()
        .all(|element| matches!(element, Value::Integer(_)));
    if !all_integers {
        return Ok((false, Rc::clone(function)));
    }
    let function = function.normalized()?;
    let FunctionDomain::Listed(domain) = &function.domain else {
        return Ok((false, function));
    };
    for (index, element) in domain.iter().enumerate() {
        let position = i64::try_from(index).unwrap_or(i64::MAX) + 1;
        let is_next = matches!(element, Value::Integer(integer) if i64::from(*integer) == position);
        if !is_next {
            return Ok((false, function));
        }
    }
    Ok((true, function))
}

fn is_record_field(element: &Value) -> bool {
    let Value::String(text) = element else {
        return false;
    };
    let name = text.content();
    let mut has_letter = false;
    for character in name.chars() {
        if character == '_' {
            continue;
        }
        if !character.is_alphanumeric() {
            return false;
        }
        has_letter = has_letter || character.is_alphabetic();
    }
    let is_fairness = name.starts_with("WF_") || name.starts_with("SF_");
    has_letter && (name.chars().count() < 4 || !is_fairness)
}
