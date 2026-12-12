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
    IsFiniteSet,
    SelectSeq,
    EmptyBag,
    IsABag,
    BagCardinality,
    BagIn,
    CopiesIn,
    BagCup,
    BagDiff,
    BagUnion,
    BagSubsetEqual,
    BagOfAll,
    BagToSet,
    SetToBag,
    Permutations,
    SortSeq,
    Any,
    TlcEval,
    TlcCache,
    TlcGet,
    TlcSet,
    RandomElement,
    JavaTime,
    AssertError,
    CounterExample,
    ToTrace,
    TlcGetOrDefault,
    TlcNoOp,
    TlcModelValue,
    TlcFingerprint,
    TlcEvalDefinition,
    ToJson,
    ToJsonArray,
    ToJsonObject,
    RandomSubset,
    RandomSetOfSubsets,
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
            ("TLC", "Permutations") => BuiltIn::Permutations,
            ("TLC", "SortSeq") => BuiltIn::SortSeq,
            ("TLC", "Any") => BuiltIn::Any,
            ("TLC", "TLCEval") => BuiltIn::TlcEval,
            ("TLC", "TLCGet") => BuiltIn::TlcGet,
            ("TLC", "TLCSet") => BuiltIn::TlcSet,
            ("TLC", "RandomElement") => BuiltIn::RandomElement,
            ("TLC", "JavaTime") => BuiltIn::JavaTime,
            ("TLCExt", "TLCCache") => BuiltIn::TlcCache,
            ("TLCExt", "AssertError") => BuiltIn::AssertError,
            ("TLCExt", "CounterExample") => BuiltIn::CounterExample,
            ("TLCExt", "ToTrace") => BuiltIn::ToTrace,
            ("TLCExt", "TLCGetOrDefault") => BuiltIn::TlcGetOrDefault,
            ("TLCExt", "TLCNoOp") => BuiltIn::TlcNoOp,
            ("TLCExt", "TLCModelValue") => BuiltIn::TlcModelValue,
            ("TLCExt", "TLCFP") => BuiltIn::TlcFingerprint,
            ("TLCExt", "TLCEvalDefinition") => BuiltIn::TlcEvalDefinition,
            ("FiniteSets", "Cardinality") => BuiltIn::Cardinality,
            ("FiniteSets", "IsFiniteSet") => BuiltIn::IsFiniteSet,
            ("Sequences", "Seq") => BuiltIn::Sequences,
            ("Sequences", "Len") => BuiltIn::Length,
            ("Sequences", "Append") => BuiltIn::Append,
            ("Sequences", "Head") => BuiltIn::Head,
            ("Sequences", "Tail") => BuiltIn::Tail,
            ("Sequences", "\\circ") => BuiltIn::Concatenate,
            ("Sequences", "SubSeq") => BuiltIn::SubSequence,
            ("Sequences", "SelectSeq") => BuiltIn::SelectSeq,
            ("Bags", "EmptyBag") => BuiltIn::EmptyBag,
            ("Bags", "IsABag") => BuiltIn::IsABag,
            ("Bags", "BagCardinality") => BuiltIn::BagCardinality,
            ("Bags", "BagIn") => BuiltIn::BagIn,
            ("Bags", "CopiesIn") => BuiltIn::CopiesIn,
            ("Bags", "\\oplus") => BuiltIn::BagCup,
            ("Bags", "\\ominus") => BuiltIn::BagDiff,
            ("Bags", "BagUnion") => BuiltIn::BagUnion,
            ("Bags", "\\sqsubseteq") => BuiltIn::BagSubsetEqual,
            ("Bags", "BagOfAll") => BuiltIn::BagOfAll,
            ("Bags", "BagToSet") => BuiltIn::BagToSet,
            ("Bags", "SetToBag") => BuiltIn::SetToBag,
            ("Json", "ToJson") => BuiltIn::ToJson,
            ("Json", "ToJsonArray") => BuiltIn::ToJsonArray,
            ("Json", "ToJsonObject") => BuiltIn::ToJsonObject,
            ("Randomization", "RandomSubset") => BuiltIn::RandomSubset,
            ("Randomization", "RandomSetOfSubsets") => BuiltIn::RandomSetOfSubsets,
            _ => return None,
        };
        Some(built_in)
    }

    pub(crate) fn symbol(self) -> &'static str {
        match self {
            BuiltIn::Equal => "=",
            BuiltIn::NotEqual => "/=",
            BuiltIn::In => "\\in",
            BuiltIn::NotIn => "\\notin",
            BuiltIn::Not => "~",
            BuiltIn::Equivalent => "<=>",
            BuiltIn::Union => "\\cup",
            BuiltIn::Intersection => "\\cap",
            BuiltIn::Difference => "\\",
            BuiltIn::SubsetOf => "\\subseteq",
            BuiltIn::PowerSet => "SUBSET",
            BuiltIn::BigUnion => "UNION",
            BuiltIn::Domain => "DOMAIN",
            BuiltIn::Booleans => "BOOLEAN",
            BuiltIn::True => "TRUE",
            BuiltIn::False => "FALSE",
            BuiltIn::Naturals => "Nat",
            BuiltIn::Integers => "Int",
            BuiltIn::Strings => "STRING",
            BuiltIn::Sequences => "Seq",
            BuiltIn::Plus => "+",
            BuiltIn::Minus => "-",
            BuiltIn::Times => "*",
            BuiltIn::Less => "<",
            BuiltIn::LessOrEqual => "<=",
            BuiltIn::Greater => ">",
            BuiltIn::GreaterOrEqual => ">=",
            BuiltIn::Range => "..",
            BuiltIn::Divide => "\\div",
            BuiltIn::Modulo => "%",
            BuiltIn::Power => "^",
            BuiltIn::Negate => "-.",
            BuiltIn::Print => "Print",
            BuiltIn::PrintT => "PrintT",
            BuiltIn::Assert => "Assert",
            BuiltIn::SingleFunction => ":>",
            BuiltIn::CombineFunctions => "@@",
            BuiltIn::ToString => "ToString",
            BuiltIn::Cardinality => "Cardinality",
            BuiltIn::Length => "Len",
            BuiltIn::Append => "Append",
            BuiltIn::Head => "Head",
            BuiltIn::Tail => "Tail",
            BuiltIn::Concatenate => "\\circ",
            BuiltIn::SubSequence => "SubSeq",
            BuiltIn::IsFiniteSet => "IsFiniteSet",
            BuiltIn::SelectSeq => "SelectSeq",
            BuiltIn::EmptyBag => "EmptyBag",
            BuiltIn::IsABag => "IsABag",
            BuiltIn::BagCardinality => "BagCardinality",
            BuiltIn::BagIn => "BagIn",
            BuiltIn::CopiesIn => "CopiesIn",
            BuiltIn::BagCup => "(+)",
            BuiltIn::BagDiff => "(-)",
            BuiltIn::BagUnion => "BagUnion",
            BuiltIn::BagSubsetEqual => "\\sqsubseteq",
            BuiltIn::BagOfAll => "BagOfAll",
            BuiltIn::BagToSet => "BagToSet",
            BuiltIn::SetToBag => "SetToBag",
            BuiltIn::Permutations => "Permutations",
            BuiltIn::SortSeq => "SortSeq",
            BuiltIn::Any => "Any",
            BuiltIn::TlcEval => "TLCEval",
            BuiltIn::TlcCache => "TLCCache",
            BuiltIn::TlcGet => "TLCGet",
            BuiltIn::TlcSet => "TLCSet",
            BuiltIn::RandomElement => "RandomElement",
            BuiltIn::JavaTime => "JavaTime",
            BuiltIn::AssertError => "AssertError",
            BuiltIn::CounterExample => "CounterExample",
            BuiltIn::ToTrace => "ToTrace",
            BuiltIn::TlcGetOrDefault => "TLCGetOrDefault",
            BuiltIn::TlcNoOp => "TLCNoOp",
            BuiltIn::TlcModelValue => "TLCModelValue",
            BuiltIn::TlcFingerprint => "TLCFP",
            BuiltIn::TlcEvalDefinition => "TLCEvalDefinition",
            BuiltIn::ToJson => "ToJson",
            BuiltIn::ToJsonArray => "ToJsonArray",
            BuiltIn::ToJsonObject => "ToJsonObject",
            BuiltIn::RandomSubset => "RandomSubset",
            BuiltIn::RandomSetOfSubsets => "RandomSetOfSubsets",
        }
    }

    /// The Java method TLC overrides the operator with. TLC always loads its `Integers` class,
    /// which serves the operators of `Naturals` too.
    fn java_method(self) -> Option<String> {
        let arithmetic = "Integers";
        let integer = "tlc2.value.impl.IntValue";
        let value = "tlc2.value.impl.Value";
        let boolean = "tlc2.value.IBoolValue";
        let evaluation_parameters = vec![
            "tlc2.tool.impl.Tool",
            "tla2sany.semantic.ExprOrOpArgNode[]",
            "tlc2.util.Context",
            "tlc2.tool.TLCState",
            "tlc2.tool.TLCState",
            "int",
            "tlc2.tool.coverage.CostModel",
        ];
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
            BuiltIn::TlcGet => (value, "TLCGetSet", "TLCGetEval", evaluation_parameters),
            BuiltIn::RandomSubset => (value, "Randomization", "RandomSubset", vec![value, value]),
            BuiltIn::RandomElement => (value, "TLC", "RandomElement", vec![value]),
            BuiltIn::SelectSeq => (value, "Sequences", "SelectSeq", vec![value, value]),
            BuiltIn::TlcEval => (value, "TLCEval", "tlcEval", evaluation_parameters),
            BuiltIn::TlcEvalDefinition => (value, "TLCExt", "tlcDefByName", evaluation_parameters),
            BuiltIn::Cardinality => (integer, "FiniteSets", "Cardinality", vec![value]),
            BuiltIn::IsFiniteSet => (boolean, "FiniteSets", "IsFiniteSet", vec![value]),
            BuiltIn::BagIn => (boolean, "Bags", "BagIn", vec![value, value]),
            BuiltIn::CopiesIn => (integer, "Bags", "CopiesIn", vec![value, value]),
            BuiltIn::BagCup => (value, "Bags", "BagCup", vec![value, value]),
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
    fn fingerprint(
        &mut self,
        value: &Value,
    ) -> Result<earnest_tla_values::Fingerprint, EvaluationError>;
    fn observe_runtime(&mut self);
    fn print(&mut self, line: String);
    fn intern(&mut self, content: &str) -> Value;
    fn model_value(&mut self, name: &str) -> Value;
    fn register_get_integer(&self, key: i32) -> Option<Value>;
    fn register_set_integer(&mut self, key: i32, value: Value);
    fn register_get_named(&mut self, key: &str) -> Option<Value>;
    fn all_integer(&self) -> Value;
    fn all_named(&mut self) -> Value;
    fn request_exit(&mut self);
    fn register_set_named(&mut self, key: &str, value: Value);
    fn random_index(&mut self, bound: usize) -> usize;
    fn random_unit_float(&mut self) -> f64;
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
    if matches!(
        built_in,
        BuiltIn::TlcGet
            | BuiltIn::TlcGetOrDefault
            | BuiltIn::TlcSet
            | BuiltIn::CounterExample
            | BuiltIn::RandomElement
            | BuiltIn::RandomSubset
            | BuiltIn::RandomSetOfSubsets
            | BuiltIn::JavaTime
            | BuiltIn::Print
            | BuiltIn::PrintT
    ) {
        surroundings.observe_runtime();
    }
    let result = if built_in.takes_integers() {
        apply_to_integers(built_in, arguments)
    } else {
        apply_to_values(built_in, arguments, surroundings)
    };
    wrap_java_method(built_in, result)
}

pub(crate) fn wrap_java_method(
    built_in: BuiltIn,
    result: Result<Value, EvaluationError>,
) -> Result<Value, EvaluationError> {
    result.map_err(|error| {
        if matches!(error.kind, crate::error::ErrorKind::Assertion | crate::error::ErrorKind::UnavailableRegister)
            && let Some(method) = built_in.java_method()
        {
            let mut wrapped = EvaluationError::evaluation(format!(
                "Attempted to apply the operator overridden by the Java method\n{method},\nbut it produced the following error:\n{}",
                error.message()
            ));
            if error.kind == crate::error::ErrorKind::UnavailableRegister {
                wrapped.kind = crate::error::ErrorKind::UnavailableRegister;
            }
            return wrapped;
        }
        error
    })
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

fn apply_to_integers(built_in: BuiltIn, arguments: &[Value]) -> Result<Value, EvaluationError> {
    if let [Value::Integer(operand)] = arguments {
        let operand = *operand;
        if operand == i32::MIN {
            return Err(overflow("--2147483648"));
        }
        return Ok(Value::Integer(-operand));
    }
    let [Value::Integer(left), Value::Integer(right)] = arguments else {
        if arguments
            .iter()
            .any(|argument| !matches!(argument, Value::Integer(_)))
        {
            return Err(cast_error(arguments));
        }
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
            Err(EvaluationError::failed_assert(format!(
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
        (BuiltIn::Tail, [sequence]) => sets::tail(sequence, surroundings),
        (BuiltIn::Concatenate, [first, second]) => sets::concatenate(first, second, surroundings),
        (BuiltIn::SubSequence, [sequence, from, to]) => {
            sets::sub_sequence(sequence, from, to, surroundings)
        }
        _ => apply_extended_values(built_in, arguments, surroundings),
    }
}

fn apply_extended_values(
    built_in: BuiltIn,
    arguments: &[Value],
    surroundings: &mut dyn Surroundings,
) -> Result<Value, EvaluationError> {
    match (built_in, arguments) {
        (BuiltIn::IsFiniteSet, [set]) => Ok(Value::Boolean(set.is_finite()?)),
        (BuiltIn::EmptyBag, []) => Ok(crate::bags::empty_bag()),
        (BuiltIn::IsABag, [bag]) => crate::bags::is_a_bag(bag),
        (BuiltIn::BagCardinality, [bag]) => crate::bags::bag_cardinality(bag),
        (BuiltIn::BagIn, [element, bag]) => crate::bags::bag_in(element, bag),
        (BuiltIn::CopiesIn, [element, bag]) => crate::bags::copies_in(element, bag),
        (BuiltIn::BagCup, [first, second]) => crate::bags::bag_cup(first, second),
        (BuiltIn::BagDiff, [first, second]) => crate::bags::bag_diff(first, second),
        (BuiltIn::BagUnion, [set]) => crate::bags::bag_union(set),
        (BuiltIn::BagSubsetEqual, [first, second]) => {
            crate::bags::square_subset_equal(first, second)
        }
        (BuiltIn::BagToSet, [bag]) => crate::bags::bag_to_set(bag),
        (BuiltIn::SetToBag, [set]) => crate::bags::set_to_bag(set),
        (BuiltIn::Any, []) => Ok(Value::Infinite(InfiniteSet::Any)),
        (BuiltIn::Permutations, [set]) => permutations(set),
        (BuiltIn::TlcEval, [value]) => evaluate_tlc_value(value),
        (BuiltIn::TlcGet, [key]) => tlc_get(key, surroundings),
        (BuiltIn::TlcSet, [key, value]) => tlc_set(key, value, surroundings),
        (BuiltIn::RandomElement, [set]) => random_element(set, surroundings),
        (BuiltIn::JavaTime, []) => Ok(java_time()),
        (BuiltIn::CounterExample, []) => surroundings
            .register_get_named("CounterExample")
            .ok_or_else(|| {
                EvaluationError::evaluation("CounterExample requires a postcondition".to_owned())
            }),
        (BuiltIn::ToTrace, [graph]) => to_trace(graph),
        (BuiltIn::TlcGetOrDefault, [key, default]) => {
            Ok(tlc_get_or_default(key, default, surroundings))
        }
        (BuiltIn::TlcCache, [value, _]) | (BuiltIn::TlcNoOp, [value]) => Ok(value.clone()),
        (BuiltIn::TlcModelValue, [value]) => tlc_model_value(value, surroundings),
        (BuiltIn::TlcFingerprint, [value]) => tlc_fingerprint(value, surroundings),
        (BuiltIn::ToJson, [value]) => Ok(surroundings.intern(&crate::json::to_json(value)?)),
        (BuiltIn::ToJsonArray, [value]) => {
            Ok(surroundings.intern(&crate::json::to_json_array(value)?))
        }
        (BuiltIn::ToJsonObject, [value]) => {
            Ok(surroundings.intern(&crate::json::to_json_object(value)?))
        }
        (BuiltIn::RandomSubset, [count, set]) => {
            crate::randomization::random_subset(count, set, surroundings)
        }
        (BuiltIn::RandomSetOfSubsets, [subset_count, expected_size, set]) => {
            crate::randomization::random_set_of_subsets(
                subset_count,
                expected_size,
                set,
                surroundings,
            )
        }
        _ => Err(EvaluationError::assertion(format!(
            "The operator {built_in:?} was given {} arguments.",
            arguments.len()
        ))),
    }
}

pub(crate) fn evaluate_tlc_value(value: &Value) -> Result<Value, EvaluationError> {
    let materialized = if let Some(listed) = value.enumerated()? {
        Value::Set(listed)
    } else {
        value.clone()
    };
    Ok(materialized.deep_normalized()?)
}

fn permutations(set: &Value) -> Result<Value, EvaluationError> {
    let Some(listed) = set.enumerated()? else {
        return Err(EvaluationError::evaluation(format!(
            "Applying Permutations to the following value,\nwhich is not a finite set:\n{}",
            shown(set)?
        )));
    };
    let elements = listed.elements();
    if elements.is_empty() {
        let empty_tuple = Value::Tuple(Rc::from([]));
        let result = SetValue::new(vec![empty_tuple]);
        return Ok(Value::Set(Rc::new(result).normalized()?));
    }
    let mut permutation = elements.to_vec();
    let mut all = Vec::new();
    collect_permutations(elements, &mut permutation, 0, &mut all);
    let result = SetValue::new(all);
    Ok(Value::Set(Rc::new(result).normalized()?))
}

fn collect_permutations(
    domain: &[Value],
    current: &mut [Value],
    start: usize,
    output: &mut Vec<Value>,
) {
    if start == current.len() {
        let function = FunctionValue::over_listed(domain.to_vec(), current.to_vec());
        output.push(Value::Function(Rc::new(function)));
        return;
    }
    for i in start..current.len() {
        current.swap(start, i);
        collect_permutations(domain, current, start + 1, output);
        current.swap(start, i);
    }
}

fn tlc_get(key: &Value, surroundings: &mut dyn Surroundings) -> Result<Value, EvaluationError> {
    match key {
        Value::Integer(index) if *index >= 0 => {
            if let Some(value) = surroundings.register_get_integer(*index) {
                return Ok(value);
            }
            Err(EvaluationError::unavailable_register(format!(
                "TLCGet({index}) was undefined."
            )))
        }
        Value::String(text) if text.content() == "all" => Ok(surroundings.all_integer()),
        Value::String(text) if text.content() == "all:named" => Ok(surroundings.all_named()),
        Value::String(text)
            if text.content().starts_with("s:")
                || matches!(
                    text.content(),
                    "config"
                        | "spec"
                        | "stats"
                        | "duration"
                        | "generated"
                        | "distinct"
                        | "diameter"
                        | "level"
                        | "queue"
                ) =>
        {
            if let Some(value) = surroundings.register_get_named(text.content()) {
                return Ok(value);
            }
            Err(EvaluationError::unavailable_register(format!(
                "TLCGet({}) was undefined.",
                text.content()
            )))
        }
        _ => Err(EvaluationError::assertion(format!(
            "The argument of TLCGet should be a nonnegative integer, but instead it is:\n{}",
            shown(key)?
        ))),
    }
}

fn tlc_set(
    key: &Value,
    value: &Value,
    surroundings: &mut dyn Surroundings,
) -> Result<Value, EvaluationError> {
    match key {
        Value::Integer(index) if *index >= 0 => {
            surroundings.register_set_integer(*index, value.clone());
            Ok(Value::Boolean(true))
        }
        Value::String(text) if text.content().starts_with("s:") => {
            surroundings.register_set_named(text.content(), value.clone());
            Ok(Value::Boolean(true))
        }
        Value::String(text) if matches!(text.content(), "exit" | "pause") => {
            if matches!(value, Value::Boolean(true)) {
                if text.content() == "pause" {
                    return Err(EvaluationError::unsupported(
                        "Interactive TLC pause".to_owned(),
                    ));
                }
                surroundings.request_exit();
            }
            Ok(Value::Boolean(true))
        }
        _ => Err(EvaluationError::evaluation(format!(
            "The first argument of TLCSet should be a nonnegative integer, but instead it is:\n{}",
            shown(key)?
        ))),
    }
}

fn tlc_get_or_default(key: &Value, default: &Value, surroundings: &mut dyn Surroundings) -> Value {
    match key {
        Value::Integer(index) if *index >= 0 => surroundings
            .register_get_integer(*index)
            .unwrap_or_else(|| default.clone()),
        Value::String(text) if text.content().starts_with("s:") => surroundings
            .register_get_named(text.content())
            .unwrap_or_else(|| default.clone()),
        _ => default.clone(),
    }
}

fn random_element(
    set: &Value,
    surroundings: &mut dyn Surroundings,
) -> Result<Value, EvaluationError> {
    let Some(listed) = set.enumerated()? else {
        return Err(EvaluationError::evaluation(format!(
            "Applying RandomElement to the following value,\nwhich is not a finite set:\n{}",
            shown(set)?
        )));
    };
    let elements = listed.elements();
    if elements.is_empty() {
        return Err(EvaluationError::assertion(
            "Index 0 out of bounds for length 0".to_owned(),
        ));
    }
    let choice = surroundings.random_index(elements.len());
    Ok(elements[choice].clone())
}

fn java_time() -> Value {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    let bytes = seconds.to_le_bytes();
    Value::Integer(i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn tlc_model_value(
    value: &Value,
    surroundings: &mut dyn Surroundings,
) -> Result<Value, EvaluationError> {
    let Value::String(text) = value else {
        return Err(EvaluationError::evaluation(format!(
            "The argument of ModelValue should be a string, but instead it is:\n{}",
            shown(value)?
        )));
    };
    Ok(surroundings.model_value(text.content()))
}

fn tlc_fingerprint(
    value: &Value,
    surroundings: &mut dyn Surroundings,
) -> Result<Value, EvaluationError> {
    let normalized = value.deep_normalized()?;
    let fingerprint = surroundings.fingerprint(&normalized)?;
    let bytes = fingerprint.raw().to_le_bytes();
    Ok(Value::Integer(i32::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3],
    ])))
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

fn to_trace(graph: &Value) -> Result<Value, EvaluationError> {
    let invalid = || {
        EvaluationError::evaluation(
            "ToTrace expects a counterexample with numbered states".to_owned(),
        )
    };
    let record = graph.as_record()?.ok_or_else(invalid)?;
    let index = record
        .names()
        .iter()
        .position(|name| name.content() == "state")
        .ok_or_else(invalid)?;
    let states = record.values()[index].enumerate()?;
    let mut trace = Vec::with_capacity(states.len());
    for state in states {
        let pair = state.as_tuple().ok_or_else(invalid)?;
        let [Value::Integer(number), value] = pair.as_ref() else {
            return Err(invalid());
        };
        if usize::try_from(*number).ok() != Some(trace.len() + 1) {
            return Err(invalid());
        }
        trace.push(value.clone());
    }
    Ok(Value::Tuple(trace.into()))
}
