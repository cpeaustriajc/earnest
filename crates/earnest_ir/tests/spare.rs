//! A search builds the frame of each state from the slots the last one left
//! ([`Frame::reusing`]). A value an update kept from its guard in one state must be bound again
//! in the next, and every answer must be the one a fresh frame gives.

use earnest_ir::{Code, Expression, Frame, Operator, Spare};
use earnest_value::Value;

const SLOT: usize = 0;

fn bound(body: Expression) -> Expression {
    Expression::Bind {
        slot: SLOT,
        value: Box::new(Expression::Field(0)),
        body: Box::new(body),
    }
}

fn guard_and_update() -> (Code, Code) {
    let guard = bound(Expression::Apply(
        Operator::Equal,
        vec![Expression::Local(SLOT), Expression::Const(Value::Int(1))],
    ));
    let update = bound(Expression::Local(SLOT));
    let mut codes = Code::together([guard, update]).into_iter();
    let guard = codes.next().expect("the guard");
    let update = codes.next().expect("the update");
    (guard, update)
}

#[test]
fn a_frame_built_from_the_last_one_binds_again_what_the_last_one_kept() {
    let (guard, update) = guard_and_update();
    let mut spare = Spare::default();
    for number in [1, 2, 1, 3] {
        let state = [Value::Int(number)];
        let mut fresh = Frame::new(&state, 1);
        let expected = (guard.truth(&mut fresh), update.eval(&mut fresh));
        let mut reused = Frame::reusing(&state, 1, spare);
        let found = (guard.truth(&mut reused), update.eval(&mut reused));
        assert_eq!(found, expected, "state {number}");
        assert_eq!(
            found.1,
            Ok(Value::Int(number)),
            "the update reads this state"
        );
        spare = reused.into_spare();
    }
}

#[test]
fn a_frame_built_from_a_smaller_one_has_every_slot_asked_for() {
    let state = [Value::Int(7)];
    let small = Frame::reusing(&state, 1, Spare::default()).into_spare();
    let mut frame = Frame::reusing(&state, 3, small);
    frame.put(2, Value::Int(9));
    let read = Code::new(Expression::Local(2)).eval(&mut frame);
    assert_eq!(read, Ok(Value::Int(9)));
}
