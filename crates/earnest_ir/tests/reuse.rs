//! The search keeps the answer of a guard or an update while the inputs it reads stay the same.
//! It may do so only for an expression that binds nothing and sweeps nothing, so that its answer
//! depends on the state and the slots it reads alone, and it must put every input again when an
//! expression may overwrite the slot of one. These cases pin both answers.

use earnest_ir::{Action, Code, Expression, Input, Math, Operator, Order, Shelf, Sweep};
use earnest_value::{Domain, Value};

fn code(expression: Expression) -> Code {
    Code::new(expression)
}

fn input(name: &str, slot: usize) -> Input {
    let values = vec![Value::Int(0), Value::Int(1)];
    Input {
        name: name.to_owned(),
        slot,
        domain: Domain::OneOf(values.clone()),
        values,
    }
}

fn sum(left: Expression, right: Expression) -> Expression {
    Expression::Apply(Operator::Math(Math::Add), vec![left, right])
}

fn action(inputs: Vec<Input>, guard: Expression, updates: Vec<Expression>) -> Action {
    let mut codes = Code::together(std::iter::once(guard).chain(updates)).into_iter();
    let guard = codes.next().expect("the guard comes first");
    Action {
        id: "act".to_owned(),
        label: "acts".to_owned(),
        line: 1,
        inputs,
        guard,
        updates: codes.map(Some).collect(),
        slots: 4,
    }
}

#[test]
fn an_expression_that_binds_a_slot_reads_no_slots_that_could_stand_for_it() {
    let binds = Expression::Bind {
        slot: 2,
        value: Box::new(Expression::Local(0)),
        body: Box::new(Expression::Local(2)),
    };
    assert_eq!(code(binds).slots_read(), None);
}

#[test]
fn an_expression_that_sweeps_a_collection_reads_no_slots_that_could_stand_for_it() {
    let sweeps = Expression::Sweep {
        sweep: Sweep::Some,
        shelf: Shelf::Set,
        slot: 2,
        source: Box::new(Expression::Field(0)),
        body: Box::new(Expression::Local(2)),
    };
    assert_eq!(code(sweeps).slots_read(), None);
}

#[test]
fn an_expression_that_reads_slots_names_each_once_in_order() {
    let reads = sum(
        sum(Expression::Local(3), Expression::Field(0)),
        sum(Expression::Local(1), Expression::Local(3)),
    );
    assert_eq!(code(reads).slots_read(), Some(vec![1, 3]));
}

#[test]
fn an_expression_that_reads_only_fields_reads_no_slot() {
    let fields = Expression::Apply(
        Operator::Order(Order::Less),
        vec![
            Expression::Field(0),
            sum(Expression::Field(1), Expression::Const(Value::Int(2))),
        ],
    );
    assert_eq!(code(fields).slots_read(), Some(Vec::new()));
}

#[test]
fn a_guard_that_binds_the_slot_of_an_input_may_overwrite_it() {
    let guard = Expression::Bind {
        slot: 1,
        value: Box::new(Expression::Const(Value::Int(7))),
        body: Box::new(Expression::Const(Value::Bool(true))),
    };
    let rebinding = action(
        vec![input("a", 0), input("b", 1)],
        guard,
        vec![Expression::Local(1)],
    );
    assert!(rebinding.inputs_may_be_overwritten());
}

#[test]
fn two_inputs_on_one_slot_may_overwrite_each_other() {
    let shared = action(
        vec![input("a", 0), input("b", 0)],
        Expression::Const(Value::Bool(true)),
        vec![Expression::Local(0)],
    );
    assert!(shared.inputs_may_be_overwritten());
}

#[test]
fn an_action_that_only_reads_its_inputs_overwrites_none() {
    let plain = action(
        vec![input("a", 0), input("b", 1)],
        Expression::Apply(
            Operator::Order(Order::Less),
            vec![Expression::Local(1), Expression::Const(Value::Int(1))],
        ),
        vec![sum(Expression::Field(0), Expression::Local(0))],
    );
    assert!(!plain.inputs_may_be_overwritten());
}
