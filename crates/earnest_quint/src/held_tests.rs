use crate::held::placed;
use crate::read;
use earnest_ir::{Action, Code, Expression, Fault, Math, Model, Operator, Rule};
use earnest_value::{Symbols, Value};

const HELD: &str = include_str!("../fixtures/held.json");
const CHAIN_OF_VALUES: &str = include_str!("../fixtures/chainvals.json");
const CHAIN_OF_DEFINITIONS: &str = include_str!("../fixtures/chaindefs.json");
const MOST_PRINTED_PER_LEVEL: usize = 1000;
const LEVELS: usize = 8;

fn model(name: &str, source: &str) -> Model {
    read(name, source).unwrap_or_else(|problems| panic!("unreadable: {problems:?}"))
}

fn evaluated(code: &Code, slots: usize, at: i64) -> Result<Value, Fault> {
    let state = [Value::Int(at)];
    code.eval(&mut crate::frame(&state, slots))
}

fn found_rule<'m>(model: &'m Model, id: &str) -> &'m Rule {
    model
        .rules
        .iter()
        .find(|rule| rule.id == id)
        .unwrap_or_else(|| panic!("no rule {id}"))
}

fn rule(model: &Model, id: &str) -> Result<Value, Fault> {
    let found = found_rule(model, id);
    evaluated(&found.holds, found.slots, 0)
}

fn action<'m>(model: &'m Model, id: &str) -> &'m Action {
    model
        .actions
        .iter()
        .find(|action| action.id == id)
        .unwrap_or_else(|| panic!("no action {id}"))
}

fn first_update(action: &Action) -> &Code {
    action
        .updates
        .first()
        .and_then(Option::as_ref)
        .unwrap_or_else(|| panic!("{} updates its variable", action.id))
}

fn update(action: &Action, at: i64) -> Result<Value, Fault> {
    evaluated(first_update(action), action.slots, at)
}

#[test]
fn a_value_that_faults_is_not_evaluated_where_quint_does_not_read_it() {
    let held = model("held.json", HELD);
    for id in [
        "falseIf",
        "falseAnd",
        "trueOr",
        "falseImplies",
        "emptySet",
        "testThatCanFault",
    ] {
        assert_eq!(rule(&held, id), Ok(Value::Bool(true)), "{id}");
    }
}

#[test]
fn a_value_that_faults_faults_where_it_is_read_and_after_an_earlier_fault() {
    let held = model("held.json", HELD);
    assert_eq!(rule(&held, "faultsWhenRead"), Err(Fault::Missing));
    assert_eq!(rule(&held, "earlierFault"), Err(Fault::Missing));
    assert_eq!(rule(&held, "earlierSibling"), Err(Fault::Missing));
}

#[test]
fn of_two_values_that_fault_the_one_quint_reads_first_gives_the_fault() {
    let held = model("held.json", HELD);
    assert_eq!(rule(&held, "earlierHeld"), Err(Fault::Missing));
    assert_eq!(rule(&held, "earlierHeldTurned"), Err(Fault::ByZero));
    assert_eq!(rule(&held, "earlierHeldInATest"), Err(Fault::ByZero));
    assert_eq!(rule(&held, "earlierArgument"), Err(Fault::Missing));
}

fn added(parts: impl Iterator<Item = Expression>) -> Expression {
    parts
        .reduce(|sum, part| Expression::Apply(Operator::Math(Math::Add), vec![sum, part]))
        .unwrap_or(Expression::Const(Value::Int(0)))
}

#[test]
fn a_held_value_is_bound_inside_the_binder_of_a_slot_it_reads() {
    let (bound, held) = (0, 1);
    let value = added((2..8).map(|by| {
        Expression::Apply(
            Operator::Math(Math::Multiply),
            vec![Expression::Local(bound), Expression::Const(Value::Int(by))],
        )
    }));
    let read_six_times = added((0..6).map(|_| Expression::Local(held)));
    let body = Expression::And(
        Box::new(Expression::Const(Value::Bool(true))),
        Box::new(Expression::Bind {
            slot: bound,
            value: Box::new(Expression::Const(Value::Int(5))),
            body: Box::new(Expression::Apply(
                Operator::Equal,
                vec![read_six_times, Expression::Const(Value::Int(6 * 5 * 27))],
            )),
        }),
    );
    let code = Code::new(placed(body, held, &value, &[]));
    assert_eq!(evaluated(&code, 2, 0), Ok(Value::Bool(true)));
}

#[test]
fn a_held_value_read_in_a_change_faults_after_the_base_of_the_change() {
    let held = 0;
    let by_zero = added((1..8).map(|number| {
        Expression::Apply(
            Operator::Math(Math::Divide),
            vec![
                Expression::Const(Value::Int(number)),
                Expression::Const(Value::Int(0)),
            ],
        )
    }));
    let changed = Expression::With(
        Box::new(Expression::Const(Value::Null)),
        vec![(
            Symbols::default().intern("total"),
            added((0..6).map(|_| Expression::Local(held))),
        )],
    );
    let code = Code::new(placed(changed, held, &by_zero, &[]));
    assert_eq!(evaluated(&code, 1, 0), Err(Fault::NullRead));
}

#[test]
fn a_value_that_faults_is_not_evaluated_by_a_guard_that_fails_or_does_not_read_it() {
    let held = model("held.json", HELD);
    let guarded = action(&held, "guarded");
    let guard = |at| evaluated(&guarded.guard, guarded.slots, at);
    assert_eq!(guard(0), Ok(Value::Bool(false)));
    assert_eq!(guard(150), Ok(Value::Bool(true)));
    assert_eq!(update(guarded, 150), Err(Fault::Missing));
}

fn printed_size_and_answers(name: &str, source: &str) -> (usize, Vec<Result<Value, Fault>>) {
    let chain = model(name, source);
    let step = action(&chain, "step");
    let printed = format!("{:?}", step.guard.expression()).len()
        + step
            .updates
            .iter()
            .flatten()
            .map(|code| format!("{:?}", code.expression()).len())
            .sum::<usize>();
    (printed, (0..3).map(|at| update(step, at)).collect())
}

#[test]
fn a_chain_of_values_each_read_three_times_grows_with_its_length_not_with_its_reads() {
    let (printed, answers) = printed_size_and_answers("chainvals.json", CHAIN_OF_VALUES);
    assert!(
        printed < LEVELS * MOST_PRINTED_PER_LEVEL,
        "printed {printed} bytes"
    );
    assert_eq!(answers, [1, 2, 3].map(|number| Ok(Value::Int(number))));
}

#[test]
fn a_chain_of_definitions_each_called_three_times_grows_with_its_length_not_with_its_calls() {
    let (printed, answers) = printed_size_and_answers("chaindefs.json", CHAIN_OF_DEFINITIONS);
    assert!(
        printed < LEVELS * MOST_PRINTED_PER_LEVEL,
        "printed {printed} bytes"
    );
    assert_eq!(answers, [1, 2, 3].map(|number| Ok(Value::Int(number))));
}
