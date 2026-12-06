//! Every operation of the expression language gives the value its definition says, and every
//! fault is reported as a fault. Each case is evaluated by the reference walk and by the
//! prepared [`Code`], which must agree on the value, the fault and the slots the expression
//! does not bind. The generated expressions are first made well scoped, as a lowered model is:
//! a slot is read only inside the binding that gives it, no binding hides another of its slot,
//! and the inputs are slots no expression binds.

use earnest_ir::{
    Code, Expression, Fault, Frame, MapOperator, Math, Operator, Order, SequenceOperator,
    SetOperator, Shelf, Sweep, eval, truth,
};
use earnest_value::{IntType, MOST_SAFE_INTEGER, Symbol, Symbols, Value};
use earnest_value::{Notation, Quint};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

const SLOTS: usize = 4;
const BOUND_FROM: usize = SLOTS + 1;
const SCOPED_SLOTS: usize = 128;

struct Ran<T> {
    answer: Result<T, Fault>,
    beyond_32_bits: bool,
    locals: Vec<Result<Value, Fault>>,
}

fn ran<T>(
    (state, locals, slots): (&[Value], &[Value], usize),
    unbound: &[usize],
    evaluate: impl FnOnce(&mut Frame<'_>) -> Result<T, Fault>,
) -> Ran<T> {
    let mut frame = Frame::new(state, slots);
    for (slot, value) in locals.iter().enumerate() {
        frame.put(slot, value.clone());
    }
    let answer = evaluate(&mut frame);
    Ran {
        answer,
        beyond_32_bits: frame.computed_beyond_32_bits(),
        locals: unbound
            .iter()
            .map(|slot| eval(&Expression::Local(*slot), &mut frame))
            .collect(),
    }
}

fn unbound_by(expression: &Expression) -> Vec<usize> {
    let mut bound = BTreeSet::new();
    binds(expression, &mut bound);
    (0..SLOTS).filter(|slot| !bound.contains(slot)).collect()
}

fn binds(expression: &Expression, bound: &mut BTreeSet<usize>) {
    match expression {
        Expression::Bind { slot, .. } | Expression::Sweep { slot, .. } => {
            bound.insert(*slot);
        }
        Expression::Fold { total, item, .. } => {
            bound.extend([*total, *item]);
        }
        _ => {}
    }
    for part in parts(expression) {
        binds(part, bound);
    }
}

fn parts(expression: &Expression) -> Vec<&Expression> {
    match expression {
        Expression::Apply(_, items) | Expression::SetOf(items) | Expression::SequenceOf(items) => {
            items.iter().collect()
        }
        Expression::And(left, right) | Expression::Or(left, right) => vec![left, right],
        Expression::Choose(test, yes, no) => vec![test, yes, no],
        Expression::Bind { value, body, .. } => vec![value, body],
        Expression::Record(fields) => fields.iter().map(|(_, inner)| inner).collect(),
        Expression::Get(inner, _) => vec![inner],
        Expression::With(base, changes) => std::iter::once(&**base)
            .chain(changes.iter().map(|(_, inner)| inner))
            .collect(),
        Expression::MapOf(entries) => entries
            .iter()
            .flat_map(|(key, value)| [key, value])
            .collect(),
        Expression::Sweep { source, body, .. } => vec![source, body],
        Expression::Fold {
            source,
            start,
            body,
            ..
        } => vec![source, start, body],
        _ => Vec::new(),
    }
}

struct Scoping {
    open: Vec<(usize, usize)>,
    fresh: usize,
}

fn scoped(expression: &Expression) -> Expression {
    Scoping {
        open: Vec::new(),
        fresh: BOUND_FROM + SLOTS + 1,
    }
    .of(expression)
}

fn scoped_all(expressions: &[Expression]) -> Vec<Expression> {
    expressions.iter().map(scoped).collect()
}

impl Scoping {
    fn binder(&mut self, slot: usize) -> usize {
        let wanted = BOUND_FROM + slot;
        if self.open.iter().any(|(_, open)| *open == wanted) {
            self.fresh += 1;
            self.fresh
        } else {
            wanted
        }
    }

    fn within(&mut self, opened: &[(usize, usize)], expression: &Expression) -> Expression {
        self.open.extend_from_slice(opened);
        let inner = self.of(expression);
        self.open.truncate(self.open.len() - opened.len());
        inner
    }

    fn of(&mut self, expression: &Expression) -> Expression {
        let boxed = |scoping: &mut Self, inner: &Expression| Box::new(scoping.of(inner));
        match expression {
            Expression::Local(slot) => Expression::Local(
                self.open
                    .iter()
                    .rev()
                    .find(|(original, _)| original == slot)
                    .map_or_else(|| (*slot).min(SLOTS), |(_, renamed)| *renamed),
            ),
            Expression::Bind { slot, value, body } => {
                let value = boxed(self, value);
                let renamed = self.binder(*slot);
                Expression::Bind {
                    slot: renamed,
                    value,
                    body: Box::new(self.within(&[(*slot, renamed)], body)),
                }
            }
            Expression::Sweep {
                sweep,
                shelf,
                slot,
                source,
                body,
            } => {
                let source = boxed(self, source);
                let renamed = self.binder(*slot);
                Expression::Sweep {
                    sweep: *sweep,
                    shelf: *shelf,
                    slot: renamed,
                    source,
                    body: Box::new(self.within(&[(*slot, renamed)], body)),
                }
            }
            Expression::Fold {
                shelf,
                source,
                start,
                total,
                item,
                body,
            } => {
                let source = boxed(self, source);
                let start = boxed(self, start);
                let renamed_total = self.binder(*total);
                self.open.push((*total, renamed_total));
                let renamed_item = self.binder(*item);
                self.open.pop();
                Expression::Fold {
                    shelf: *shelf,
                    source,
                    start,
                    total: renamed_total,
                    item: renamed_item,
                    body: Box::new(
                        self.within(&[(*total, renamed_total), (*item, renamed_item)], body),
                    ),
                }
            }
            Expression::Apply(operator, items) => {
                Expression::Apply(*operator, items.iter().map(|item| self.of(item)).collect())
            }
            Expression::SetOf(items) => {
                Expression::SetOf(items.iter().map(|item| self.of(item)).collect())
            }
            Expression::SequenceOf(items) => {
                Expression::SequenceOf(items.iter().map(|item| self.of(item)).collect())
            }
            Expression::And(left, right) => Expression::And(boxed(self, left), boxed(self, right)),
            Expression::Or(left, right) => Expression::Or(boxed(self, left), boxed(self, right)),
            Expression::Choose(test, yes, no) => {
                Expression::Choose(boxed(self, test), boxed(self, yes), boxed(self, no))
            }
            Expression::Record(fields) => Expression::Record(
                fields
                    .iter()
                    .map(|(name, inner)| (*name, self.of(inner)))
                    .collect(),
            ),
            Expression::Get(inner, name) => Expression::Get(boxed(self, inner), *name),
            Expression::With(base, changes) => Expression::With(
                boxed(self, base),
                changes
                    .iter()
                    .map(|(name, inner)| (*name, self.of(inner)))
                    .collect(),
            ),
            Expression::MapOf(entries) => Expression::MapOf(
                entries
                    .iter()
                    .map(|(key, value)| (self.of(key), self.of(value)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}

fn agreed<T: PartialEq + std::fmt::Debug>(reference: Ran<T>, prepared: &Ran<T>) -> Ran<T> {
    assert_eq!(reference.answer, prepared.answer, "the same value or fault");
    assert_eq!(
        reference.beyond_32_bits, prepared.beyond_32_bits,
        "the same mark for numbers beyond 32 bits"
    );
    assert_eq!(
        reference.locals, prepared.locals,
        "the same slots afterwards"
    );
    reference
}

fn both_values(state: &[Value], locals: &[Value], expression: &Expression) -> Ran<Value> {
    both_values_in(SLOTS, state, locals, expression)
}

fn both_values_in(
    slots: usize,
    state: &[Value],
    locals: &[Value],
    expression: &Expression,
) -> Ran<Value> {
    let code = Code::new(expression.clone());
    let unbound = unbound_by(expression);
    agreed(
        ran((state, locals, slots), &unbound, |frame| {
            eval(expression, frame)
        }),
        &ran((state, locals, slots), &unbound, |frame| code.eval(frame)),
    )
}

fn both_truths(state: &[Value], locals: &[Value], expression: &Expression) -> Ran<bool> {
    both_truths_in(SLOTS, state, locals, expression)
}

fn both_truths_in(
    slots: usize,
    state: &[Value],
    locals: &[Value],
    expression: &Expression,
) -> Ran<bool> {
    let code = Code::new(expression.clone());
    let unbound = unbound_by(expression);
    agreed(
        ran((state, locals, slots), &unbound, |frame| {
            truth(expression, frame)
        }),
        &ran((state, locals, slots), &unbound, |frame| code.truth(frame)),
    )
}

fn value_in(state: &[Value], expression: &Expression) -> Result<Value, Fault> {
    both_values(state, &[], expression).answer
}

fn condition(expression: &Expression) -> Result<bool, Fault> {
    both_truths(&[], &[], expression).answer
}

fn value_of(expression: &Expression) -> Result<Value, Fault> {
    value_in(&[], expression)
}

fn int(number: i64) -> Expression {
    Expression::Const(Value::Int(number))
}

fn yes() -> Expression {
    Expression::Const(Value::Bool(true))
}

fn no() -> Expression {
    Expression::Const(Value::Bool(false))
}

fn null() -> Expression {
    Expression::Const(Value::Null)
}

fn apply(operator: Operator, arguments: &[Expression]) -> Expression {
    Expression::Apply(operator, arguments.to_vec())
}

fn ints(numbers: &[i64]) -> Vec<Value> {
    numbers.iter().copied().map(Value::Int).collect()
}

fn set_value(numbers: &[i64]) -> Value {
    Value::set(ints(numbers).into_iter().collect())
}

fn sequence_value(numbers: &[i64]) -> Value {
    Value::sequence(ints(numbers))
}

fn map_value(pairs: &[(i64, i64)]) -> Value {
    Value::map(
        pairs
            .iter()
            .map(|(key, value)| (Value::Int(*key), Value::Int(*value)))
            .collect(),
    )
}

fn set(numbers: &[i64]) -> Expression {
    Expression::Const(set_value(numbers))
}

fn sequence(numbers: &[i64]) -> Expression {
    Expression::Const(sequence_value(numbers))
}

fn map(pairs: &[(i64, i64)]) -> Expression {
    Expression::Const(map_value(pairs))
}

fn faulting() -> Expression {
    apply(Operator::Unwrap, &[null()])
}

fn math(operator: Math, left: i64, right: i64) -> Result<Value, Fault> {
    value_of(&apply(Operator::Math(operator), &[int(left), int(right)]))
}

fn order(operator: Order, left: i64, right: i64) -> Result<Value, Fault> {
    value_of(&apply(Operator::Order(operator), &[int(left), int(right)]))
}

fn on_set(operator: SetOperator, arguments: &[Expression]) -> Result<Value, Fault> {
    value_of(&apply(Operator::Set(operator), arguments))
}

fn on_map(operator: MapOperator, arguments: &[Expression]) -> Result<Value, Fault> {
    value_of(&apply(Operator::Map(operator), arguments))
}

fn on_sequence(operator: SequenceOperator, arguments: &[Expression]) -> Result<Value, Fault> {
    value_of(&apply(Operator::Sequence(operator), arguments))
}

fn item_above(limit: i64) -> Expression {
    apply(
        Operator::Order(Order::Greater),
        &[Expression::Local(0), int(limit)],
    )
}

fn sweep(sweep: Sweep, shelf: Shelf, source: Expression, body: Expression) -> Result<Value, Fault> {
    value_of(&Expression::Sweep {
        sweep,
        shelf,
        slot: 0,
        source: Box::new(source),
        body: Box::new(body),
    })
}

const YES: Result<Value, Fault> = Ok(Value::Bool(true));
const NO: Result<Value, Fault> = Ok(Value::Bool(false));

#[test]
fn a_constant_is_its_value() {
    assert_eq!(value_of(&int(7)), Ok(Value::Int(7)));
    assert_eq!(value_of(&null()), Ok(Value::Null));
}

#[test]
fn a_field_is_read_from_the_state_by_position() {
    let state = ints(&[10, 20]);
    assert_eq!(value_in(&state, &Expression::Field(1)), Ok(Value::Int(20)));
    assert_eq!(
        value_in(&state, &Expression::Field(2)),
        Err(Fault::WrongKind)
    );
}

#[test]
fn a_local_is_read_from_its_slot() {
    let mut frame = Frame::new(&[], 2);
    frame.put(1, Value::Int(5));
    assert_eq!(eval(&Expression::Local(1), &mut frame), Ok(Value::Int(5)));
    assert_eq!(eval(&Expression::Local(0), &mut frame), Ok(Value::Null));
}

#[test]
fn a_slot_the_frame_does_not_have_is_never_written_and_can_not_be_read() {
    let mut frame = Frame::new(&[], 1);
    frame.put(3, Value::Int(5));
    assert_eq!(
        eval(&Expression::Local(3), &mut frame),
        Err(Fault::WrongKind)
    );
}

#[test]
fn not_gives_the_opposite_boolean() {
    assert_eq!(value_of(&apply(Operator::Not, &[yes()])), NO);
    assert_eq!(value_of(&apply(Operator::Not, &[no()])), YES);
    assert_eq!(
        value_of(&apply(Operator::Not, &[int(1)])),
        Err(Fault::WrongKind)
    );
    assert_eq!(
        value_of(&apply(Operator::Not, &[null()])),
        Err(Fault::NullRead)
    );
}

#[test]
fn negate_flips_the_sign_and_overflows_on_the_smallest_number() {
    assert_eq!(
        value_of(&apply(Operator::Negate, &[int(5)])),
        Ok(Value::Int(-5))
    );
    assert_eq!(
        value_of(&apply(Operator::Negate, &[int(-5)])),
        Ok(Value::Int(5))
    );
    assert_eq!(
        value_of(&apply(Operator::Negate, &[int(i64::MIN)])),
        Err(Fault::Overflow)
    );
}

#[test]
fn a_present_optional_is_the_plain_value() {
    assert_eq!(
        value_of(&apply(Operator::SomeOf, &[int(3)])),
        Ok(Value::Int(3))
    );
    assert_eq!(
        value_of(&apply(Operator::Unwrap, &[int(3)])),
        Ok(Value::Int(3))
    );
}

#[test]
fn reading_through_null_is_a_fault() {
    assert_eq!(
        value_of(&apply(Operator::Unwrap, &[null()])),
        Err(Fault::NullRead)
    );
}

#[test]
fn equal_and_differ_compare_whole_values() {
    assert_eq!(value_of(&apply(Operator::Equal, &[int(1), int(1)])), YES);
    assert_eq!(value_of(&apply(Operator::Equal, &[int(1), int(2)])), NO);
    assert_eq!(value_of(&apply(Operator::Equal, &[int(1), yes()])), NO);
    assert_eq!(value_of(&apply(Operator::Equal, &[null(), null()])), YES);
    assert_eq!(value_of(&apply(Operator::Equal, &[null(), int(0)])), NO);
    assert_eq!(value_of(&apply(Operator::Differ, &[int(1), int(2)])), YES);
    assert_eq!(value_of(&apply(Operator::Differ, &[int(1), int(1)])), NO);
    assert_eq!(
        value_of(&apply(Operator::Equal, &[set(&[1, 2]), set(&[2, 1])])),
        YES
    );
    assert_eq!(
        value_of(&apply(
            Operator::Equal,
            &[sequence(&[1, 2]), sequence(&[2, 1])]
        )),
        NO
    );
}

#[test]
fn an_operation_missing_an_argument_is_malformed() {
    assert_eq!(
        value_of(&apply(Operator::Equal, &[int(1)])),
        Err(Fault::WrongKind)
    );
    assert_eq!(value_of(&apply(Operator::Not, &[])), Err(Fault::WrongKind));
    assert_eq!(
        value_of(&apply(Operator::Math(Math::Add), &[int(1)])),
        Err(Fault::WrongKind)
    );
    assert_eq!(
        on_set(SetOperator::Has, &[set(&[1])]),
        Err(Fault::WrongKind)
    );
    assert_eq!(
        on_map(MapOperator::Set, &[map(&[]), int(1)]),
        Err(Fault::WrongKind)
    );
    assert_eq!(
        on_sequence(SequenceOperator::Push, &[sequence(&[])]),
        Err(Fault::WrongKind)
    );
}

#[test]
fn numbers_compare_in_all_four_orders() {
    assert_eq!(order(Order::Less, 1, 2), YES);
    assert_eq!(order(Order::Less, 2, 2), NO);
    assert_eq!(order(Order::LessOrEqual, 2, 2), YES);
    assert_eq!(order(Order::LessOrEqual, 3, 2), NO);
    assert_eq!(order(Order::Greater, 3, 2), YES);
    assert_eq!(order(Order::Greater, 2, 2), NO);
    assert_eq!(order(Order::GreaterOrEqual, 2, 2), YES);
    assert_eq!(order(Order::GreaterOrEqual, 1, 2), NO);
    assert_eq!(order(Order::Less, -3, -2), YES);
}

#[test]
fn comparing_null_with_a_number_is_a_null_read() {
    let below = apply(Operator::Order(Order::Less), &[null(), int(1)]);
    assert_eq!(value_of(&below), Err(Fault::NullRead));
    let above = apply(Operator::Order(Order::Greater), &[int(1), null()]);
    assert_eq!(value_of(&above), Err(Fault::NullRead));
    let wrong = apply(Operator::Order(Order::Less), &[yes(), int(1)]);
    assert_eq!(value_of(&wrong), Err(Fault::WrongKind));
}

#[test]
fn numbers_add_subtract_and_multiply() {
    assert_eq!(math(Math::Add, 2, 3), Ok(Value::Int(5)));
    assert_eq!(math(Math::Subtract, 2, 3), Ok(Value::Int(-1)));
    assert_eq!(math(Math::Multiply, -4, 3), Ok(Value::Int(-12)));
}

#[test]
fn a_number_too_large_to_hold_is_an_overflow() {
    assert_eq!(math(Math::Add, i64::MAX, 1), Err(Fault::Overflow));
    assert_eq!(math(Math::Subtract, i64::MIN, 1), Err(Fault::Overflow));
    assert_eq!(math(Math::Multiply, i64::MAX, 2), Err(Fault::Overflow));
    assert_eq!(math(Math::Add, i64::MAX, 0), Ok(Value::Int(i64::MAX)));
}

#[test]
fn a_remainder_of_numbers_that_are_not_negative_is_what_is_left_over() {
    assert_eq!(math(Math::Remainder, 7, 3), Ok(Value::Int(1)));
    assert_eq!(math(Math::Remainder, 6, 3), Ok(Value::Int(0)));
    assert_eq!(math(Math::Remainder, 0, 3), Ok(Value::Int(0)));
    assert_eq!(math(Math::Remainder, 2, 5), Ok(Value::Int(2)));
}

#[test]
fn a_remainder_of_a_negative_number_is_a_fault() {
    assert_eq!(math(Math::Remainder, -7, 3), Err(Fault::Remainder));
    assert_eq!(math(Math::Remainder, -1, 1), Err(Fault::Remainder));
}

#[test]
fn a_remainder_by_zero_or_by_a_negative_number_is_a_fault() {
    assert_eq!(math(Math::Remainder, 7, 0), Err(Fault::Remainder));
    assert_eq!(math(Math::Remainder, 7, -3), Err(Fault::Remainder));
}

#[test]
fn a_division_of_numbers_that_are_not_negative_drops_the_fraction() {
    assert_eq!(math(Math::Divide, 7, 2), Ok(Value::Int(3)));
    assert_eq!(math(Math::Divide, 6, 3), Ok(Value::Int(2)));
    assert_eq!(math(Math::Divide, 0, 3), Ok(Value::Int(0)));
    assert_eq!(math(Math::Divide, 2, 5), Ok(Value::Int(0)));
}

#[test]
fn a_division_of_a_negative_number_or_by_a_divisor_below_one_is_a_fault() {
    assert_eq!(math(Math::Divide, -7, 3), Err(Fault::Division));
    assert_eq!(math(Math::Divide, 7, 0), Err(Fault::Division));
    assert_eq!(math(Math::Divide, 7, -3), Err(Fault::Division));
    assert_eq!(math(Math::Divide, i64::MIN, -1), Err(Fault::Division));
}

#[test]
fn and_is_true_only_when_both_sides_are() {
    let and = |left: Expression, right: Expression| {
        value_of(&Expression::And(Box::new(left), Box::new(right)))
    };
    assert_eq!(and(yes(), yes()), YES);
    assert_eq!(and(yes(), no()), NO);
    assert_eq!(and(no(), yes()), NO);
    assert_eq!(and(no(), no()), NO);
}

#[test]
fn or_is_true_when_either_side_is() {
    let or = |left: Expression, right: Expression| {
        value_of(&Expression::Or(Box::new(left), Box::new(right)))
    };
    assert_eq!(or(yes(), yes()), YES);
    assert_eq!(or(yes(), no()), YES);
    assert_eq!(or(no(), yes()), YES);
    assert_eq!(or(no(), no()), NO);
}

#[test]
fn and_and_or_skip_the_right_side_when_the_left_decides() {
    let and = Expression::And(Box::new(no()), Box::new(faulting()));
    assert_eq!(value_of(&and), NO);
    let or = Expression::Or(Box::new(yes()), Box::new(faulting()));
    assert_eq!(value_of(&or), YES);
}

#[test]
fn and_and_or_evaluate_the_right_side_when_the_left_does_not_decide() {
    let and = Expression::And(Box::new(yes()), Box::new(faulting()));
    assert_eq!(value_of(&and), Err(Fault::NullRead));
    let or = Expression::Or(Box::new(no()), Box::new(faulting()));
    assert_eq!(value_of(&or), Err(Fault::NullRead));
}

#[test]
fn a_choice_evaluates_only_the_chosen_branch() {
    let first = Expression::Choose(Box::new(yes()), Box::new(int(1)), Box::new(faulting()));
    assert_eq!(value_of(&first), Ok(Value::Int(1)));
    let second = Expression::Choose(Box::new(no()), Box::new(faulting()), Box::new(int(2)));
    assert_eq!(value_of(&second), Ok(Value::Int(2)));
    let test_faults = Expression::Choose(Box::new(faulting()), Box::new(int(1)), Box::new(int(2)));
    assert_eq!(value_of(&test_faults), Err(Fault::NullRead));
}

#[test]
fn a_binding_is_visible_in_its_body() {
    let bound = Expression::Bind {
        slot: 2,
        value: Box::new(int(5)),
        body: Box::new(apply(
            Operator::Math(Math::Add),
            &[Expression::Local(2), int(1)],
        )),
    };
    assert_eq!(value_of(&bound), Ok(Value::Int(6)));
}

#[test]
fn a_record_is_built_read_and_changed_by_field_name() {
    let mut symbols = Symbols::default();
    let field_a = symbols.intern("a");
    let field_b = symbols.intern("b");
    let field_c = symbols.intern("c");
    let record = Expression::Record(vec![(field_b, int(2)), (field_a, int(1))]);
    let built = Value::record(vec![(field_a, Value::Int(1)), (field_b, Value::Int(2))]);
    assert_eq!(value_of(&record), Ok(built));
    assert_eq!(
        value_of(&Expression::Get(Box::new(record.clone()), field_b)),
        Ok(Value::Int(2))
    );
    let changed = Expression::With(Box::new(record), vec![(field_a, int(9)), (field_c, int(3))]);
    let expected = Value::record(vec![
        (field_a, Value::Int(9)),
        (field_b, Value::Int(2)),
        (field_c, Value::Int(3)),
    ]);
    assert_eq!(value_of(&changed), Ok(expected));
}

#[test]
fn reading_or_changing_a_field_of_null_is_a_null_read() {
    let mut symbols = Symbols::default();
    let field_a = symbols.intern("a");
    assert_eq!(
        value_of(&Expression::Get(Box::new(null()), field_a)),
        Err(Fault::NullRead)
    );
    let changed = Expression::With(Box::new(null()), vec![(field_a, int(1))]);
    assert_eq!(value_of(&changed), Err(Fault::NullRead));
}

#[test]
fn reading_a_field_a_value_does_not_have_is_malformed() {
    let mut symbols = Symbols::default();
    let field_a = symbols.intern("a");
    let field_b = symbols.intern("b");
    let record = Expression::Record(vec![(field_a, int(1))]);
    assert_eq!(
        value_of(&Expression::Get(Box::new(record), field_b)),
        Err(Fault::WrongKind)
    );
    assert_eq!(
        value_of(&Expression::Get(Box::new(int(1)), field_a)),
        Err(Fault::WrongKind)
    );
    let changed = Expression::With(Box::new(int(1)), vec![(field_a, int(1))]);
    assert_eq!(value_of(&changed), Err(Fault::WrongKind));
}

#[test]
fn collection_literals_build_a_set_a_sequence_and_a_map() {
    let items = vec![int(2), int(1), int(2)];
    assert_eq!(
        value_of(&Expression::SetOf(items.clone())),
        Ok(set_value(&[1, 2]))
    );
    assert_eq!(
        value_of(&Expression::SequenceOf(items)),
        Ok(sequence_value(&[2, 1, 2]))
    );
    let entries = vec![(int(1), int(10)), (int(2), int(20)), (int(1), int(30))];
    assert_eq!(
        value_of(&Expression::MapOf(entries)),
        Ok(map_value(&[(1, 30), (2, 20)]))
    );
    assert_eq!(
        value_of(&Expression::SetOf(Vec::new())),
        Ok(Value::set(BTreeSet::new()))
    );
    assert_eq!(
        value_of(&Expression::MapOf(Vec::new())),
        Ok(Value::map(BTreeMap::new()))
    );
}

#[test]
fn a_set_answers_membership_and_size() {
    assert_eq!(on_set(SetOperator::Has, &[set(&[1, 2]), int(2)]), YES);
    assert_eq!(on_set(SetOperator::Has, &[set(&[1, 2]), int(3)]), NO);
    assert_eq!(
        on_set(SetOperator::Size, &[set(&[1, 2, 5])]),
        Ok(Value::Int(3))
    );
    assert_eq!(on_set(SetOperator::Size, &[set(&[])]), Ok(Value::Int(0)));
}

#[test]
fn a_set_gains_and_loses_items_without_duplicates() {
    assert_eq!(
        on_set(SetOperator::Add, &[set(&[1]), int(2)]),
        Ok(set_value(&[1, 2]))
    );
    assert_eq!(
        on_set(SetOperator::Add, &[set(&[1]), int(1)]),
        Ok(set_value(&[1]))
    );
    assert_eq!(
        on_set(SetOperator::Delete, &[set(&[1, 2]), int(1)]),
        Ok(set_value(&[2]))
    );
    assert_eq!(
        on_set(SetOperator::Delete, &[set(&[1, 2]), int(3)]),
        Ok(set_value(&[1, 2]))
    );
}

#[test]
fn two_sets_combine_by_union_intersection_and_difference() {
    let left = set(&[1, 2, 3]);
    let right = set(&[2, 3, 4]);
    assert_eq!(
        on_set(SetOperator::Union, &[left.clone(), right.clone()]),
        Ok(set_value(&[1, 2, 3, 4]))
    );
    assert_eq!(
        on_set(SetOperator::Intersect, &[left.clone(), right.clone()]),
        Ok(set_value(&[2, 3]))
    );
    assert_eq!(
        on_set(SetOperator::Subtract, &[left, right]),
        Ok(set_value(&[1]))
    );
}

#[test]
fn a_subset_has_no_item_the_other_set_lacks() {
    assert_eq!(
        on_set(SetOperator::IsSubset, &[set(&[1, 2]), set(&[1, 2, 3])]),
        YES
    );
    assert_eq!(
        on_set(SetOperator::IsSubset, &[set(&[1, 2]), set(&[1, 2])]),
        YES
    );
    assert_eq!(on_set(SetOperator::IsSubset, &[set(&[]), set(&[])]), YES);
    assert_eq!(
        on_set(SetOperator::IsSubset, &[set(&[1, 4]), set(&[1, 2, 3])]),
        NO
    );
}

#[test]
fn a_set_primitive_on_another_kind_of_value_is_a_fault() {
    assert_eq!(on_set(SetOperator::Size, &[null()]), Err(Fault::NullRead));
    assert_eq!(
        on_set(SetOperator::Size, &[sequence(&[1])]),
        Err(Fault::WrongKind)
    );
    assert_eq!(
        on_set(SetOperator::Union, &[set(&[1]), null()]),
        Err(Fault::NullRead)
    );
}

#[test]
fn a_map_answers_lookups_and_size() {
    let scores = map(&[(1, 10), (2, 20)]);
    assert_eq!(on_map(MapOperator::Has, &[scores.clone(), int(2)]), YES);
    assert_eq!(on_map(MapOperator::Has, &[scores.clone(), int(3)]), NO);
    assert_eq!(
        on_map(MapOperator::Get, &[scores.clone(), int(2)]),
        Ok(Value::Int(20))
    );
    assert_eq!(
        on_map(MapOperator::Get, &[scores.clone(), int(3)]),
        Ok(Value::Null)
    );
    assert_eq!(
        on_map(MapOperator::Size, std::slice::from_ref(&scores)),
        Ok(Value::Int(2))
    );
    assert_eq!(on_map(MapOperator::Keys, &[scores]), Ok(set_value(&[1, 2])));
    assert_eq!(on_map(MapOperator::Keys, &[map(&[])]), Ok(set_value(&[])));
}

#[test]
fn a_map_gains_replaces_and_loses_entries() {
    let scores = map(&[(1, 10)]);
    assert_eq!(
        on_map(MapOperator::Set, &[scores.clone(), int(2), int(20)]),
        Ok(map_value(&[(1, 10), (2, 20)]))
    );
    assert_eq!(
        on_map(MapOperator::Set, &[scores.clone(), int(1), int(11)]),
        Ok(map_value(&[(1, 11)]))
    );
    assert_eq!(
        on_map(MapOperator::Delete, &[scores.clone(), int(1)]),
        Ok(map_value(&[]))
    );
    assert_eq!(
        on_map(MapOperator::Delete, &[scores, int(5)]),
        Ok(map_value(&[(1, 10)]))
    );
}

#[test]
fn a_map_primitive_on_another_kind_of_value_is_a_fault() {
    assert_eq!(on_map(MapOperator::Size, &[null()]), Err(Fault::NullRead));
    assert_eq!(
        on_map(MapOperator::Size, &[set(&[1])]),
        Err(Fault::WrongKind)
    );
}

#[test]
fn a_sequence_answers_size_and_membership() {
    assert_eq!(
        on_sequence(SequenceOperator::Size, &[sequence(&[4, 4, 5])]),
        Ok(Value::Int(3))
    );
    assert_eq!(
        on_sequence(SequenceOperator::Size, &[sequence(&[])]),
        Ok(Value::Int(0))
    );
    assert_eq!(
        on_sequence(SequenceOperator::Includes, &[sequence(&[4, 5]), int(5)]),
        YES
    );
    assert_eq!(
        on_sequence(SequenceOperator::Includes, &[sequence(&[4, 5]), int(6)]),
        NO
    );
}

#[test]
fn a_sequence_gives_items_by_position_counted_from_zero() {
    let items = sequence(&[7, 8, 9]);
    assert_eq!(
        on_sequence(SequenceOperator::Get, &[items.clone(), int(0)]),
        Ok(Value::Int(7))
    );
    assert_eq!(
        on_sequence(SequenceOperator::Get, &[items.clone(), int(2)]),
        Ok(Value::Int(9))
    );
    assert_eq!(
        on_sequence(SequenceOperator::First, std::slice::from_ref(&items)),
        Ok(Value::Int(7))
    );
    assert_eq!(
        on_sequence(SequenceOperator::Last, &[items]),
        Ok(Value::Int(9))
    );
}

#[test]
fn a_position_a_sequence_does_not_have_gives_null() {
    let items = sequence(&[7, 8, 9]);
    assert_eq!(
        on_sequence(SequenceOperator::Get, &[items.clone(), int(3)]),
        Ok(Value::Null)
    );
    assert_eq!(
        on_sequence(SequenceOperator::Get, &[items, int(-1)]),
        Ok(Value::Null)
    );
    assert_eq!(
        on_sequence(SequenceOperator::First, &[sequence(&[])]),
        Ok(Value::Null)
    );
    assert_eq!(
        on_sequence(SequenceOperator::Last, &[sequence(&[])]),
        Ok(Value::Null)
    );
}

#[test]
fn a_position_that_is_not_a_number_is_a_fault() {
    assert_eq!(
        on_sequence(SequenceOperator::Get, &[sequence(&[7]), null()]),
        Err(Fault::NullRead)
    );
    assert_eq!(
        on_sequence(SequenceOperator::Get, &[sequence(&[7]), yes()]),
        Err(Fault::WrongKind)
    );
}

#[test]
fn a_sequence_grows_at_the_end_and_shrinks_at_either_end() {
    assert_eq!(
        on_sequence(SequenceOperator::Push, &[sequence(&[1, 2]), int(3)]),
        Ok(sequence_value(&[1, 2, 3]))
    );
    assert_eq!(
        on_sequence(SequenceOperator::Shift, &[sequence(&[1, 2, 3])]),
        Ok(sequence_value(&[2, 3]))
    );
    assert_eq!(
        on_sequence(SequenceOperator::Pop, &[sequence(&[1, 2, 3])]),
        Ok(sequence_value(&[1, 2]))
    );
}

#[test]
fn an_empty_sequence_stays_empty_when_an_item_is_taken() {
    assert_eq!(
        on_sequence(SequenceOperator::Shift, &[sequence(&[])]),
        Ok(sequence_value(&[]))
    );
    assert_eq!(
        on_sequence(SequenceOperator::Pop, &[sequence(&[])]),
        Ok(sequence_value(&[]))
    );
}

#[test]
fn a_sequence_primitive_on_another_kind_of_value_is_a_fault() {
    assert_eq!(
        on_sequence(SequenceOperator::First, &[null()]),
        Err(Fault::NullRead)
    );
    assert_eq!(
        on_sequence(SequenceOperator::First, &[set(&[1])]),
        Err(Fault::WrongKind)
    );
}

#[test]
fn every_is_true_when_all_items_pass_and_for_no_items() {
    assert_eq!(
        sweep(Sweep::Every, Shelf::Set, set(&[2, 3]), item_above(1)),
        YES
    );
    assert_eq!(
        sweep(Sweep::Every, Shelf::Set, set(&[1, 3]), item_above(1)),
        NO
    );
    assert_eq!(
        sweep(Sweep::Every, Shelf::Sequence, sequence(&[]), item_above(1)),
        YES
    );
}

#[test]
fn some_is_true_when_one_item_passes_and_false_for_no_items() {
    assert_eq!(
        sweep(
            Sweep::Some,
            Shelf::Sequence,
            sequence(&[0, 3]),
            item_above(1)
        ),
        YES
    );
    assert_eq!(
        sweep(
            Sweep::Some,
            Shelf::Sequence,
            sequence(&[0, 1]),
            item_above(1)
        ),
        NO
    );
    assert_eq!(sweep(Sweep::Some, Shelf::Set, set(&[]), item_above(1)), NO);
}

#[test]
fn filter_keeps_the_passing_items_in_a_collection_of_the_same_kind() {
    assert_eq!(
        sweep(Sweep::Filter, Shelf::Set, set(&[1, 2, 3]), item_above(1)),
        Ok(set_value(&[2, 3]))
    );
    assert_eq!(
        sweep(
            Sweep::Filter,
            Shelf::Sequence,
            sequence(&[3, 1, 2, 3]),
            item_above(1)
        ),
        Ok(sequence_value(&[3, 2, 3]))
    );
    assert_eq!(
        sweep(
            Sweep::Filter,
            Shelf::Sequence,
            sequence(&[0]),
            item_above(1)
        ),
        Ok(sequence_value(&[]))
    );
}

#[test]
fn a_test_stops_at_the_first_item_that_decides_it() {
    let above_zero_or_fault = Expression::Choose(
        Box::new(apply(Operator::Equal, &[Expression::Local(0), int(9)])),
        Box::new(faulting()),
        Box::new(item_above(0)),
    );
    assert_eq!(
        sweep(
            Sweep::Every,
            Shelf::Sequence,
            sequence(&[0, 9]),
            above_zero_or_fault.clone()
        ),
        NO
    );
    assert_eq!(
        sweep(
            Sweep::Some,
            Shelf::Sequence,
            sequence(&[1, 9]),
            above_zero_or_fault.clone()
        ),
        YES
    );
    assert_eq!(
        sweep(
            Sweep::Every,
            Shelf::Sequence,
            sequence(&[1, 9]),
            above_zero_or_fault
        ),
        Err(Fault::NullRead)
    );
}

#[test]
fn a_test_over_something_that_is_not_a_collection_is_a_fault() {
    assert_eq!(
        sweep(Sweep::Every, Shelf::Set, null(), yes()),
        Err(Fault::NullRead)
    );
    assert_eq!(
        sweep(Sweep::Every, Shelf::Set, map(&[(1, 1)]), yes()),
        Err(Fault::WrongKind)
    );
    assert_eq!(
        sweep(Sweep::Some, Shelf::Set, int(1), yes()),
        Err(Fault::WrongKind)
    );
}

#[test]
fn a_test_that_does_not_give_a_boolean_is_a_fault() {
    assert_eq!(
        sweep(Sweep::Some, Shelf::Set, set(&[1]), int(1)),
        Err(Fault::WrongKind)
    );
}

#[test]
fn a_condition_is_true_or_false_and_anything_else_is_a_fault() {
    assert_eq!(condition(&yes()), Ok(true));
    assert_eq!(condition(&no()), Ok(false));
    assert_eq!(condition(&int(1)), Err(Fault::WrongKind));
    assert_eq!(condition(&null()), Err(Fault::NullRead));
    assert_eq!(condition(&faulting()), Err(Fault::NullRead));
}

#[test]
fn a_fault_inside_an_argument_is_the_fault_of_the_whole_expression() {
    let overflowing = apply(Operator::Math(Math::Add), &[int(i64::MAX), int(1)]);
    let compared = apply(Operator::Order(Order::Less), &[overflowing, int(0)]);
    assert_eq!(value_of(&compared), Err(Fault::Overflow));
}

#[test]
fn each_fault_finishes_a_sentence_about_what_was_evaluated() {
    assert_eq!(Fault::NullRead.describe(), "reads a value that is null");
    assert_eq!(
        Fault::Overflow.describe(),
        "computes a number too large to hold"
    );
    assert_eq!(
        Fault::Remainder.describe(),
        "takes a remainder with a negative number or a divisor below 1"
    );
    assert_eq!(
        Fault::Division.describe(),
        "takes a division with a negative number or a divisor below 1"
    );
    assert_eq!(
        Fault::WrongKind.describe(),
        "uses a value of the wrong kind"
    );
    assert_eq!(
        Fault::Outside(IntType::U8).describe(),
        "computes a number outside `u8`"
    );
    assert_eq!(
        Fault::Outside(IntType::Usize).describe(),
        "computes a number outside `usize`"
    );
}

fn fit(value_type: IntType, number: i64) -> Result<Value, Fault> {
    value_of(&apply(Operator::Fit(value_type), &[int(number)]))
}

#[test]
fn a_number_inside_its_integer_type_is_given_back_unchanged() {
    assert_eq!(fit(IntType::U8, 0), Ok(Value::Int(0)));
    assert_eq!(fit(IntType::U8, 255), Ok(Value::Int(255)));
    assert_eq!(fit(IntType::I8, -128), Ok(Value::Int(-128)));
    assert_eq!(fit(IntType::Usize, i64::MAX), Ok(Value::Int(i64::MAX)));
}

#[test]
fn a_number_outside_its_integer_type_is_a_fault_that_names_the_type() {
    assert_eq!(fit(IntType::U8, -1), Err(Fault::Outside(IntType::U8)));
    assert_eq!(fit(IntType::U8, 256), Err(Fault::Outside(IntType::U8)));
    assert_eq!(fit(IntType::I8, 128), Err(Fault::Outside(IntType::I8)));
    assert_eq!(fit(IntType::Usize, -1), Err(Fault::Outside(IntType::Usize)));
    assert_eq!(
        fit(IntType::I32, 2_147_483_648),
        Err(Fault::Outside(IntType::I32))
    );
}

#[test]
fn a_difference_is_computed_first_and_then_must_fit() {
    let below = |start: i64| {
        let difference = apply(Operator::Math(Math::Subtract), &[int(start), int(1)]);
        value_of(&apply(Operator::Fit(IntType::U8), &[difference]))
    };
    assert_eq!(below(1), Ok(Value::Int(0)), "1 - 1 is a `u8`");
    assert_eq!(below(0), Err(Fault::Outside(IntType::U8)), "0 - 1 is not");
}

#[test]
fn only_a_number_can_fit_an_integer_type() {
    let fitted = |inner: Expression| value_of(&apply(Operator::Fit(IntType::U8), &[inner]));
    assert_eq!(fitted(null()), Err(Fault::NullRead));
    assert_eq!(fitted(yes()), Err(Fault::WrongKind));
    assert_eq!(fitted(faulting()), Err(Fault::NullRead), "the fault inside");
}

#[test]
fn a_number_past_the_safe_integers_is_an_overflow_when_it_must_be_safe() {
    let safe = |number: i64| value_of(&apply(Operator::Safe, &[int(number)]));
    assert_eq!(
        safe(MOST_SAFE_INTEGER),
        Ok(Value::Int(MOST_SAFE_INTEGER)),
        "2^53 - 1 is the last number JavaScript holds exactly"
    );
    assert_eq!(
        safe(-MOST_SAFE_INTEGER),
        Ok(Value::Int(-MOST_SAFE_INTEGER)),
        "and -(2^53 - 1) the last below"
    );
    assert_eq!(
        safe(MOST_SAFE_INTEGER + 1),
        Err(Fault::Overflow),
        "2^53 has a neighbour that rounds to it"
    );
    assert_eq!(
        safe(-MOST_SAFE_INTEGER - 1),
        Err(Fault::Overflow),
        "-2^53 likewise"
    );
    assert_eq!(
        value_of(&apply(Operator::Safe, &[yes()])),
        Err(Fault::WrongKind),
        "only a number can be safe"
    );
}

fn overflowing() -> Expression {
    apply(Operator::Math(Math::Add), &[int(i64::MAX), int(1)])
}

#[test]
fn every_argument_is_evaluated_before_the_kind_of_any_is_checked() {
    let compared = apply(Operator::Order(Order::Less), &[null(), overflowing()]);
    assert_eq!(value_of(&compared), Err(Fault::Overflow));
    let summed = apply(Operator::Math(Math::Add), &[yes(), overflowing()]);
    assert_eq!(value_of(&summed), Err(Fault::Overflow));
    let made_safe = apply(Operator::Safe, &[apply(Operator::Unwrap, &[null()])]);
    assert_eq!(value_of(&made_safe), Err(Fault::NullRead));
}

#[test]
fn the_kind_of_the_first_argument_is_checked_before_the_second() {
    let null_first = apply(Operator::Order(Order::Less), &[null(), yes()]);
    assert_eq!(value_of(&null_first), Err(Fault::NullRead));
    let wrong_first = apply(Operator::Math(Math::Subtract), &[yes(), null()]);
    assert_eq!(value_of(&wrong_first), Err(Fault::WrongKind));
    let wrong_second = apply(Operator::Math(Math::Remainder), &[int(-1), null()]);
    assert_eq!(value_of(&wrong_second), Err(Fault::NullRead));
}

#[test]
fn an_argument_past_those_an_operation_takes_is_still_evaluated() {
    let extra =
        |operator: Operator, arguments: &[Expression]| value_of(&apply(operator, arguments));
    assert_eq!(
        extra(Operator::Safe, &[int(1), faulting()]),
        Err(Fault::NullRead)
    );
    assert_eq!(
        extra(Operator::Math(Math::Add), &[int(1), int(2), faulting()]),
        Err(Fault::NullRead)
    );
    assert_eq!(
        extra(Operator::Order(Order::Less), &[int(1), int(2), faulting()]),
        Err(Fault::NullRead)
    );
    assert_eq!(
        extra(Operator::Not, &[yes(), faulting()]),
        Err(Fault::NullRead)
    );
    assert_eq!(extra(Operator::Equal, &[int(1), int(1), int(2)]), YES);
    assert_eq!(
        extra(Operator::Math(Math::Add), &[int(1), int(2), int(3)]),
        Ok(Value::Int(3))
    );
}

#[test]
fn a_missing_field_is_malformed_before_any_later_argument_is_evaluated() {
    let compared = apply(
        Operator::Order(Order::Less),
        &[Expression::Field(9), overflowing()],
    );
    assert_eq!(value_in(&ints(&[1]), &compared), Err(Fault::WrongKind));
    let equal = apply(Operator::Equal, &[Expression::Local(9), overflowing()]);
    assert_eq!(value_in(&ints(&[1]), &equal), Err(Fault::WrongKind));
}

#[test]
fn values_of_different_kinds_are_unequal_and_never_a_fault() {
    let state = vec![Value::Null, Value::Bool(true), Value::Int(4)];
    let equal = |left: Expression, right: Expression| {
        value_in(&state, &apply(Operator::Equal, &[left, right]))
    };
    assert_eq!(equal(Expression::Field(0), int(0)), NO);
    assert_eq!(equal(int(1), Expression::Field(1)), NO);
    assert_eq!(equal(Expression::Field(2), int(4)), YES);
    assert_eq!(equal(int(4), Expression::Field(2)), YES);
    assert_eq!(equal(Expression::Field(0), null()), YES);
    assert_eq!(equal(Expression::Field(1), yes()), YES);
    assert_eq!(
        equal(Expression::Field(1), overflowing()),
        Err(Fault::Overflow)
    );
    let differ = apply(Operator::Differ, &[Expression::Field(0), int(0)]);
    assert_eq!(value_in(&state, &differ), YES);
}

fn wide_after(expression: &Expression) -> (Result<Value, Fault>, bool) {
    let ran = both_values(&[], &[], expression);
    (ran.answer, ran.beyond_32_bits)
}

#[test]
fn only_arithmetic_beyond_32_bits_or_too_large_to_hold_is_marked() {
    let above_32_bits = i64::from(i32::MAX) + 1;
    let sum = |left: i64, right: i64| apply(Operator::Math(Math::Add), &[int(left), int(right)]);
    assert_eq!(
        wide_after(&sum(i64::from(i32::MAX), 0)),
        (Ok(Value::Int(i64::from(i32::MAX))), false)
    );
    assert_eq!(
        wide_after(&sum(i64::from(i32::MAX), 1)),
        (Ok(Value::Int(above_32_bits)), true)
    );
    assert_eq!(wide_after(&overflowing()), (Err(Fault::Overflow), true));
    let unsafe_sum = apply(Operator::Safe, &[sum(MOST_SAFE_INTEGER, 1)]);
    assert_eq!(wide_after(&unsafe_sum), (Err(Fault::Overflow), true));
    let unfit = apply(Operator::Fit(IntType::U8), &[sum(above_32_bits, 0)]);
    assert_eq!(wide_after(&unfit), (Err(Fault::Outside(IntType::U8)), true));
    let remainder = apply(
        Operator::Math(Math::Remainder),
        &[int(above_32_bits), int(0)],
    );
    assert_eq!(wide_after(&remainder), (Err(Fault::Remainder), false));
    let kind = apply(Operator::Math(Math::Add), &[null(), int(above_32_bits)]);
    assert_eq!(wide_after(&kind), (Err(Fault::NullRead), false));
    let negated = apply(Operator::Negate, &[int(above_32_bits)]);
    assert_eq!(
        wide_after(&negated),
        (Ok(Value::Int(-above_32_bits)), false)
    );
    let compared = apply(Operator::Order(Order::Less), &[int(above_32_bits), int(0)]);
    assert_eq!(wide_after(&compared), (NO, false));
}

#[test]
fn a_condition_that_chooses_a_value_that_is_not_a_boolean_is_a_fault() {
    let chosen = Expression::Choose(Box::new(yes()), Box::new(int(1)), Box::new(no()));
    assert_eq!(condition(&chosen), Err(Fault::WrongKind));
    let negated = apply(Operator::Not, &[null()]);
    assert_eq!(condition(&negated), Err(Fault::NullRead));
    let and = Expression::And(Box::new(int(1)), Box::new(faulting()));
    assert_eq!(condition(&and), Err(Fault::WrongKind));
}

const FIELDS: usize = 3;

fn edge_number() -> impl Strategy<Value = i64> {
    prop_oneof![
        -3_i64..12,
        Just(i64::MAX),
        Just(i64::MIN),
        Just(MOST_SAFE_INTEGER),
        Just(-MOST_SAFE_INTEGER - 1),
        Just(i64::from(i32::MAX)),
        Just(i64::from(i32::MAX) + 1),
        Just(255),
        Just(256),
    ]
}

const NAMES: usize = 3;

fn any_name() -> impl Strategy<Value = Symbol> {
    (0..NAMES).prop_map(|position| {
        let mut symbols = Symbols::default();
        let mut named = symbols.intern("a");
        for text in ["b", "c"].iter().take(position) {
            named = symbols.intern(text);
        }
        named
    })
}

fn any_value() -> impl Strategy<Value = Value> {
    let plain = prop_oneof![
        3 => edge_number().prop_map(Value::Int),
        1 => any::<bool>().prop_map(Value::Bool),
        1 => Just(Value::Null),
        1 => any_name().prop_map(Value::Str),
    ];
    plain.prop_recursive(2, 6, 3, |inner| {
        prop_oneof![
            1 => proptest::collection::vec(inner.clone(), 0..3).prop_map(Value::sequence),
            1 => proptest::collection::btree_set(inner.clone(), 0..3).prop_map(Value::set),
            1 => proptest::collection::btree_map(inner.clone(), inner.clone(), 0..3)
                .prop_map(Value::map),
            2 => proptest::collection::btree_map(any_name(), inner, 0..4)
                .prop_map(|fields| Value::record(fields.into_iter().collect())),
        ]
    })
}

fn any_operator() -> impl Strategy<Value = Operator> {
    let set_operators = prop_oneof![
        Just(SetOperator::Has),
        Just(SetOperator::Add),
        Just(SetOperator::Delete),
        Just(SetOperator::Union),
        Just(SetOperator::Intersect),
        Just(SetOperator::Subtract),
        Just(SetOperator::IsSubset),
        Just(SetOperator::Size),
    ];
    let map_operators = prop_oneof![
        Just(MapOperator::Has),
        Just(MapOperator::Get),
        Just(MapOperator::Set),
        Just(MapOperator::Delete),
        Just(MapOperator::Size),
        Just(MapOperator::Keys),
    ];
    let sequence_operators = prop_oneof![
        Just(SequenceOperator::Size),
        Just(SequenceOperator::Get),
        Just(SequenceOperator::First),
        Just(SequenceOperator::Last),
        Just(SequenceOperator::Push),
        Just(SequenceOperator::Shift),
        Just(SequenceOperator::Pop),
        Just(SequenceOperator::Includes),
    ];
    prop_oneof![
        2 => Just(Operator::Not),
        1 => Just(Operator::Negate),
        2 => Just(Operator::SomeOf),
        1 => Just(Operator::Unwrap),
        1 => Just(Operator::Safe),
        1 => Just(Operator::Fit(IntType::U8)),
        1 => Just(Operator::Fit(IntType::I32)),
        3 => Just(Operator::Equal),
        3 => Just(Operator::Differ),
        1 => Just(Operator::Order(Order::Less)),
        1 => Just(Operator::Order(Order::LessOrEqual)),
        1 => Just(Operator::Order(Order::Greater)),
        1 => Just(Operator::Order(Order::GreaterOrEqual)),
        1 => Just(Operator::Math(Math::Add)),
        1 => Just(Operator::Math(Math::Subtract)),
        1 => Just(Operator::Math(Math::Multiply)),
        1 => Just(Operator::Math(Math::Remainder)),
        1 => Just(Operator::Math(Math::Divide)),
        2 => set_operators.prop_map(Operator::Set),
        2 => map_operators.prop_map(Operator::Map),
        2 => sequence_operators.prop_map(Operator::Sequence),
    ]
}

fn any_sweep() -> impl Strategy<Value = (Sweep, Shelf)> {
    (
        prop_oneof![Just(Sweep::Every), Just(Sweep::Some), Just(Sweep::Filter)],
        prop_oneof![Just(Shelf::Set), Just(Shelf::Sequence)],
    )
}

fn any_expression() -> impl Strategy<Value = Expression> {
    let leaf = prop_oneof![
        2 => any_value().prop_map(Expression::Const),
        2 => (0..FIELDS + 1).prop_map(Expression::Field),
        3 => (0..SLOTS + 1).prop_map(Expression::Local),
    ];
    leaf.prop_recursive(5, 40, 4, |inner| {
        let boxed = || inner.clone().prop_map(Box::new);
        let named = || proptest::collection::vec((any_name(), inner.clone()), 0..4);
        prop_oneof![
            6 => (any_operator(), proptest::collection::vec(inner.clone(), 0..4))
                .prop_map(|(operator, arguments)| Expression::Apply(operator, arguments)),
            2 => (boxed(), boxed()).prop_map(|(left, right)| Expression::And(left, right)),
            2 => (boxed(), boxed()).prop_map(|(left, right)| Expression::Or(left, right)),
            1 => (boxed(), boxed(), boxed()).prop_map(|(test, yes, no)| Expression::Choose(test, yes, no)),
            2 => (0..SLOTS, boxed(), boxed())
                .prop_map(|(slot, value, body)| Expression::Bind { slot, value, body }),
            1 => (any_sweep(), 0..SLOTS, boxed(), boxed()).prop_map(
                |((sweep, shelf), slot, source, body)| Expression::Sweep {
                    sweep,
                    shelf,
                    slot,
                    source,
                    body,
                },
            ),
            1 => (any_sweep(), (0..SLOTS, 0..SLOTS), boxed(), boxed(), boxed()).prop_map(
                |((_, shelf), (total, item), source, start, body)| Expression::Fold {
                    shelf,
                    source,
                    start,
                    total,
                    item,
                    body,
                },
            ),
            1 => proptest::collection::vec(inner.clone(), 0..3).prop_map(Expression::SequenceOf),
            1 => proptest::collection::vec(inner.clone(), 0..3).prop_map(Expression::SetOf),
            1 => proptest::collection::vec((inner.clone(), inner.clone()), 0..3)
                .prop_map(Expression::MapOf),
            2 => named().prop_map(Expression::Record),
            3 => (boxed(), any_name()).prop_map(|(record, name)| Expression::Get(record, name)),
            1 => (boxed(), named()).prop_map(|(base, changes)| Expression::With(base, changes)),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    #[test]
    fn the_prepared_form_agrees_with_the_reference_walk(
        expression in any_expression(),
        state in proptest::collection::vec(any_value(), FIELDS),
        locals in proptest::collection::vec(any_value(), SLOTS),
    ) {
        let expression = scoped(&expression);
        both_values_in(SCOPED_SLOTS, &state, &locals, &expression);
        both_truths_in(SCOPED_SLOTS, &state, &locals, &expression);
    }
}

const CODES: usize = 4;
const SHARED_BINDINGS: usize = 3;

#[derive(Clone, Debug)]
enum Step {
    Value(usize),
    Truth(usize),
    Apart(usize),
    Other(usize),
    Put(usize, Value),
}

fn any_step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0..CODES).prop_map(Step::Value),
        3 => (0..CODES).prop_map(Step::Truth),
        1 => (0..CODES).prop_map(Step::Apart),
        1 => (0..CODES).prop_map(Step::Other),
        1 => (0..SLOTS, any_value()).prop_map(|(slot, value)| Step::Put(slot, value)),
    ]
}

fn wrapped(body: Expression, bindings: &[(usize, Expression)], chosen: &[bool]) -> Expression {
    bindings
        .iter()
        .zip(chosen)
        .rev()
        .filter(|(_, wanted)| **wanted)
        .fold(body, |inner, ((slot, value), _)| Expression::Bind {
            slot: *slot,
            value: Box::new(value.clone()),
            body: Box::new(inner),
        })
}

fn any_unit() -> impl Strategy<Value = Vec<Expression>> {
    let bindings = proptest::collection::vec((0..SLOTS, any_expression()), 1..=SHARED_BINDINGS);
    let parts = proptest::collection::vec(
        (
            any_expression(),
            any_expression(),
            proptest::collection::vec(any::<bool>(), SHARED_BINDINGS),
            any::<bool>(),
        ),
        CODES,
    );
    (bindings, parts).prop_map(|(bindings, parts)| {
        parts
            .into_iter()
            .map(|(body, test, chosen, behind_a_test)| {
                let shared = wrapped(body, &bindings, &chosen);
                if behind_a_test {
                    Expression::Choose(Box::new(test.clone()), Box::new(shared), Box::new(test))
                } else {
                    shared
                }
            })
            .collect()
    })
}

fn slots_of(frame: &mut Frame<'_>) -> Vec<Result<Value, Fault>> {
    (0..SLOTS)
        .map(|slot| eval(&Expression::Local(slot), frame))
        .collect()
}

struct Units<'e> {
    expressions: &'e [Expression],
    others: &'e [Expression],
    together: Vec<Code>,
    apart: Vec<Code>,
    other: Vec<Code>,
}

impl Units<'_> {
    fn chosen(&self, step: &Step) -> Option<(&Expression, &Code)> {
        let (expressions, codes, at) = match step {
            Step::Value(at) | Step::Truth(at) => (self.expressions, &self.together, at),
            Step::Apart(at) => (self.expressions, &self.apart, at),
            Step::Other(at) => (self.others, &self.other, at),
            Step::Put(..) => return None,
        };
        Some((expressions.get(*at)?, codes.get(*at)?))
    }
}

fn agreed_in_turn(
    state: &[Value],
    locals: &[Value],
    (expressions, others): (&[Expression], &[Expression]),
    steps: &[Step],
) {
    let (expressions, others) = (&scoped_all(expressions), &scoped_all(others));
    let units = Units {
        expressions,
        others,
        together: Code::together(expressions.iter().cloned()),
        apart: expressions.iter().cloned().map(Code::new).collect(),
        other: Code::together(others.iter().cloned()),
    };
    let mut reference = Frame::new(state, SCOPED_SLOTS);
    let mut prepared = Frame::new(state, SCOPED_SLOTS);
    for (slot, value) in locals.iter().enumerate() {
        reference.put(slot, value.clone());
        prepared.put(slot, value.clone());
    }
    for step in steps {
        if let Step::Put(slot, value) = step {
            reference.put(*slot, value.clone());
            prepared.put(*slot, value.clone());
        } else if let Some((expression, code)) = units.chosen(step) {
            if matches!(step, Step::Truth(_)) {
                assert_eq!(
                    truth(expression, &mut reference),
                    code.truth(&mut prepared),
                    "the same truth or fault at {step:?}"
                );
            } else {
                assert_eq!(
                    eval(expression, &mut reference),
                    code.eval(&mut prepared),
                    "the same value or fault at {step:?}"
                );
            }
        }
        assert_eq!(
            reference.computed_beyond_32_bits(),
            prepared.computed_beyond_32_bits(),
            "the same mark for numbers beyond 32 bits after {step:?}"
        );
        assert_eq!(
            slots_of(&mut reference),
            slots_of(&mut prepared),
            "the same slots after {step:?}"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    #[test]
    fn codes_prepared_together_agree_with_the_reference_walk_in_any_order(
        expressions in any_unit(),
        others in any_unit(),
        state in proptest::collection::vec(any_value(), FIELDS),
        locals in proptest::collection::vec(any_value(), SLOTS),
        steps in proptest::collection::vec(any_step(), 1..12),
    ) {
        agreed_in_turn(&state, &locals, (&expressions, &others), &steps);
    }
}

const ACTIONS: usize = 3;
const STATES: usize = 2;

#[derive(Clone, Debug)]
enum Turn {
    Value(usize, usize),
    Truth(usize, usize),
    Action(usize),
    Put(usize, Value),
    State(usize),
}

fn few_values() -> impl Strategy<Value = Value> {
    prop_oneof![
        4 => (0_i64..3).prop_map(Value::Int),
        1 => any_value(),
    ]
}

fn any_turn() -> impl Strategy<Value = Turn> {
    prop_oneof![
        3 => (0..ACTIONS, 0..CODES).prop_map(|(action, at)| Turn::Value(action, at)),
        3 => (0..ACTIONS, 0..CODES).prop_map(|(action, at)| Turn::Truth(action, at)),
        2 => (0..ACTIONS).prop_map(Turn::Action),
        2 => (0..SLOTS, few_values()).prop_map(|(slot, value)| Turn::Put(slot, value)),
        1 => (0..STATES).prop_map(Turn::State),
    ]
}

fn any_sum() -> impl Strategy<Value = Expression> {
    let leaf = prop_oneof![
        3 => (0..SLOTS).prop_map(Expression::Local),
        1 => edge_number().prop_map(int),
    ];
    leaf.prop_recursive(2, 8, 2, |inner| {
        (
            prop_oneof![Just(Math::Add), Just(Math::Subtract), Just(Math::Multiply)],
            inner.clone(),
            inner,
        )
            .prop_map(|(math, left, right)| apply(Operator::Math(math), &[left, right]))
    })
}

fn any_comparison() -> impl Strategy<Value = Expression> {
    (
        prop_oneof![Just(Order::Less), Just(Order::Greater)],
        any_sum(),
        any_sum(),
    )
        .prop_map(|(order, left, right)| apply(Operator::Order(order), &[left, right]))
}

fn any_loop() -> impl Strategy<Value = Expression> {
    let source = prop_oneof![
        4 => (0..FIELDS).prop_map(Expression::Field),
        1 => any_expression(),
    ];
    let start = prop_oneof![3 => any_sum(), 1 => any_expression()];
    let total = prop_oneof![3 => any_sum(), 1 => any_expression()];
    let test = prop_oneof![3 => any_comparison(), 1 => any_expression()];
    (
        any_sweep(),
        (0..SLOTS, 0..SLOTS),
        source,
        (start, total, test),
        any::<bool>(),
    )
        .prop_map(
            |((sweep, shelf), (total, item), source, (start, sum, test), folds)| {
                let source = Box::new(source);
                if folds {
                    Expression::Fold {
                        shelf,
                        source,
                        start: Box::new(start),
                        total,
                        item,
                        body: Box::new(sum),
                    }
                } else {
                    Expression::Sweep {
                        sweep,
                        shelf,
                        slot: item,
                        source,
                        body: Box::new(test),
                    }
                }
            },
        )
}

fn any_field() -> impl Strategy<Value = Value> {
    let numbers = || proptest::collection::vec((-3_i64..12).prop_map(Value::Int), 0..5);
    prop_oneof![
        2 => numbers().prop_map(Value::sequence),
        2 => numbers().prop_map(|all| Value::set(all.into_iter().collect())),
        1 => any_value(),
    ]
}

type Group = (Vec<Expression>, Vec<usize>);

const IN_PLACE: [usize; SLOTS] = [0, 1, 2, 3];

fn reading(expression: &Expression, order: &[usize]) -> Expression {
    let boxed = |inner: &Expression| Box::new(reading(inner, order));
    let all = |items: &[Expression]| items.iter().map(|item| reading(item, order)).collect();
    let named = |fields: &[(Symbol, Expression)]| {
        fields
            .iter()
            .map(|(name, inner)| (*name, reading(inner, order)))
            .collect()
    };
    match expression {
        Expression::Local(slot) => Expression::Local(order.get(*slot).copied().unwrap_or(*slot)),
        Expression::Bind { slot, value, body } => Expression::Bind {
            slot: *slot,
            value: boxed(value),
            body: boxed(body),
        },
        Expression::Sweep {
            sweep,
            shelf,
            slot,
            source,
            body,
        } => Expression::Sweep {
            sweep: *sweep,
            shelf: *shelf,
            slot: *slot,
            source: boxed(source),
            body: boxed(body),
        },
        Expression::Fold {
            shelf,
            source,
            start,
            total,
            item,
            body,
        } => Expression::Fold {
            shelf: *shelf,
            source: boxed(source),
            start: boxed(start),
            total: *total,
            item: *item,
            body: boxed(body),
        },
        Expression::Apply(operator, items) => Expression::Apply(*operator, all(items)),
        Expression::SetOf(items) => Expression::SetOf(all(items)),
        Expression::SequenceOf(items) => Expression::SequenceOf(all(items)),
        Expression::And(left, right) => Expression::And(boxed(left), boxed(right)),
        Expression::Or(left, right) => Expression::Or(boxed(left), boxed(right)),
        Expression::Choose(test, yes, no) => Expression::Choose(boxed(test), boxed(yes), boxed(no)),
        Expression::Record(fields) => Expression::Record(named(fields)),
        Expression::Get(inner, name) => Expression::Get(boxed(inner), *name),
        Expression::With(base, changes) => Expression::With(boxed(base), named(changes)),
        Expression::MapOf(entries) => Expression::MapOf(
            entries
                .iter()
                .map(|(key, value)| (reading(key, order), reading(value, order)))
                .collect(),
        ),
        _ => expression.clone(),
    }
}

fn any_actions() -> impl Strategy<Value = Vec<Group>> {
    let loops = proptest::collection::vec((0..SLOTS, any_loop()), 1..=SHARED_BINDINGS);
    let action = (
        proptest::collection::vec(
            (
                any_expression(),
                proptest::collection::vec(any::<bool>(), SHARED_BINDINGS),
            ),
            1..=CODES,
        ),
        Just(IN_PLACE.to_vec()).prop_shuffle(),
        prop_oneof![3 => Just(SLOTS), 1 => 0..=SLOTS],
        proptest::option::of((0..CODES, 0..SLOTS, few_values())),
    );
    (loops, proptest::collection::vec(action, ACTIONS)).prop_map(|(loops, actions)| {
        actions
            .into_iter()
            .map(|(bodies, order, count, rebound)| {
                let mut expressions: Vec<Expression> = bodies
                    .into_iter()
                    .map(|(body, chosen)| reading(&scoped(&wrapped(body, &loops, &chosen)), &order))
                    .collect();
                if let Some((at, input, value)) = rebound {
                    let rebinding = Expression::Bind {
                        slot: order.get(input).copied().unwrap_or(SLOTS),
                        value: Box::new(Expression::Const(value)),
                        body: Box::new(int(0)),
                    };
                    expressions.insert(at.min(expressions.len()), rebinding);
                }
                (expressions, order.into_iter().take(count).collect())
            })
            .collect()
    })
}

struct Sized {
    any_size: bool,
}

impl Sized {
    fn code(&self, code: Code) -> Code {
        if self.any_size {
            code.of_any_size()
        } else {
            code
        }
    }

    fn frame<'f>(&self, frame: Frame<'f>) -> Frame<'f> {
        if self.any_size {
            frame.numbers_of(Notation::Quint(Quint::default()))
        } else {
            frame
        }
    }
}

fn rebinds_of(actions: &[Group]) -> Vec<bool> {
    actions
        .iter()
        .map(|(expressions, _)| {
            expressions
                .iter()
                .any(|expression| unbound_by(expression).len() < SLOTS)
        })
        .collect()
}

fn agreed_across(actions: &[Group], states: &[Vec<Value>], turns: &[Turn], sized: &Sized) {
    let across: Vec<Vec<Code>> = Code::across(actions.to_vec())
        .into_iter()
        .map(|codes| codes.into_iter().map(|code| sized.code(code)).collect())
        .collect();
    let apart: Vec<Vec<Code>> = actions
        .iter()
        .map(|(expressions, _)| {
            Code::together(expressions.iter().cloned())
                .into_iter()
                .map(|code| sized.code(code))
                .collect()
        })
        .collect();
    let unbound: Vec<usize> = (0..SLOTS)
        .filter(|slot| {
            actions
                .iter()
                .flat_map(|(expressions, _)| expressions)
                .all(|expression| unbound_by(expression).contains(slot))
        })
        .collect();
    let read = |frame: &mut Frame<'_>| -> Vec<Result<Value, Fault>> {
        unbound
            .iter()
            .map(|slot| eval(&Expression::Local(*slot), frame))
            .collect()
    };
    let rebinds = rebinds_of(actions);
    let mut last = None;
    let mut inputs: Vec<Value> = vec![Value::Int(0); SLOTS];
    let first = states.first().map_or(&[][..], Vec::as_slice);
    let mut reference = sized.frame(Frame::new(first, SCOPED_SLOTS));
    let mut alone = Frame::new(first, SCOPED_SLOTS);
    let mut shared = Frame::new(first, SCOPED_SLOTS);
    for turn in turns {
        match turn {
            Turn::Put(slot, value) => {
                if let Some(place) = inputs.get_mut(*slot) {
                    place.clone_from(value);
                }
            }
            Turn::State(at) => {
                let state = states.get(*at).map_or(&[][..], Vec::as_slice);
                reference = sized.frame(Frame::new(state, SCOPED_SLOTS));
                alone = Frame::reusing(state, SCOPED_SLOTS, alone.into_spare());
                shared = Frame::reusing(state, SCOPED_SLOTS, shared.into_spare());
            }
            Turn::Value(..) | Turn::Truth(..) | Turn::Action(_) => {}
        }
        let asked: Vec<(usize, usize, bool)> = match turn {
            Turn::Value(action, at) => vec![(*action, *at, false)],
            Turn::Truth(action, at) => vec![(*action, *at, true)],
            Turn::Action(action) => (0..=CODES).map(|at| (*action, at, false)).collect(),
            Turn::Put(..) | Turn::State(_) => Vec::new(),
        };
        let left_a_rebinding = asked.first().is_some_and(|(action, ..)| {
            last.is_some_and(|earlier| {
                earlier != *action && rebinds.get(earlier).copied().unwrap_or(false)
            })
        });
        if left_a_rebinding || asked.is_empty() {
            for (slot, value) in inputs.iter().enumerate() {
                reference.put(slot, value.clone());
                alone.put(slot, value.clone());
                shared.put(slot, value.clone());
            }
        }
        for (action, at, tested) in asked {
            last = Some(action);
            let (Some(expression), Some(one), Some(each)) = (
                actions
                    .get(action)
                    .and_then(|(expressions, _)| expressions.get(at)),
                apart.get(action).and_then(|codes| codes.get(at)),
                across.get(action).and_then(|codes| codes.get(at)),
            ) else {
                continue;
            };
            if tested {
                let answer = truth(expression, &mut reference);
                assert_eq!(answer, one.truth(&mut alone), "alone at {turn:?}, {at}");
                assert_eq!(answer, each.truth(&mut shared), "across at {turn:?}, {at}");
            } else {
                let answer = eval(expression, &mut reference);
                assert_eq!(answer, one.eval(&mut alone), "alone at {turn:?}, {at}");
                assert_eq!(answer, each.eval(&mut shared), "across at {turn:?}, {at}");
            }
            assert_eq!(
                alone.computed_beyond_32_bits(),
                shared.computed_beyond_32_bits(),
                "the same mark for numbers beyond 32 bits after {turn:?}, {at}"
            );
            assert_eq!(
                read(&mut alone),
                read(&mut shared),
                "the same slots no code binds after {turn:?}, {at}"
            );
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    #[test]
    fn codes_prepared_across_actions_agree_with_each_action_prepared_alone(
        actions in any_actions(),
        states in proptest::collection::vec(
            proptest::collection::vec(any_field(), FIELDS),
            STATES,
        ),
        turns in proptest::collection::vec(any_turn(), 1..24),
        any_size in any::<bool>(),
    ) {
        agreed_across(&actions, &states, &turns, &Sized { any_size });
    }
}

fn field_below(field: usize, number: i64) -> Expression {
    apply(
        Operator::Order(Order::Less),
        &[Expression::Field(field), int(number)],
    )
}

fn all_three(first: Expression, second: Expression, third: Expression) -> Expression {
    Expression::And(
        Box::new(first),
        Box::new(Expression::And(Box::new(second), Box::new(third))),
    )
}

const FIELD_OF_NUMBER_FIVE: usize = 0;
const FIELD_OF_NULL: usize = 1;

fn five_then_null() -> Vec<Value> {
    vec![Value::Int(5), Value::Null]
}

#[test]
fn a_conjunction_of_three_field_orders_is_true_when_every_part_is() {
    let all = all_three(
        field_below(FIELD_OF_NUMBER_FIVE, 6),
        field_below(FIELD_OF_NUMBER_FIVE, 7),
        field_below(FIELD_OF_NUMBER_FIVE, 8),
    );
    assert_eq!(both_truths(&five_then_null(), &[], &all).answer, Ok(true));
}

#[test]
fn a_field_order_that_faults_before_a_false_part_of_a_conjunction_is_the_answer() {
    let all = all_three(
        field_below(FIELD_OF_NUMBER_FIVE, 6),
        field_below(FIELD_OF_NULL, 6),
        field_below(FIELD_OF_NUMBER_FIVE, 1),
    );
    assert_eq!(
        both_truths(&five_then_null(), &[], &all).answer,
        Err(Fault::NullRead)
    );
}

#[test]
fn a_false_field_order_before_one_that_faults_ends_a_conjunction() {
    let all = all_three(
        field_below(FIELD_OF_NUMBER_FIVE, 6),
        field_below(FIELD_OF_NUMBER_FIVE, 1),
        field_below(FIELD_OF_NULL, 6),
    );
    assert_eq!(both_truths(&five_then_null(), &[], &all).answer, Ok(false));
}

#[test]
fn a_field_order_that_faults_as_the_last_part_of_a_conjunction_is_the_answer() {
    let all = all_three(
        field_below(FIELD_OF_NUMBER_FIVE, 6),
        field_below(FIELD_OF_NUMBER_FIVE, 7),
        field_below(FIELD_OF_NULL, 6),
    );
    assert_eq!(
        both_truths(&five_then_null(), &[], &all).answer,
        Err(Fault::NullRead)
    );
}
