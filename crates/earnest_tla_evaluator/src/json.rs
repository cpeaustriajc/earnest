use std::fmt::Write as _;
use std::rc::Rc;

use earnest_tla_values::{FunctionDomain, FunctionValue, RecordValue, Value};

use crate::built_in::function_domain_values;
use crate::error::EvaluationError;
use crate::evaluate::shown;

pub(crate) fn to_json(value: &Value) -> Result<String, EvaluationError> {
    let mut output = String::new();
    write_node(value, &mut output)?;
    Ok(output)
}

pub(crate) fn to_json_array(value: &Value) -> Result<String, EvaluationError> {
    let mut output = String::new();
    write_array_node(value, &mut output)?;
    Ok(output)
}

pub(crate) fn to_json_object(value: &Value) -> Result<String, EvaluationError> {
    let mut output = String::new();
    write_object_node(value, &mut output)?;
    Ok(output)
}

fn write_node(value: &Value, output: &mut String) -> Result<(), EvaluationError> {
    match value {
        Value::Record(record) => write_record_object(record, output),
        Value::Tuple(elements) => write_slice_array(elements, output),
        Value::String(text) => {
            write_json_string(text.content(), output);
            Ok(())
        }
        Value::Model(model) => {
            write_json_string(model.name().content(), output);
            Ok(())
        }
        Value::Integer(integer) => {
            let _ = write!(output, "{integer}");
            Ok(())
        }
        Value::Boolean(boolean) => {
            output.push_str(if *boolean { "true" } else { "false" });
            Ok(())
        }
        Value::Function(function) => write_function_object(function, output),
        Value::Set(_) | Value::Interval(_) | Value::Lazy(_) => {
            let Some(listed) = value.enumerated()? else {
                return Err(EvaluationError::evaluation(format!(
                    "Cannot convert value to JSON:\n{}",
                    shown(value)?
                )));
            };
            write_slice_array(listed.elements(), output)
        }
        _ => Err(EvaluationError::evaluation(format!(
            "Cannot convert value to JSON:\n{}",
            shown(value)?
        ))),
    }
}

fn write_array_node(value: &Value, output: &mut String) -> Result<(), EvaluationError> {
    match value {
        Value::Tuple(elements) => write_slice_array(elements, output),
        Value::Function(function) => write_function_array(function, output),
        Value::Set(_) | Value::Interval(_) | Value::Lazy(_) => {
            let Some(listed) = value.enumerated()? else {
                return Err(EvaluationError::evaluation(format!(
                    "Cannot convert value to JSON array:\n{}",
                    shown(value)?
                )));
            };
            write_slice_array(listed.elements(), output)
        }
        _ => Err(EvaluationError::evaluation(format!(
            "Cannot convert value to JSON array:\n{}",
            shown(value)?
        ))),
    }
}

fn write_object_node(value: &Value, output: &mut String) -> Result<(), EvaluationError> {
    match value {
        Value::Record(record) => write_record_object(record, output),
        Value::Tuple(elements) => {
            output.push('{');
            for (i, element) in elements.iter().enumerate() {
                if i > 0 {
                    output.push(',');
                }
                write_json_string(&i.to_string(), output);
                output.push(':');
                write_node(element, output)?;
            }
            output.push('}');
            Ok(())
        }
        Value::Function(function) => write_function_object(function, output),
        _ => Err(EvaluationError::evaluation(format!(
            "Cannot convert value to JSON object:\n{}",
            shown(value)?
        ))),
    }
}

fn write_slice_array(elements: &[Value], output: &mut String) -> Result<(), EvaluationError> {
    output.push('[');
    for (i, element) in elements.iter().enumerate() {
        if i > 0 {
            output.push(',');
        }
        write_node(element, output)?;
    }
    output.push(']');
    Ok(())
}

fn write_record_object(
    record: &Rc<RecordValue>,
    output: &mut String,
) -> Result<(), EvaluationError> {
    let normalized = record.normalized()?;
    output.push('{');
    for (i, (name, value)) in normalized
        .names()
        .iter()
        .zip(normalized.values())
        .enumerate()
    {
        if i > 0 {
            output.push(',');
        }
        write_json_string(name.content(), output);
        output.push(':');
        write_node(value, output)?;
    }
    output.push('}');
    Ok(())
}

fn write_function_array(
    function: &Rc<FunctionValue>,
    output: &mut String,
) -> Result<(), EvaluationError> {
    let normalized = function.normalized()?;
    if !is_valid_sequence(&normalized) {
        return write_function_object(&normalized, output);
    }
    write_slice_array(normalized.values(), output)
}

fn write_function_object(
    function: &Rc<FunctionValue>,
    output: &mut String,
) -> Result<(), EvaluationError> {
    let normalized = function.normalized()?;
    if is_valid_sequence(&normalized) {
        return write_slice_array(normalized.values(), output);
    }
    output.push('{');
    for (i, (key, value)) in function_domain_values(&normalized)
        .iter()
        .zip(normalized.values())
        .enumerate()
    {
        if i > 0 {
            output.push(',');
        }
        match key {
            Value::String(text) => write_json_string(text.content(), output),
            other => write_json_string(&other.print()?, output),
        }
        output.push(':');
        write_node(value, output)?;
    }
    output.push('}');
    Ok(())
}

fn is_valid_sequence(function: &FunctionValue) -> bool {
    match function.domain() {
        FunctionDomain::Interval(interval) => interval.size() == 0 || interval.low == 1,
        FunctionDomain::Listed(domain) => domain.iter().enumerate().all(|(index, key)| {
            let expected = i64::try_from(index).unwrap_or(i64::MAX) + 1;
            matches!(key, Value::Integer(integer) if i64::from(*integer) == expected)
        }),
        _ => false,
    }
}

fn write_json_string(content: &str, output: &mut String) {
    output.push('"');
    for character in content.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{08}' => output.push_str("\\b"),
            '\u{0c}' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            other if u32::from(other) < 0x20 => {
                let code = u32::from(other);
                let _ = write!(output, "\\u{code:04x}");
            }
            other => output.push(other),
        }
    }
    output.push('"');
}
