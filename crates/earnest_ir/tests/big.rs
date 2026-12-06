//! Whole numbers of any size, as a Quint model has them: a prepared [`Code`] made with
//! [`Code::of_any_size`] and the reference walk in a frame of Quint's numbers give the number
//! exact arithmetic gives, where a plain code gives [`Fault::Overflow`].

use earnest_ir::Scalar;
use earnest_ir::{
    Code, Expression, Fault, Frame, Math, Operator, Order, SequenceOperator, eval, truth,
};
use earnest_value::{BigInt, Notation, Quint, Value};
use proptest::prelude::*;
use std::collections::BTreeSet;

const SLOTS: usize = 2;

fn quint() -> Notation {
    Notation::Quint(Quint::default())
}

fn big(text: &str) -> BigInt {
    text.parse().expect("digits")
}

fn number(text: &str) -> Value {
    Value::whole(big(text))
}

fn apply(operator: Operator, arguments: Vec<Expression>) -> Expression {
    Expression::Apply(operator, arguments)
}

fn constant(value: Value) -> Expression {
    Expression::Const(value)
}

#[derive(Debug)]
struct Gave(Result<Value, Fault>);

fn both(expression: &Expression, state: &[Value]) -> Gave {
    let reference = eval(
        expression,
        &mut Frame::new(state, SLOTS).numbers_of(quint()),
    );
    let prepared = Code::new(expression.clone())
        .of_any_size()
        .eval(&mut Frame::new(state, SLOTS));
    assert_eq!(
        reference, prepared,
        "the walk and the code agree on {expression:?}"
    );
    let tested = Code::new(expression.clone())
        .of_any_size()
        .scalar(&mut Frame::new(state, SLOTS));
    assert_eq!(
        tested.is_err(),
        reference.is_err(),
        "`scalar` faults exactly when `eval` does on {expression:?}"
    );
    let code = Code::new(expression.clone()).of_any_size();
    let mut valued = Frame::new(state, SLOTS);
    let mut scalar = Frame::new(state, SLOTS);
    let _ = code.eval(&mut valued);
    assert_eq!(
        code.scalar(&mut scalar),
        reference.clone().map(|value| match value {
            Value::Int(number) => Scalar::Int(number),
            Value::Bool(flag) => Scalar::Bool(flag),
            _ => Scalar::Other,
        }),
        "`scalar` gives the number or `Other` for one past 64 bits on {expression:?}"
    );
    assert_eq!(
        scalar.computed_beyond_32_bits(),
        valued.computed_beyond_32_bits(),
        "`scalar` notes a number beyond 32 bits as `eval` does on {expression:?}"
    );
    Gave(reference)
}

fn exact(math: Math, left: i64, right: i64) -> Option<BigInt> {
    let (left, right) = (BigInt::from(left), BigInt::from(right));
    match math {
        Math::Add => Some(left + right),
        Math::Subtract => Some(left - right),
        Math::Multiply => Some(left * right),
        _ => None,
    }
}

fn whole(found: &Result<Value, Fault>) -> BigInt {
    found
        .as_ref()
        .ok()
        .and_then(Value::whole_number)
        .unwrap_or_else(|| panic!("a whole number, not {found:?}"))
}

fn floored_laws(left: &BigInt, right: &BigInt, quotient: &BigInt, remainder: &BigInt) -> bool {
    let rebuilt = right * quotient + remainder == *left;
    let between = if *right > BigInt::ZERO {
        BigInt::ZERO <= *remainder && remainder < right
    } else {
        right < remainder && *remainder <= BigInt::ZERO
    };
    rebuilt && between
}

fn divided(left: &BigInt, right: &BigInt) -> (Result<Value, Fault>, Result<Value, Fault>) {
    let (first, second) = (Value::whole(left.clone()), Value::whole(right.clone()));
    let state = [first, second];
    let of = |math| {
        apply(
            Operator::Math(math),
            vec![Expression::Field(0), Expression::Field(1)],
        )
    };
    (
        both(&of(Math::Divide), &state).0,
        both(&of(Math::Remainder), &state).0,
    )
}

fn holds_floored(left: &BigInt, right: &BigInt) -> Result<(), TestCaseError> {
    let (quotient, remainder) = divided(left, right);
    if *right == BigInt::ZERO {
        prop_assert_eq!(quotient, Err(Fault::ByZero));
        prop_assert_eq!(remainder, Err(Fault::ByZero));
        return Ok(());
    }
    let (quotient, remainder) = (whole(&quotient), whole(&remainder));
    prop_assert!(
        floored_laws(left, right, &quotient, &remainder),
        "{left} / {right} gave {quotient} and {left} % {right} gave {remainder}"
    );
    Ok(())
}

fn maths() -> impl Strategy<Value = Math> {
    prop_oneof![
        Just(Math::Add),
        Just(Math::Subtract),
        Just(Math::Multiply),
        Just(Math::Remainder),
        Just(Math::Divide),
    ]
}

fn edges() -> impl Strategy<Value = i64> {
    prop_oneof![
        any::<i64>(),
        Just(i64::MAX),
        Just(i64::MIN),
        Just(i64::MAX - 1),
        Just(-1_i64),
        Just(0_i64),
        Just(2_i64),
    ]
}

proptest! {
    #[test]
    fn arithmetic_on_fields_gives_the_exact_number(
        math in maths(),
        left in edges(),
        right in edges(),
    ) {
        let expression = apply(Operator::Math(math), vec![Expression::Field(0), Expression::Field(1)]);
        let state = [Value::Int(left), Value::Int(right)];
        let found = both(&expression, &state).0;
        if let Some(answer) = exact(math, left, right) {
            prop_assert_eq!(found, Ok(Value::whole(answer)));
        }
    }

    #[test]
    fn division_and_remainder_floor_for_every_sign_and_size(
        left in edges(),
        right in edges(),
        wide in 0_u32..3,
    ) {
        let scale = BigInt::from(i64::MAX).pow(wide);
        holds_floored(&(BigInt::from(left) * &scale), &BigInt::from(right))?;
        holds_floored(&(BigInt::from(left) * &scale), &(BigInt::from(right) * &scale))?;
        holds_floored(&BigInt::from(left), &(BigInt::from(right) * &scale))?;
    }

    #[test]
    fn arithmetic_on_numbers_past_64_bits_gives_the_exact_number(
        math in maths(),
        left in edges(),
        right in edges(),
    ) {
        let wide = BigInt::from(i64::MAX) * 4;
        let expression = apply(Operator::Math(math), vec![Expression::Field(0), Expression::Field(1)]);
        let state = [Value::whole(&wide + left), Value::whole(&wide + right)];
        let found = both(&expression, &state).0;
        let (first, second) = (&wide + left, &wide + right);
        let answer = match math {
            Math::Add => Some(first + second),
            Math::Subtract => Some(first - second),
            Math::Multiply => Some(first * second),
            _ => None,
        };
        if let Some(answer) = answer {
            prop_assert_eq!(found, Ok(Value::whole(answer)));
        }
    }

    #[test]
    fn a_plain_code_still_faults_past_64_bits(left in edges(), right in edges()) {
        let expression = apply(Operator::Math(Math::Multiply), vec![Expression::Field(0), Expression::Field(1)]);
        let state = [Value::Int(left), Value::Int(right)];
        let found = Code::new(expression).eval(&mut Frame::new(&state, SLOTS));
        let expected = left.checked_mul(right).map(Value::Int).ok_or(Fault::Overflow);
        prop_assert_eq!(found, expected);
    }

    #[test]
    fn numbers_of_any_size_sort_as_numbers(left in edges(), right in edges(), wide in 0_u32..3) {
        let scale: BigInt = BigInt::from(i64::MAX) * BigInt::from(wide) + 1;
        let first: BigInt = BigInt::from(left) * &scale;
        let second: BigInt = BigInt::from(right) * &scale;
        prop_assert_eq!(
            Value::whole(first.clone()).cmp(&Value::whole(second.clone())),
            first.cmp(&second)
        );
        let expression = apply(
            Operator::Order(Order::Less),
            vec![constant(Value::whole(first.clone())), Expression::Field(0)],
        );
        let state = [Value::whole(second.clone())];
        prop_assert_eq!(both(&expression, &state).0, Ok(Value::Bool(first < second)));
        prop_assert_eq!(
            Code::new(expression).of_any_size().truth(&mut Frame::new(&state, SLOTS)),
            Ok(first < second)
        );
    }
}

#[test]
fn a_number_has_one_value_whatever_built_it() {
    assert_eq!(Value::whole(BigInt::from(7)), Value::Int(7));
    assert_eq!(number("9223372036854775807"), Value::Int(i64::MAX));
    assert!(matches!(number("9223372036854775808"), Value::Big(_)));
    let sum = apply(
        Operator::Math(Math::Add),
        vec![constant(Value::Int(i64::MAX)), constant(Value::Int(1))],
    );
    let back = apply(
        Operator::Math(Math::Subtract),
        vec![sum, constant(Value::Int(1))],
    );
    assert_eq!(both(&back, &[]).0, Ok(Value::Int(i64::MAX)));
}

#[test]
fn negation_and_powers_leave_64_bits() {
    let negated = apply(Operator::Negate, vec![constant(Value::Int(i64::MIN))]);
    assert_eq!(both(&negated, &[]).0, Ok(number("9223372036854775808")));
    let power = apply(
        Operator::Power,
        vec![constant(Value::Int(2)), constant(Value::Int(70))],
    );
    assert_eq!(both(&power, &[]).0, Ok(number("1180591620717411303424")));
    let huge = apply(
        Operator::Power,
        vec![constant(Value::Int(2)), constant(number("4294967296"))],
    );
    assert_eq!(both(&huge, &[]).0, Err(Fault::Overflow));
    let negative = apply(
        Operator::Power,
        vec![constant(Value::Int(2)), constant(Value::Int(-1))],
    );
    assert_eq!(both(&negative, &[]).0, Err(Fault::Undefined));
}

#[test]
fn division_floors_and_the_remainder_follows_for_all_four_signs() {
    let past = "18446744073709551616";
    let cases = [
        ("-7", "2", "-4", "1"),
        ("7", "-2", "-4", "-1"),
        ("-7", "-2", "3", "-1"),
        ("7", "2", "3", "1"),
        ("-18446744073709551617", "2", "-9223372036854775809", "1"),
        ("18446744073709551617", "-2", "-9223372036854775809", "-1"),
        ("-18446744073709551617", "-2", "9223372036854775808", "-1"),
        ("-7", past, "-1", "18446744073709551609"),
        ("7", "-18446744073709551616", "-1", "-18446744073709551609"),
        ("-9223372036854775808", "-1", "9223372036854775808", "0"),
    ];
    for (left, right, quotient, remainder) in cases {
        let (found_quotient, found_remainder) = divided(&big(left), &big(right));
        assert_eq!(found_quotient, Ok(number(quotient)), "{left} / {right}");
        assert_eq!(found_remainder, Ok(number(remainder)), "{left} % {right}");
    }
}

#[test]
fn a_negative_field_by_a_constant_floors_in_values_and_in_tests() {
    for (math, answer) in [(Math::Divide, -4), (Math::Remainder, 1)] {
        let part = apply(
            Operator::Math(math),
            vec![Expression::Field(0), constant(Value::Int(2))],
        );
        let state = [Value::Int(-7)];
        assert_eq!(both(&part, &state).0, Ok(Value::Int(answer)));
        let test = apply(Operator::Equal, vec![part, constant(Value::Int(answer))]);
        let reference = truth(&test, &mut Frame::new(&state, SLOTS).numbers_of(quint()));
        let prepared = Code::new(test)
            .of_any_size()
            .truth(&mut Frame::new(&state, SLOTS));
        assert_eq!((reference, prepared), (Ok(true), Ok(true)));
    }
}

#[test]
fn division_by_zero_stays_a_fault_at_every_size() {
    for left in [
        "-7",
        "0",
        "7",
        "-18446744073709551616",
        "18446744073709551616",
    ] {
        assert_eq!(
            divided(&big(left), &BigInt::ZERO),
            (Err(Fault::ByZero), Err(Fault::ByZero)),
            "{left} by zero"
        );
    }
}

#[test]
fn a_plain_code_still_faults_on_a_negative_division() {
    let expression = apply(
        Operator::Math(Math::Divide),
        vec![constant(Value::Int(-7)), constant(Value::Int(2))],
    );
    assert_eq!(
        Code::new(expression.clone()).eval(&mut Frame::new(&[], SLOTS)),
        Err(Fault::Division)
    );
    assert_eq!(
        eval(&expression, &mut Frame::new(&[], SLOTS)),
        Err(Fault::Division)
    );
}

#[test]
fn a_range_between_ends_past_64_bits_holds_its_numbers_and_stays_capped() {
    let low = number("18446744073709551616");
    let high = number("18446744073709551618");
    let range = apply(
        Operator::Interval,
        vec![constant(low.clone()), constant(high)],
    );
    let expected: BTreeSet<Value> = [
        "18446744073709551616",
        "18446744073709551617",
        "18446744073709551618",
    ]
    .into_iter()
    .map(number)
    .collect();
    assert_eq!(both(&range, &[]).0, Ok(Value::set(expected)));
    let wide = apply(
        Operator::Interval,
        vec![constant(low), constant(number("18446744073709551616000"))],
    );
    assert_eq!(both(&wide, &[]).0, Err(Fault::TooWide));
    let across = apply(
        Operator::Ascending,
        vec![
            constant(Value::Int(i64::MAX)),
            constant(number("9223372036854775809")),
        ],
    );
    assert_eq!(
        both(&across, &[]).0,
        Ok(Value::sequence(vec![
            Value::Int(i64::MAX),
            number("9223372036854775808")
        ]))
    );
}

#[test]
fn a_position_past_64_bits_is_not_in_a_list() {
    let list = constant(Value::sequence(vec![Value::Int(1)]));
    let nth = apply(
        Operator::Sequence(SequenceOperator::Nth),
        vec![list.clone(), constant(number("18446744073709551616"))],
    );
    assert_eq!(both(&nth, &[]).0, Err(Fault::Missing));
    let get = apply(
        Operator::Sequence(SequenceOperator::Get),
        vec![list, constant(number("-18446744073709551616"))],
    );
    assert_eq!(both(&get, &[]).0, Ok(Value::Null));
}

#[test]
fn a_number_past_64_bits_equals_only_itself_and_is_beyond_32_bits() {
    let big = number("18446744073709551616");
    let same = apply(
        Operator::Equal,
        vec![Expression::Field(0), constant(big.clone())],
    );
    let small = apply(
        Operator::Equal,
        vec![Expression::Field(0), constant(Value::Int(5))],
    );
    let state = [big];
    assert_eq!(truth(&same, &mut Frame::new(&state, SLOTS)), Ok(true));
    assert_eq!(
        Code::new(small)
            .of_any_size()
            .truth(&mut Frame::new(&state, SLOTS)),
        Ok(false)
    );
    let doubled = apply(
        Operator::Math(Math::Multiply),
        vec![constant(Value::Int(i64::MAX)), constant(Value::Int(2))],
    );
    let mut frame = Frame::new(&[], SLOTS);
    let found = Code::new(doubled).of_any_size().eval(&mut frame);
    assert_eq!(found, Ok(number("18446744073709551614")));
    assert!(
        frame.computed_beyond_32_bits(),
        "TLC can't hold the number, so `confirm` is told"
    );
}

#[derive(Debug)]
struct Judged(Result<bool, Fault>);

fn truths(expression: &Expression, state: &[Value]) -> Judged {
    let reference = truth(
        expression,
        &mut Frame::new(state, SLOTS).numbers_of(quint()),
    );
    let prepared = Code::new(expression.clone())
        .of_any_size()
        .truth(&mut Frame::new(state, SLOTS));
    assert_eq!(
        reference, prepared,
        "the walk and the code agree on {expression:?}"
    );
    Judged(reference)
}

#[test]
fn a_code_answers_a_value_and_a_test_alike_whatever_its_top() {
    let past = apply(
        Operator::Math(Math::Add),
        vec![Expression::Field(0), constant(Value::Int(1))],
    );
    let held = |body: Expression| Expression::Bind {
        slot: 1,
        value: Box::new(past.clone()),
        body: Box::new(body),
    };
    let above = apply(
        Operator::Order(Order::Greater),
        vec![Expression::Local(1), constant(Value::Int(0))],
    );
    let state = [Value::Int(i64::MAX), Value::Bool(true)];
    let test = held(Expression::And(
        Box::new(above.clone()),
        Box::new(Expression::Field(1)),
    ));
    assert_eq!(both(&test, &state).0, Ok(Value::Bool(true)));
    assert_eq!(truths(&test, &state).0, Ok(true));
    let number = held(Expression::Local(1));
    assert_eq!(both(&number, &state).0, Ok(number_past_max()));
    assert_eq!(truths(&number, &state).0, Err(Fault::WrongKind));
    let chosen = Expression::Choose(
        Box::new(Expression::Field(1)),
        Box::new(held(above)),
        Box::new(constant(Value::Int(3))),
    );
    assert_eq!(both(&chosen, &state).0, Ok(Value::Bool(true)));
    assert_eq!(truths(&chosen, &state).0, Ok(true));
    let read = Expression::Field(1);
    assert_eq!(truths(&read, &state).0, Ok(true));
    assert_eq!(
        truths(&Expression::Field(0), &state).0,
        Err(Fault::WrongKind)
    );
}

fn number_past_max() -> Value {
    number("9223372036854775808")
}
