//! An action's guard and updates often read one folded list many times, in the guard, in each
//! update and inside loops over other items. Prepared together, a fold or a test over items that
//! reads only the state and the inputs is worked out once for each combination of inputs and
//! each depth of loops it is read at, and one that reads the item of a loop around it is worked
//! out again for each item. Each answer is the one the reference walk gives.

use earnest_ir::{
    Code, Expression, Fault, Frame, Math, Operator, Order, Shelf, Sweep, eval, truth,
};
use earnest_value::Value;
use std::time::Instant;

const INPUT: usize = 0;
const ITEM: usize = 1;
const TOTAL: usize = 2;
const STEP: usize = 3;
const HELD: usize = 4;
const SLOTS: usize = 5;
const LONG_LIST: i64 = 400;
const DEPTHS_READ_AT: usize = 2;
const LOOPS_BEFORE_A_DEADLINE_IS_READ: usize = 1024;

fn int(number: i64) -> Expression {
    Expression::Const(Value::Int(number))
}

fn apply(operator: Operator, arguments: Vec<Expression>) -> Expression {
    Expression::Apply(operator, arguments)
}

fn plus(left: Expression, right: Expression) -> Expression {
    apply(Operator::Math(Math::Add), vec![left, right])
}

fn below(left: Expression, right: Expression) -> Expression {
    apply(Operator::Order(Order::Less), vec![left, right])
}

fn sum_from(start: Expression, list: Expression) -> Expression {
    Expression::Fold {
        shelf: Shelf::Sequence,
        source: Box::new(list),
        start: Box::new(start),
        total: TOTAL,
        item: STEP,
        body: Box::new(plus(Expression::Local(TOTAL), Expression::Local(STEP))),
    }
}

fn each_of(numbers: &[i64], sweep: Sweep, body: Expression) -> Expression {
    Expression::Sweep {
        sweep,
        shelf: Shelf::Set,
        slot: ITEM,
        source: Box::new(Expression::Const(Value::set(
            numbers.iter().copied().map(Value::Int).collect(),
        ))),
        body: Box::new(body),
    }
}

fn held(value: Expression, body: Expression) -> Expression {
    Expression::Bind {
        slot: HELD,
        value: Box::new(value),
        body: Box::new(body),
    }
}

fn long_list() -> Value {
    Value::sequence((1..=LONG_LIST).map(Value::Int).collect())
}

fn total_of_the_list() -> Expression {
    sum_from(Expression::Local(INPUT), Expression::Field(0))
}

fn guard_and_updates_reading_one_total() -> Vec<Expression> {
    let guard = each_of(
        &[1, 2, 3],
        Sweep::Every,
        held(
            total_of_the_list(),
            below(Expression::Local(ITEM), Expression::Local(HELD)),
        ),
    );
    let first = held(total_of_the_list(), plus(Expression::Local(HELD), int(1)));
    let second = held(total_of_the_list(), plus(Expression::Local(HELD), int(2)));
    vec![guard, first, second]
}

fn walked(expressions: &[Expression], state: &[Value], input: i64) -> Vec<Result<Value, Fault>> {
    let mut frame = Frame::new(state, SLOTS);
    frame.put(INPUT, Value::Int(input));
    expressions
        .iter()
        .map(|expression| eval(expression, &mut frame))
        .collect()
}

fn prepared(
    codes: &[Code],
    state: &[Value],
    input: i64,
    deadline: Option<Instant>,
) -> Vec<Result<Value, Fault>> {
    let mut frame = Frame::new(state, SLOTS).until(deadline);
    frame.put(INPUT, Value::Int(input));
    codes.iter().map(|code| code.eval(&mut frame)).collect()
}

#[test]
fn a_fold_that_reads_no_loop_is_worked_out_once_at_each_depth_for_the_guard_and_the_updates() {
    let expressions = guard_and_updates_reading_one_total();
    let codes = Code::together(expressions.clone());
    let state = [long_list()];
    let passed = Some(Instant::now());
    let loops_kept = usize::try_from(LONG_LIST).unwrap_or(usize::MAX) * DEPTHS_READ_AT + 3;
    assert!(
        loops_kept < LOOPS_BEFORE_A_DEADLINE_IS_READ,
        "the fold at each depth and the guard's loop stay below the first reading of the clock"
    );
    for input in [0, 5] {
        assert_eq!(
            prepared(&codes, &state, input, passed),
            walked(&expressions, &state, input),
            "the fold is worked out once with input {input}, so the passed deadline is never read"
        );
    }
}

#[test]
fn the_same_fold_worked_out_for_each_reading_meets_a_passed_deadline() {
    let codes: Vec<Code> = guard_and_updates_reading_one_total()
        .into_iter()
        .map(Code::new)
        .collect();
    let state = [long_list()];
    let answers = prepared(&codes, &state, 0, Some(Instant::now()));
    assert!(
        answers.contains(&Err(Fault::Stopped)),
        "codes prepared apart work the fold out for each reading: {answers:?}"
    );
}

#[test]
fn a_fold_that_reads_the_item_of_a_loop_around_it_is_worked_out_for_each_item() {
    let shifted = || sum_from(Expression::Local(ITEM), Expression::Field(0));
    let within = || {
        each_of(
            &[0, 1, 2, 3, 4, 5],
            Sweep::Filter,
            Expression::And(
                Box::new(below(int(4), shifted())),
                Box::new(below(shifted(), int(8))),
            ),
        )
    };
    let expressions = vec![within(), within()];
    let codes = Code::together(expressions.clone());
    let state = [Value::sequence(vec![Value::Int(1), Value::Int(2)])];
    let expected = Value::set([2, 3, 4].into_iter().map(Value::Int).collect());
    assert_eq!(
        prepared(&codes, &state, 0, None),
        vec![Ok(expected.clone()), Ok(expected)],
        "each item adds itself to 1 + 2"
    );
    assert_eq!(
        prepared(&codes, &state, 0, None),
        walked(&expressions, &state, 0)
    );
}

#[test]
fn a_kept_fold_inside_a_loop_gives_the_truth_the_walk_gives() {
    let guard = guard_and_updates_reading_one_total()
        .into_iter()
        .next()
        .unwrap_or(Expression::Const(Value::Null));
    let code = Code::together([guard.clone(), total_of_the_list()])
        .into_iter()
        .next()
        .unwrap_or_else(|| Code::new(Expression::Const(Value::Null)));
    for list in [long_list(), Value::sequence(Vec::new()), Value::Int(3)] {
        let state = [list];
        let mut walk = Frame::new(&state, SLOTS);
        walk.put(INPUT, Value::Int(0));
        let mut frame = Frame::new(&state, SLOTS);
        frame.put(INPUT, Value::Int(0));
        assert_eq!(code.truth(&mut frame), truth(&guard, &mut walk));
    }
}
