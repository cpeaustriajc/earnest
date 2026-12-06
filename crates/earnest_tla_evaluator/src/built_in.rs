use std::cmp::Ordering;
use std::rc::Rc;

use earnest_tla_values::{FunctionDomain, FunctionValue, InfiniteSet, Interval, SetValue, Value};

use crate::error::EvaluationError;
use crate::sets;

/// An operator TLC computes itself: one of the language, or one of a standard module that TLC
/// implements in Java instead of evaluating its TLA+ definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BuiltIn {
    Equal,
    NotEqual,
    In,
    NotIn,
    Not,
    Equivalent,
    Union,
    Intersection,
    Difference,
    SubsetOf,
    PowerSet,
    BigUnion,
    Domain,
    Booleans,
    True,
    False,
    Naturals,
    Integers,
    Strings,
    Sequences,
    Plus,
    Minus,
    Times,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Range,
    Divide,
    Modulo,
    Power,
    Negate,
    Print,
    PrintT,
    Assert,
    SingleFunction,
    CombineFunctions,
    ToString,
    Cardinality,
    Length,
    Append,
    Head,
    Tail,
    Concatenate,
    SubSequence,
}

impl BuiltIn {
    /// The operator the language itself gives this name, written as SANY writes it.
    pub(crate) fn of_language(name: &str) -> Option<BuiltIn> {
        let built_in = match name {
            "=" => BuiltIn::Equal,
            "/=" => BuiltIn::NotEqual,
            "\\in" => BuiltIn::In,
            "\\notin" => BuiltIn::NotIn,
            "~" => BuiltIn::Not,
            "<=>" => BuiltIn::Equivalent,
            "\\cup" => BuiltIn::Union,
            "\\cap" => BuiltIn::Intersection,
            "\\" => BuiltIn::Difference,
            "\\subseteq" => BuiltIn::SubsetOf,
            "SUBSET" => BuiltIn::PowerSet,
            "UNION" => BuiltIn::BigUnion,
            "DOMAIN" => BuiltIn::Domain,
            "BOOLEAN" => BuiltIn::Booleans,
            "STRING" => BuiltIn::Strings,
            "TRUE" => BuiltIn::True,
            "FALSE" => BuiltIn::False,
            _ => return None,
        };
        Some(built_in)
    }

    /// The Java override TLC uses in place of the definition `name` of the standard module
    /// `module`.
    pub(crate) fn of_module(module: &str, name: &str) -> Option<BuiltIn> {
        let built_in = match (module, name) {
            ("Naturals", "Nat") => BuiltIn::Naturals,
            ("Naturals", "+") => BuiltIn::Plus,
            ("Naturals", "-") => BuiltIn::Minus,
            ("Naturals", "*") => BuiltIn::Times,
            ("Naturals", "<") => BuiltIn::Less,
            ("Naturals", "<=") => BuiltIn::LessOrEqual,
            ("Naturals", ">") => BuiltIn::Greater,
            ("Naturals", ">=") => BuiltIn::GreaterOrEqual,
            ("Naturals", "..") => BuiltIn::Range,
            ("Naturals", "\\div") => BuiltIn::Divide,
            ("Naturals", "%") => BuiltIn::Modulo,
            ("Naturals", "^") => BuiltIn::Power,
            ("Integers", "Int") => BuiltIn::Integers,
            ("Integers", "-.") => BuiltIn::Negate,
            ("TLC", "Print") => BuiltIn::Print,
            ("TLC", "PrintT") => BuiltIn::PrintT,
            ("TLC", "Assert") => BuiltIn::Assert,
            ("TLC", ":>") => BuiltIn::SingleFunction,
            ("TLC", "@@") => BuiltIn::CombineFunctions,
            ("TLC", "ToString") => BuiltIn::ToString,
            ("FiniteSets", "Cardinality") => BuiltIn::Cardinality,
            ("Sequences", "Seq") => BuiltIn::Sequences,
            ("Sequences", "Len") => BuiltIn::Length,
            ("Sequences", "Append") => BuiltIn::Append,
            ("Sequences", "Head") => BuiltIn::Head,
            ("Sequences", "Tail") => BuiltIn::Tail,
            ("Sequences", "\\circ") => BuiltIn::Concatenate,
            ("Sequences", "SubSeq") => BuiltIn::SubSequence,
            _ => return None,
        };
        Some(built_in)
    }

    /// The Java method TLC overrides the operator with. TLC always loads its `Integers` class,
    /// which serves the operators of `Naturals` too.
    fn java_method(self) -> Option<String> {
        let arithmetic = "Integers";
        let integer = "tlc2.value.impl.IntValue";
        let value = "tlc2.value.impl.Value";
        let (returned, owner, method, parameters) = match self {
            BuiltIn::Plus => (integer, arithmetic, "Plus", vec![integer, integer]),
            BuiltIn::Minus => (integer, arithmetic, "Minus", vec![integer, integer]),
            BuiltIn::Times => (integer, arithmetic, "Times", vec![integer, integer]),
            BuiltIn::Range => (
                "tlc2.value.impl.IntervalValue",
                arithmetic,
                "DotDot",
                vec![integer, integer],
            ),
            BuiltIn::Divide => (integer, arithmetic, "Divide", vec![integer, integer]),
            BuiltIn::Modulo => (integer, arithmetic, "Mod", vec![integer, integer]),
            BuiltIn::Power => (integer, arithmetic, "Expt", vec![integer, integer]),
            BuiltIn::Negate => (integer, "Integers", "Neg", vec![integer]),
            BuiltIn::Print => (value, "TLC", "Print", vec![value, value]),
            BuiltIn::PrintT => (value, "TLC", "PrintT", vec![value]),
            BuiltIn::Assert => (value, "TLC", "Assert", vec![value, value]),
            BuiltIn::SingleFunction => (value, "TLC", "MakeFcn", vec![value, value]),
            BuiltIn::CombineFunctions => (value, "TLC", "CombineFcn", vec![value, value]),
            BuiltIn::ToString => (value, "TLC", "ToString", vec![value]),
            BuiltIn::Cardinality => (integer, "FiniteSets", "Cardinality", vec![value]),
            _ => return None,
        };
        Some(format!(
            "public static {returned} tlc2.module.{owner}.{method}({})",
            parameters.join(",")
        ))
    }

    fn takes_integers(self) -> bool {
        matches!(
            self,
            BuiltIn::Plus
                | BuiltIn::Minus
                | BuiltIn::Times
                | BuiltIn::Range
                | BuiltIn::Divide
                | BuiltIn::Modulo
                | BuiltIn::Power
                | BuiltIn::Negate
        )
    }
}

/// What a built-in operator needs from the evaluation around it.
pub(crate) trait Surroundings {
    fn print(&mut self, line: String);
    fn intern(&mut self, content: &str) -> Value;
}

/// Applies a built-in operator to its evaluated arguments, as TLC does.
///
/// Inside a Java override, TLC's own errors pass on; any other is wrapped in a message naming
/// the method.
pub(crate) fn apply(
    built_in: BuiltIn,
    arguments: &[Value],
    surroundings: &mut dyn Surroundings,
) -> Result<Value, EvaluationError> {
    let result = if built_in.takes_integers() {
        match integers(arguments) {
            Some(integers) => apply_to_integers(built_in, &integers),
            None => Err(cast_error(arguments)),
        }
    } else {
        apply_to_values(built_in, arguments, surroundings)
    };
    match (result, built_in.java_method()) {
        (Err(error), Some(method)) if error.kind == crate::error::ErrorKind::Assertion => {
            Err(EvaluationError::evaluation(format!(
                "Attempted to apply the operator overridden by the Java method\n{method},\nbut it produced the following error:\n{}",
                error.message()
            )))
        }
        (result, _) => result,
    }
}

fn integers(arguments: &[Value]) -> Option<Vec<i32>> {
    arguments
        .iter()
        .map(|argument| match argument {
            Value::Integer(integer) => Some(*integer),
            _ => None,
        })
        .collect()
}

fn cast_error(arguments: &[Value]) -> EvaluationError {
    let wrong = arguments
        .iter()
        .find(|argument| !matches!(argument, Value::Integer(_)))
        .map_or("Value", java_class);
    EvaluationError::assertion(format!(
        "Cannot cast tlc2.value.impl.{wrong} to tlc2.value.impl.IntValue"
    ))
}

/// The name of TLC's Java class for a value of this kind.
pub(crate) fn java_class(value: &Value) -> &'static str {
    match value {
        Value::Boolean(_) => "BoolValue",
        Value::Integer(_) => "IntValue",
        Value::String(_) => "StringValue",
        Value::Model(_) => "ModelValue",
        Value::Set(_) => "SetEnumValue",
        Value::Interval(_) => "IntervalValue",
        Value::Tuple(_) => "TupleValue",
        Value::Record(_) => "RecordValue",
        Value::Function(_) => "FcnRcdValue",
        _ => "UserValue",
    }
}

fn overflow(computation: &str) -> EvaluationError {
    EvaluationError::evaluation(format!("Overflow when computing {computation}"))
}

fn apply_to_integers(built_in: BuiltIn, integers: &[i32]) -> Result<Value, EvaluationError> {
    if let [operand] = integers {
        let operand = *operand;
        if operand == i32::MIN {
            return Err(overflow("--2147483648"));
        }
        return Ok(Value::Integer(-operand));
    }
    let [left, right] = integers else {
        return Err(EvaluationError::assertion(
            "wrong number of arguments".to_owned(),
        ));
    };
    let (left, right) = (*left, *right);
    let value = match built_in {
        BuiltIn::Plus => {
            let sum = left
                .checked_add(right)
                .ok_or_else(|| overflow(&format!("{left}+{right}")))?;
            Value::Integer(sum)
        }
        BuiltIn::Minus => {
            let difference = left
                .checked_sub(right)
                .ok_or_else(|| overflow(&format!("{left}-{right}")))?;
            Value::Integer(difference)
        }
        BuiltIn::Times => {
            let product = left
                .checked_mul(right)
                .ok_or_else(|| overflow(&format!("{left}*{right}")))?;
            Value::Integer(product)
        }
        BuiltIn::Range => Value::Interval(Interval {
            low: left,
            high: right,
        }),
        BuiltIn::Divide => Value::Integer(divide(left, right)?),
        BuiltIn::Modulo => {
            if right <= 0 {
                return Err(EvaluationError::evaluation(format!(
                    "The second argument of % should be a positive number, but instead it is:\n{right}"
                )));
            }
            Value::Integer(left.rem_euclid(right))
        }
        BuiltIn::Power => Value::Integer(power(left, right)?),
        _ => {
            return Err(EvaluationError::assertion(
                "not an arithmetic operator".to_owned(),
            ));
        }
    };
    Ok(value)
}

fn divide(left: i32, right: i32) -> Result<i32, EvaluationError> {
    if right == 0 {
        return Err(EvaluationError::evaluation(
            "The second argument of \\div is 0.".to_owned(),
        ));
    }
    if left == i32::MIN && right == -1 {
        return Err(overflow("-2147483648 \\div -1"));
    }
    let mut quotient = left / right;
    let signs_differ = (left < 0 && right > 0) || (left > 0 && right < 0);
    if signs_differ && quotient * right != left {
        quotient -= 1;
    }
    Ok(quotient)
}

fn power(base: i32, exponent: i32) -> Result<i32, EvaluationError> {
    if exponent < 0 {
        return Err(EvaluationError::evaluation(format!(
            "The second argument of ^ should be a natural number, but instead it is:\n{exponent}"
        )));
    }
    if exponent == 0 {
        if base == 0 {
            return Err(EvaluationError::evaluation("0^0 is undefined.".to_owned()));
        }
        return Ok(1);
    }
    let mut result = i64::from(base);
    for _ in 1..exponent {
        result *= i64::from(base);
        if result < i64::from(i32::MIN) || result > i64::from(i32::MAX) {
            return Err(overflow(&format!("{base}^{exponent}")));
        }
    }
    Ok(i32::try_from(result).unwrap_or(i32::MAX))
}

fn shown(value: &Value) -> Result<String, EvaluationError> {
    Ok(value.describe()?)
}

fn apply_to_values(
    built_in: BuiltIn,
    arguments: &[Value],
    surroundings: &mut dyn Surroundings,
) -> Result<Value, EvaluationError> {
    match (built_in, arguments) {
        (BuiltIn::True, []) => Ok(Value::Boolean(true)),
        (BuiltIn::False, []) => Ok(Value::Boolean(false)),
        (BuiltIn::Booleans, []) => {
            let set = SetValue::new(vec![Value::Boolean(false), Value::Boolean(true)]);
            Ok(Value::Set(Rc::new(set).normalized()?))
        }
        (BuiltIn::Naturals, []) => Ok(Value::Infinite(InfiniteSet::Naturals)),
        (BuiltIn::Integers, []) => Ok(Value::Infinite(InfiniteSet::Integers)),
        (BuiltIn::Strings, []) => Ok(Value::Infinite(InfiniteSet::Strings)),
        (BuiltIn::Sequences, [range]) => Ok(Value::Sequences(Rc::new(range.clone()))),
        (BuiltIn::Equal, [left, right]) => Ok(Value::Boolean(left.equals(right)?)),
        (BuiltIn::NotEqual, [left, right]) => Ok(Value::Boolean(!left.equals(right)?)),
        (BuiltIn::In, [element, set]) => Ok(Value::Boolean(set.contains(element)?)),
        (BuiltIn::NotIn, [element, set]) => Ok(Value::Boolean(!set.contains(element)?)),
        (BuiltIn::Not, [operand]) => match operand {
            Value::Boolean(value) => Ok(Value::Boolean(!value)),
            _ => Err(EvaluationError::evaluation(format!(
                "Attempted to apply the operator ~ to a non-boolean\n({}).",
                shown(operand)?
            ))),
        },
        (BuiltIn::Equivalent, [left, right]) => match (left, right) {
            (Value::Boolean(left), Value::Boolean(right)) => Ok(Value::Boolean(left == right)),
            _ => Err(EvaluationError::evaluation(
                "Attempted to apply <=> to a non-boolean.".to_owned(),
            )),
        },
        (BuiltIn::Union, [left, right]) => Ok(left.union(right)?),
        (BuiltIn::Intersection, [left, right]) => Ok(left.intersection(right)?),
        (BuiltIn::Difference, [left, right]) => Ok(left.difference(right)?),
        (BuiltIn::SubsetOf, [left, right]) => sets::subset_of(left, right),
        (BuiltIn::PowerSet, [set]) => Ok(set.power_set()),
        (BuiltIn::BigUnion, [set]) => Ok(set.big_union()?),
        (BuiltIn::Domain, [function]) => sets::domain(function),
        (BuiltIn::Less, [left, right]) => compare_integers(left, right, "<", Ordering::is_lt),
        (BuiltIn::LessOrEqual, [left, right]) => {
            compare_integers(left, right, "<=", Ordering::is_le)
        }
        (BuiltIn::Greater, [left, right]) => compare_integers(left, right, ">", Ordering::is_gt),
        (BuiltIn::GreaterOrEqual, [left, right]) => {
            compare_integers(left, right, ">=", Ordering::is_ge)
        }
        (BuiltIn::PrintT, [value]) => {
            let line = value.deep_normalized()?.print_pretty()?;
            surroundings.print(line);
            Ok(Value::Boolean(true))
        }
        (BuiltIn::Print, [first, second]) => {
            let first_line = first.deep_normalized()?.print_pretty()?;
            let second_line = second.deep_normalized()?.print_pretty()?;
            surroundings.print(format!("{first_line}  {second_line}"));
            Ok(second.clone())
        }
        (BuiltIn::Assert, [condition, message]) => {
            if let Value::Boolean(true) = condition {
                return Ok(condition.clone());
            }
            Err(EvaluationError::evaluation(format!(
                "The first argument of Assert evaluated to FALSE; the second argument was:\n{}",
                shown(message)?
            )))
        }
        (BuiltIn::SingleFunction, [domain, value]) => {
            let function = FunctionValue::over_listed(vec![domain.clone()], vec![value.clone()]);
            Ok(Value::Function(Rc::new(function)))
        }
        (BuiltIn::CombineFunctions, [first, second]) => sets::combine_functions(first, second),
        (BuiltIn::ToString, [value]) => {
            let text = value.print()?;
            Ok(surroundings.intern(&text))
        }
        (BuiltIn::Cardinality, [set]) => sets::cardinality(set),
        (BuiltIn::Length, [sequence]) => sets::length(sequence),
        (BuiltIn::Append, [sequence, element]) => sets::append(sequence, element),
        (BuiltIn::Head, [sequence]) => sets::head(sequence),
        (BuiltIn::Tail, [sequence]) => sets::tail(sequence),
        (BuiltIn::Concatenate, [first, second]) => sets::concatenate(first, second),
        (BuiltIn::SubSequence, [sequence, from, to]) => sets::sub_sequence(sequence, from, to),
        _ => Err(EvaluationError::assertion(format!(
            "The operator {built_in:?} was given {} arguments.",
            arguments.len()
        ))),
    }
}

fn compare_integers(
    left: &Value,
    right: &Value,
    operator: &str,
    holds: fn(Ordering) -> bool,
) -> Result<Value, EvaluationError> {
    let Value::Integer(left_integer) = left else {
        return Err(argument_error("first", operator, left));
    };
    let Value::Integer(right_integer) = right else {
        return Err(argument_error("second", operator, right));
    };
    Ok(Value::Boolean(holds(left_integer.cmp(right_integer))))
}

fn argument_error(position: &str, operator: &str, value: &Value) -> EvaluationError {
    let shown = value.describe().unwrap_or_default();
    EvaluationError::evaluation(format!(
        "The {position} argument of {operator} should be an integer, but instead it is:\n{shown}"
    ))
}

pub(crate) fn function_domain_values(function: &FunctionValue) -> Vec<Value> {
    match function.domain() {
        FunctionDomain::Interval(interval) => {
            if interval.high < interval.low {
                return Vec::new();
            }
            (interval.low..=interval.high).map(Value::Integer).collect()
        }
        FunctionDomain::Listed(domain) => domain.clone(),
        _ => Vec::new(),
    }
}
