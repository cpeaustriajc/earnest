use crate::read;
use earnest_ir::{Action, Code, Fault, Model, Rule};
use earnest_value::Value;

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
    let printed = format!("{:?}", step.guard.expr()).len()
        + step
            .updates
            .iter()
            .flatten()
            .map(|code| format!("{:?}", code.expr()).len())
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
    assert_eq!(answers, [1, 2, 3].map(|n| Ok(Value::Int(n))));
}

#[test]
fn a_chain_of_definitions_each_called_three_times_grows_with_its_length_not_with_its_calls() {
    let (printed, answers) = printed_size_and_answers("chaindefs.json", CHAIN_OF_DEFINITIONS);
    assert!(
        printed < LEVELS * MOST_PRINTED_PER_LEVEL,
        "printed {printed} bytes"
    );
    assert_eq!(answers, [1, 2, 3].map(|n| Ok(Value::Int(n))));
}
