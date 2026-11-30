//! A record, set, sequence or map whose parts are all constants is built once, when the code is
//! prepared. Each case is evaluated by the reference walk and by the prepared [`Code`], which
//! must agree, and against the value worked out by hand.

use earnest_ir::{Code, Expr, Frame, eval};
use earnest_value::{Symbols, Value};

fn agreed(expr: &Expr, state: &[Value]) -> Value {
    let reference = eval(expr, &mut Frame::new(state, 1));
    let prepared = Code::new(expr.clone()).eval(&mut Frame::new(state, 1));
    assert_eq!(
        reference, prepared,
        "the walk and the code agree on {expr:?}"
    );
    reference.expect("a constant has a value")
}

fn int(number: i64) -> Expr {
    Expr::Const(Value::Int(number))
}

#[test]
fn a_record_of_constants_is_the_record_of_their_values_with_its_fields_sorted() {
    let mut first = Symbols::default();
    for name in ["phase", "meals", "done", "Thinking"] {
        first.intern(name);
    }
    let mut symbols = first.alphabetical();
    let (phase, meals, done) = (
        symbols.intern("phase"),
        symbols.intern("meals"),
        symbols.intern("done"),
    );
    let thinking = Value::Str(symbols.intern("Thinking"));
    let built = Expr::Record(vec![
        (phase, Expr::Const(thinking.clone())),
        (meals, int(0)),
        (done, Expr::Const(Value::Bool(false))),
    ]);
    assert_eq!(
        agreed(&built, &[]),
        Value::record(vec![
            (done, Value::Bool(false)),
            (meals, Value::Int(0)),
            (phase, thinking),
        ])
    );
}

#[test]
fn a_set_sequence_and_map_of_constants_keep_what_building_them_each_time_keeps() {
    assert_eq!(
        agreed(&Expr::SetOf(vec![int(2), int(1), int(2)]), &[]),
        Value::set([Value::Int(1), Value::Int(2)].into_iter().collect())
    );
    assert_eq!(
        agreed(&Expr::SeqOf(vec![int(2), int(1), int(2)]), &[]),
        Value::seq(vec![Value::Int(2), Value::Int(1), Value::Int(2)])
    );
    assert_eq!(
        agreed(&Expr::MapOf(vec![(int(1), int(5)), (int(1), int(6))]), &[]),
        Value::map([(Value::Int(1), Value::Int(6))].into_iter().collect())
    );
    assert_eq!(
        agreed(
            &Expr::SetOf(vec![Expr::SeqOf(vec![]), Expr::SeqOf(vec![])]),
            &[]
        ),
        Value::set([Value::seq(vec![])].into_iter().collect())
    );
}

#[test]
fn a_part_that_reads_the_state_is_read_in_each_state() {
    let built = Expr::SeqOf(vec![int(1), Expr::Field(0)]);
    for field in [Value::Int(3), Value::Int(4)] {
        assert_eq!(
            agreed(&built, std::slice::from_ref(&field)),
            Value::seq(vec![Value::Int(1), field.clone()])
        );
    }
}
