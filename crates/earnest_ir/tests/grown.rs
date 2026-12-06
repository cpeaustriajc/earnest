//! A fold whose body only adds an item to its total, pushes one onto it or puts one key into
//! it, as Quint's `map`, `mapBy` and `foldl` with `append` are lowered, gives what the
//! reference walk gives: the same value, the same fault at the same item, and the same answer
//! when the total is not of the kind the step needs.

use earnest_ir::{
    Code, Expression, Fault, Frame, MapOperator, Math, Operator, SequenceOperator, SetOperator,
    Shelf, Sweep, eval,
};
use earnest_value::Value;
use proptest::prelude::*;

const SLOTS: usize = 6;
const TOTAL: usize = 0;
const ITEM: usize = 1;
const OUTER: usize = 2;
const INPUT: usize = 3;

fn int(number: i64) -> Expression {
    Expression::Const(Value::Int(number))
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

fn fold(shelf: Shelf, source: Expression, start: Expression, body: Expression) -> Expression {
    Expression::Fold {
        shelf,
        source: Box::new(source),
        start: Box::new(start),
        total: TOTAL,
        item: ITEM,
        body: Box::new(body),
    }
}

struct Agreed(Result<Value, Fault>);

fn agreed(state: &[Value], input: &Value, expression: &Expression) -> Agreed {
    let run = |evaluate: &dyn Fn(&mut Frame<'_>) -> Result<Value, Fault>| {
        let mut frame = Frame::new(state, SLOTS);
        frame.put(INPUT, input.clone());
        evaluate(&mut frame)
    };
    let reference = run(&|frame| eval(expression, frame));
    let code = Code::new(expression.clone());
    let prepared = run(&|frame| code.eval(frame));
    assert_eq!(
        reference, prepared,
        "the walk and the code agree on {expression:?}"
    );
    let together = Code::together([expression.clone(), expression.clone()]);
    for code in &together {
        let twice = run(&|frame| code.eval(frame));
        assert_eq!(
            reference, twice,
            "codes prepared together agree on {expression:?}"
        );
    }
    Agreed(reference)
}

fn alone(expression: &Expression) -> Result<Value, Fault> {
    agreed(&[], &Value::Null, expression).0
}

fn half_of_item() -> Expression {
    apply(
        Operator::Math(Math::Divide),
        &[Expression::Local(ITEM), int(2)],
    )
}

#[test]
fn a_set_map_adds_each_image_once() {
    let answer = alone(&fold(
        Shelf::Set,
        Expression::Const(set_value(&[1, 2, 3, 4])),
        Expression::Const(set_value(&[])),
        apply(
            Operator::Set(SetOperator::Add),
            &[Expression::Local(TOTAL), half_of_item()],
        ),
    ));
    assert_eq!(answer, Ok(set_value(&[0, 1, 2])), "1/2, 2/2, 3/2 and 4/2");
}

#[test]
fn an_append_keeps_the_items_in_order() {
    let answer = alone(&fold(
        Shelf::Sequence,
        Expression::Const(sequence_value(&[5, 3, 5])),
        Expression::Const(sequence_value(&[9])),
        apply(
            Operator::Sequence(SequenceOperator::Push),
            &[Expression::Local(TOTAL), Expression::Local(ITEM)],
        ),
    ));
    assert_eq!(
        answer,
        Ok(sequence_value(&[9, 5, 3, 5])),
        "the start, then each item"
    );
}

#[test]
fn a_map_by_puts_each_key_with_its_image() {
    let answer = alone(&fold(
        Shelf::Set,
        Expression::Const(set_value(&[2, 4])),
        Expression::Const(Value::map(std::collections::BTreeMap::new())),
        apply(
            Operator::Map(MapOperator::Set),
            &[
                Expression::Local(TOTAL),
                Expression::Local(ITEM),
                half_of_item(),
            ],
        ),
    ));
    let wanted = Value::map(
        [
            (Value::Int(2), Value::Int(1)),
            (Value::Int(4), Value::Int(2)),
        ]
        .into_iter()
        .collect(),
    );
    assert_eq!(answer, Ok(wanted), "2 to 1 and 4 to 2");
}

#[test]
fn a_step_that_faults_on_an_item_is_the_folds_fault() {
    let answer = alone(&fold(
        Shelf::Sequence,
        Expression::Const(sequence_value(&[1, 0])),
        Expression::Const(sequence_value(&[])),
        apply(
            Operator::Sequence(SequenceOperator::Push),
            &[
                Expression::Local(TOTAL),
                apply(
                    Operator::Math(Math::Divide),
                    &[int(6), Expression::Local(ITEM)],
                ),
            ],
        ),
    ));
    assert_eq!(answer, Err(Fault::Division), "6 / 0 at the second item");
}

#[test]
fn a_total_of_the_wrong_kind_faults_only_after_the_item_is_worked_out() {
    let add_to = |start: Value, added: Expression| {
        alone(&fold(
            Shelf::Set,
            Expression::Const(set_value(&[0])),
            Expression::Const(start),
            apply(
                Operator::Set(SetOperator::Add),
                &[Expression::Local(TOTAL), added],
            ),
        ))
    };
    assert_eq!(
        add_to(Value::Int(3), Expression::Local(ITEM)),
        Err(Fault::WrongKind),
        "a number is not a set"
    );
    assert_eq!(
        add_to(Value::Null, Expression::Local(ITEM)),
        Err(Fault::NullRead),
        "null is read as a set"
    );
    let dividing = apply(
        Operator::Math(Math::Divide),
        &[int(1), Expression::Local(ITEM)],
    );
    assert_eq!(
        add_to(Value::Int(3), dividing),
        Err(Fault::Division),
        "the item's fault comes before the total's kind"
    );
}

#[test]
fn a_total_of_the_wrong_kind_is_no_fault_when_there_is_no_item() {
    let answer = alone(&fold(
        Shelf::Sequence,
        Expression::Const(sequence_value(&[])),
        int(3),
        apply(
            Operator::Sequence(SequenceOperator::Push),
            &[Expression::Local(TOTAL), Expression::Local(ITEM)],
        ),
    ));
    assert_eq!(answer, Ok(Value::Int(3)), "no item, no step");
}

#[test]
fn a_step_that_reads_its_total_again_is_still_folded_item_by_item() {
    let size = apply(
        Operator::Set(SetOperator::Size),
        &[Expression::Local(TOTAL)],
    );
    let answer = alone(&fold(
        Shelf::Set,
        Expression::Const(set_value(&[7, 8, 9])),
        Expression::Const(set_value(&[])),
        apply(
            Operator::Set(SetOperator::Add),
            &[Expression::Local(TOTAL), size],
        ),
    ));
    assert_eq!(
        answer,
        Ok(set_value(&[0, 1, 2])),
        "the size before each step"
    );
}

#[test]
fn a_start_that_another_part_still_holds_is_left_as_it_was() {
    let start = Expression::Local(INPUT);
    let grown = fold(
        Shelf::Sequence,
        Expression::Const(sequence_value(&[1, 2])),
        start.clone(),
        apply(
            Operator::Sequence(SequenceOperator::Push),
            &[Expression::Local(TOTAL), Expression::Local(ITEM)],
        ),
    );
    let both = Expression::SequenceOf(vec![grown, start]);
    let answer = agreed(&[], &sequence_value(&[0]), &both).0;
    assert_eq!(
        answer,
        Ok(Value::sequence(vec![
            sequence_value(&[0, 1, 2]),
            sequence_value(&[0])
        ])),
        "the input keeps its one item"
    );
}

#[test]
fn a_start_that_faults_comes_before_a_source_of_the_wrong_kind() {
    let answer = alone(&fold(
        Shelf::Set,
        int(4),
        apply(Operator::Math(Math::Divide), &[int(1), int(0)]),
        apply(
            Operator::Set(SetOperator::Add),
            &[Expression::Local(TOTAL), Expression::Local(ITEM)],
        ),
    ));
    assert_eq!(
        answer,
        Err(Fault::Division),
        "the kind of the source is read after the start"
    );
}

#[derive(Clone, Copy, Debug)]
enum Growth {
    Add,
    Push,
    Put,
}

fn any_growth() -> impl Strategy<Value = Growth> {
    prop_oneof![Just(Growth::Add), Just(Growth::Push), Just(Growth::Put)]
}

fn any_small() -> impl Strategy<Value = Value> {
    prop_oneof![
        4 => (-2_i64..4).prop_map(Value::Int),
        1 => Just(Value::Null),
        2 => proptest::collection::btree_set((-2_i64..4).prop_map(Value::Int), 0..4).prop_map(Value::set),
        2 => proptest::collection::vec((-2_i64..4).prop_map(Value::Int), 0..4).prop_map(Value::sequence),
        1 => proptest::collection::btree_map((-2_i64..4).prop_map(Value::Int), (-2_i64..4).prop_map(Value::Int), 0..3)
            .prop_map(Value::map),
    ]
}

fn any_image() -> impl Strategy<Value = Expression> {
    prop_oneof![
        3 => Just(Expression::Local(ITEM)),
        2 => Just(half_of_item()),
        2 => Just(apply(Operator::Math(Math::Divide), &[int(2), Expression::Local(ITEM)])),
        1 => Just(Expression::Local(OUTER)),
        1 => Just(Expression::Local(INPUT)),
        1 => Just(Expression::Field(0)),
        1 => Just(apply(Operator::Math(Math::Add), &[Expression::Local(ITEM), Expression::Local(OUTER)])),
        1 => Just(apply(Operator::Set(SetOperator::Size), &[Expression::Local(TOTAL)])),
    ]
}

fn grown(
    growth: Growth,
    shelf: Shelf,
    source: Expression,
    start: Expression,
    image: Expression,
) -> Expression {
    let total = Expression::Local(TOTAL);
    let body = match growth {
        Growth::Add => apply(Operator::Set(SetOperator::Add), &[total, image]),
        Growth::Push => apply(Operator::Sequence(SequenceOperator::Push), &[total, image]),
        Growth::Put => apply(
            Operator::Map(MapOperator::Set),
            &[total, Expression::Local(ITEM), image],
        ),
    };
    fold(shelf, source, start, body)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4096))]

    #[test]
    fn a_fold_that_grows_its_total_agrees_with_the_reference_walk(
        growth in any_growth(),
        shelf in prop_oneof![Just(Shelf::Set), Just(Shelf::Sequence)],
        source in any_small(),
        start in any_small(),
        image in any_image(),
        field in any_small(),
        input in any_small(),
        outer in any_small(),
        inside_a_sweep in any::<bool>(),
    ) {
        let start = match start {
            Value::Int(0) => Expression::Local(INPUT),
            Value::Int(-2) => apply(Operator::Math(Math::Divide), &[int(1), int(0)]),
            other => Expression::Const(other),
        };
        let folded = grown(growth, shelf, Expression::Const(source), start, image);
        let expression = if inside_a_sweep {
            Expression::Sweep {
                sweep: Sweep::Filter,
                shelf: Shelf::Sequence,
                slot: OUTER,
                source: Box::new(Expression::Const(Value::sequence(vec![outer, Value::Int(1)]))),
                body: Box::new(apply(
                    Operator::Differ,
                    &[folded, Expression::Const(Value::Null)],
                )),
            }
        } else {
            Expression::SequenceOf(vec![folded.clone(), folded])
        };
        let _ = agreed(&[field], &input, &expression);
    }
}
