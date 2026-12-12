use std::fmt::Write as _;
use std::rc::Rc;

use crate::error::ValueError;
use crate::value::{FunctionDomain, FunctionValue, LazySet, Value};

const RECORD_ARROW: &str = " |-> ";

/// TLC lists a set of functions, records or tuples when printing it only below this size.
const ENUMERATION_BOUND: i64 = 2000;

/// TLC lists `SUBSET S` when printing it only when `S` has fewer elements than this.
const POWER_SET_BOUND: usize = 7;

/// Whether a listing error stops printing (`PrintT`) or shows the lazy set's expression.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Check {
    Trace,
    Propagate,
    Swallow,
}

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
        self.write_to(&mut output, Check::Propagate)?;
        Ok(output)
    }

    /// The value as TLC's messages show it, laid out by [`pretty`](crate::pretty); a lazy set that
    /// can't be listed shows its expression.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when a set or a function domain given by its elements can't be
    /// normalized.
    pub fn describe(&self) -> Result<String, ValueError> {
        Ok(crate::pretty(&self.describe_plain()?))
    }

    /// [`Value::describe`] on one line, before it is laid out.
    ///
    /// # Errors
    ///
    /// Gives TLC's error when a set or a function domain given by its elements can't be
    /// normalized.
    pub fn describe_plain(&self) -> Result<String, ValueError> {
        let mut output = String::new();
        self.write_to(&mut output, Check::Swallow)?;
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

    /// Formats state diagnostics with a bounded expansion of shared deferred values.
    ///
    /// # Errors
    ///
    /// Reports failures to normalize a value before printing.
    pub fn trace_text(&self) -> Result<String, ValueError> {
        let mut output = String::new();
        self.write_to(&mut output, Check::Trace)?;
        Ok(crate::pretty(&output))
    }

    fn write_deferred(
        &self,
        value: &crate::Deferred,
        output: &mut String,
        check: Check,
    ) -> Result<(), ValueError> {
        if output.len() >= 16_384 {
            if check == Check::Trace {
                output.push_str("<deferred value omitted>");
                return Ok(());
            }
            return Err(ValueError::unsupported(
                "Deferred value expansion exceeds the output limit".to_owned(),
            ));
        }
        if !value.changes.is_empty() {
            output.push('[');
        }
        let (open, separator, close) = match self {
            Value::DeferredFunction(_) => ('[', " |-> ", "]"),
            _ => ('{', " : ", " }"),
        };
        output.push(open);
        output.push_str(&value.binder);
        output.push_str(" \\in ");
        value.domain().write_to(output, check)?;
        output.push_str(separator);
        output.push_str("<expression ");
        output.push_str(&value.location);
        output.push('>');
        output.push_str(close);
        for (index, (key, result)) in value.changes.iter().enumerate() {
            output.push_str(if index == 0 { " EXCEPT ![" } else { ", ![" });
            key.write_to(output, check)?;
            output.push_str("] = ");
            result.write_to(output, check)?;
        }
        if !value.changes.is_empty() {
            output.push(']');
        }
        Ok(())
    }

    fn write_to(&self, output: &mut String, check: Check) -> Result<(), ValueError> {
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
                write_separated(&set.elements, output, check)?;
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
                write_separated(elements, output, check)?;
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
                    value.write_to(output, check)?;
                }
                output.push(']');
            }
            Value::Function(function) => write_function(function, output, check)?,
            Value::DeferredFunction(value) | Value::DeferredFilter(value) => {
                self.write_deferred(value, output, check)?;
            }
            Value::Infinite(set) => output.push_str(set.name()),
            Value::Sequences(range) => {
                output.push_str("Seq(");
                range.write_to(output, check)?;
                output.push(')');
            }
            Value::Lazy(lazy) => write_lazy(lazy, self, output, check)?,
        }
        Ok(())
    }
}

fn write_separated(values: &[Value], output: &mut String, check: Check) -> Result<(), ValueError> {
    for (i, value) in values.iter().enumerate() {
        if i > 0 {
            output.push_str(", ");
        }
        value.write_to(output, check)?;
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

fn write_function(
    function: &Rc<FunctionValue>,
    output: &mut String,
    check: Check,
) -> Result<(), ValueError> {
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
            value.write_to(output, check)?;
        }
        output.push(']');
        return Ok(());
    }
    let (is_tuple, function) = tuple_shape(function)?;
    if is_tuple {
        output.push_str("<<");
        write_separated(&function.values, output, check)?;
        output.push_str(">>");
        return Ok(());
    }
    output.push('(');
    for (i, value) in function.values.iter().enumerate() {
        if i > 0 {
            output.push_str(" @@ ");
        }
        function.domain_value(i).write_to(output, check)?;
        output.push_str(" :> ");
        value.write_to(output, check)?;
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

/// Lists the lazy set when TLC would, or gives `None` when TLC prints the expression instead.
fn listed_for_printing(
    lazy: &LazySet,
    set: &Value,
    check: Check,
) -> Result<Option<Value>, ValueError> {
    if let LazySet::PowerSet(base) = lazy {
        let small = match base.size() {
            Ok(size) => size < POWER_SET_BOUND,
            Err(_) if check == Check::Swallow => false,
            Err(error) => return Err(error),
        };
        if !small {
            return Ok(None);
        }
        return Ok(set.enumerated()?.map(Value::Set));
    }
    let attempt = || -> Result<Option<Value>, ValueError> {
        let small = match lazy {
            LazySet::Functions { domain, range } => {
                domain.is_empty_set()?
                    || function_count(domain.size()?, range.size()?) < ENUMERATION_BOUND
            }
            LazySet::Records { sets, .. } | LazySet::Product(sets) => {
                product_count(sets)? < ENUMERATION_BOUND
            }
            _ => true,
        };
        if !small {
            return Ok(None);
        }
        Ok(set.enumerated()?.map(Value::Set))
    };
    let swallowed = check == Check::Swallow && !matches!(lazy, LazySet::BigUnion(_));
    match attempt() {
        Ok(listed) => Ok(listed),
        Err(_) if swallowed => Ok(None),
        Err(error) => Err(error),
    }
}

/// The number of functions between sets of these sizes, stopping past 32 bits as TLC does.
fn function_count(domain_size: usize, range_size: usize) -> i64 {
    let range_size = i64::try_from(range_size).unwrap_or(i64::MAX);
    let mut count: i64 = 1;
    for _ in 0..domain_size {
        if count > i64::from(i32::MAX) {
            break;
        }
        count = count.saturating_mul(range_size);
    }
    count
}

fn product_count(sets: &[Value]) -> Result<i64, ValueError> {
    let mut count: i64 = 1;
    for set in sets {
        let size = i64::try_from(set.size()?).unwrap_or(i64::MAX);
        if size == 0 {
            return Ok(0);
        }
        if count <= i64::from(i32::MAX) {
            count = count.saturating_mul(size);
        }
    }
    Ok(count)
}

fn write_lazy(
    lazy: &LazySet,
    set: &Value,
    output: &mut String,
    check: Check,
) -> Result<(), ValueError> {
    if let Some(listed) = listed_for_printing(lazy, set, check)? {
        return listed.write_to(output, check);
    }
    match lazy {
        LazySet::PowerSet(base) => {
            output.push_str("SUBSET ");
            let parenthesized = match base {
                Value::Interval(_) => true,
                Value::Lazy(inner) => matches!(
                    inner.as_ref(),
                    LazySet::Union(..) | LazySet::Intersection(..) | LazySet::Difference(..)
                ),
                _ => false,
            };
            if parenthesized {
                output.push('(');
                base.write_to(output, check)?;
                output.push(')');
            } else {
                base.write_to(output, check)?;
            }
        }
        LazySet::Functions { domain, range } => {
            output.push('[');
            domain.write_to(output, check)?;
            output.push_str(" -> ");
            range.write_to(output, check)?;
            output.push(']');
        }
        LazySet::Records { names, sets } => {
            output.push('[');
            for (i, (name, field_set)) in names.iter().zip(sets).enumerate() {
                if i > 0 {
                    output.push_str(", ");
                }
                output.push_str(name.content());
                output.push_str(": ");
                field_set.write_to(output, check)?;
            }
            output.push(']');
        }
        LazySet::Product(sets) => {
            if !sets.is_empty() {
                output.push('(');
            }
            for (i, part) in sets.iter().enumerate() {
                if i > 0 {
                    output.push_str(" \\X ");
                }
                part.write_to(output, check)?;
            }
            if !sets.is_empty() {
                output.push(')');
            }
        }
        LazySet::Union(left, right) => write_binary(left, " \\cup ", right, output, check)?,
        LazySet::Intersection(left, right) => {
            write_binary(left, " \\cap ", right, output, check)?;
        }
        LazySet::Difference(left, right) => write_binary(left, " \\ ", right, output, check)?,
        LazySet::BigUnion(sets) => {
            output.push_str("UNION(");
            sets.write_to(output, check)?;
            output.push(')');
        }
    }
    Ok(())
}

fn write_binary(
    left: &Value,
    operator: &str,
    right: &Value,
    output: &mut String,
    check: Check,
) -> Result<(), ValueError> {
    write_operand(left, output, check)?;
    output.push_str(operator);
    write_operand(right, output, check)
}

/// An operand of `\cup`, `\cap` or `\`, in parentheses when it is a set TLC can go through.
fn write_operand(operand: &Value, output: &mut String, check: Check) -> Result<(), ValueError> {
    if operand.is_enumerable() {
        output.push('(');
        operand.write_to(output, check)?;
        output.push(')');
        return Ok(());
    }
    operand.write_to(output, check)
}
