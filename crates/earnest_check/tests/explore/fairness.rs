use crate::build::{Sketch, below, int, is, steps, texts};
use earnest_check::{Limits, Outcome, RuleKind, RuleOutcome, Verdict, explore};
use earnest_ir::{Code, Eventually, Expression, Fairness, Model};

const STAYS: &str = "nothing changes the state from here, so the run can stay in it forever";
const STOPS: &str =
    "the run may stop here, because no step it must take can change the state from here";
const ACTION_A: usize = 0;
const ACTION_B: usize = 1;
const OUT: usize = 2;

fn only(actions: &[&[usize]]) -> Fairness {
    Fairness {
        step: false,
        actions: actions.iter().map(|part| part.to_vec()).collect(),
    }
}

fn with_the_step(actions: &[&[usize]]) -> Fairness {
    Fairness {
        step: true,
        ..only(actions)
    }
}

fn nothing_fair() -> Fairness {
    only(&[])
}

fn reaches(id: &str, goal: Expression, fairness: Fairness) -> Eventually {
    Eventually {
        id: id.to_owned(),
        says: format!("{id} comes"),
        line: 1,
        after: None,
        reaches: Code::new(goal),
        slots: 0,
        fair: Some(fairness),
    }
}

fn searched(model: &Model) -> Outcome {
    let one = explore(
        model,
        &Limits {
            jobs: 1,
            ..Limits::default()
        },
    );
    let four = explore(
        model,
        &Limits {
            jobs: 4,
            ..Limits::default()
        },
    );
    assert_eq!(one, four, "one worker and four find the same");
    one
}

fn the_rule<'a>(outcome: &'a Outcome, id: &str) -> &'a RuleOutcome {
    let found = outcome
        .rules
        .iter()
        .find(|rule| rule.id == id)
        .unwrap_or_else(|| panic!("no outcome for {id} in {:?}", outcome.rules));
    assert_eq!(found.kind, RuleKind::Eventually, "{id} is about runs");
    found
}

fn holds(outcome: &Outcome, id: &str) {
    let found = the_rule(outcome, id);
    assert_eq!(found.verdict, Verdict::Holds, "{id} holds: {found:?}");
    assert_eq!(found.path, None, "{id}: a rule that holds has no path");
}

fn broken(outcome: &Outcome, id: &str) -> (Vec<String>, Vec<String>, Option<usize>, String) {
    let found = the_rule(outcome, id);
    assert_eq!(found.verdict, Verdict::Broken, "{id} is broken: {found:?}");
    let path = found
        .path
        .as_ref()
        .unwrap_or_else(|| panic!("{id} has a path: {found:?}"));
    (
        texts(&path.start),
        steps(path),
        found.repeats_from,
        found.reason.clone().unwrap_or_default(),
    )
}

fn owned(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_owned()).collect()
}

fn with(sketch: Sketch, rules: Vec<Eventually>) -> Model {
    let mut model = sketch.model();
    model.runs.eventually = rules;
    model
}

fn still() -> (Sketch, Expression) {
    let mut sketch = Sketch::new();
    let number = sketch.number("n", 0, 1, &[0]);
    (sketch, number)
}

fn one_way_out() -> (Sketch, Expression) {
    let mut sketch = Sketch::new();
    let number = sketch.number("n", 0, 1, &[0]);
    sketch.action("up", below(&number, 1), &[(&number, int(1))]);
    sketch.action("never", is(&number, 5), &[(&number, int(0))]);
    (sketch, number)
}

fn swing(out_from: fn(&Expression) -> Expression) -> (Sketch, Expression) {
    let mut sketch = Sketch::new();
    let number = sketch.number("n", 0, 2, &[0]);
    let out_from = out_from(&number);
    sketch.action("a", is(&number, 0), &[(&number, int(1))]);
    sketch.action("b", is(&number, 1), &[(&number, int(0))]);
    sketch.action("out", out_from, &[(&number, int(2))]);
    (sketch, number)
}

#[test]
fn a_state_without_ways_out_is_kept_forever_whatever_is_fair() {
    let (sketch, number) = still();
    let model = with(
        sketch,
        vec![
            reaches("unfair", is(&number, 1), nothing_fair()),
            reaches("stepFair", is(&number, 1), with_the_step(&[])),
        ],
    );
    let outcome = searched(&model);
    for id in ["unfair", "stepFair"] {
        assert_eq!(
            broken(&outcome, id),
            (owned(&["n = 0"]), Vec::new(), None, STAYS.to_owned())
        );
    }
}

#[test]
fn a_run_may_stop_where_it_could_go_on_when_nothing_there_is_fair() {
    let (sketch, number) = one_way_out();
    let model = with(
        sketch,
        vec![
            reaches("unfair", is(&number, 1), nothing_fair()),
            reaches("neverFair", is(&number, 1), only(&[&[1]])),
            reaches("upFair", is(&number, 1), only(&[&[0]])),
            reaches("stepFair", is(&number, 1), with_the_step(&[])),
        ],
    );
    let outcome = searched(&model);
    for id in ["unfair", "neverFair"] {
        assert_eq!(
            broken(&outcome, id),
            (owned(&["n = 0"]), Vec::new(), None, STOPS.to_owned())
        );
    }
    holds(&outcome, "upFair");
    holds(&outcome, "stepFair");
}

#[test]
fn the_model_fairness_is_kept_for_a_rule_without_its_own() {
    let (sketch, number) = one_way_out();
    let mut model = with(
        sketch,
        vec![reaches("unfair", is(&number, 1), nothing_fair())],
    );
    model.runs.eventually.push(Eventually {
        fair: None,
        ..reaches("modelFair", is(&number, 1), nothing_fair())
    });
    let outcome = searched(&model);
    holds(&outcome, "modelFair");
    assert_eq!(broken(&outcome, "unfair").3, STOPS);
}

#[test]
fn a_loop_of_fair_actions_needs_each_one_s_turn() {
    let (sketch, number) = swing(|number| below(number, 2));
    let model = with(
        sketch,
        vec![
            reaches(
                "swingFair",
                is(&number, 2),
                only(&[&[ACTION_A], &[ACTION_B]]),
            ),
            reaches("outFair", is(&number, 2), only(&[&[OUT]])),
            reaches(
                "allFair",
                is(&number, 2),
                only(&[&[ACTION_A], &[ACTION_B], &[OUT]]),
            ),
            reaches("eitherFair", is(&number, 2), only(&[&[OUT, ACTION_A]])),
            reaches("stepFair", is(&number, 2), with_the_step(&[])),
        ],
    );
    let outcome = searched(&model);
    let looped = (
        owned(&["n = 0"]),
        owned(&["a  n: 0 -> 1", "b  n: 1 -> 0"]),
        Some(0),
        "steps 1 to 2 can repeat forever".to_owned(),
    );
    for id in ["swingFair", "eitherFair", "stepFair"] {
        assert_eq!(broken(&outcome, id), looped, "{id}");
    }
    holds(&outcome, "outFair");
    holds(&outcome, "allFair");
}

#[test]
fn a_fair_action_that_is_not_always_possible_can_be_put_off() {
    let (sketch, number) = swing(|number| is(number, 1));
    let model = with(
        sketch,
        vec![
            reaches("outFair", is(&number, 2), only(&[&[OUT]])),
            reaches("outAndAFair", is(&number, 2), only(&[&[OUT], &[ACTION_A]])),
            reaches("outAndStepFair", is(&number, 2), with_the_step(&[&[OUT]])),
        ],
    );
    let outcome = searched(&model);
    assert_eq!(
        broken(&outcome, "outFair"),
        (owned(&["n = 0"]), Vec::new(), None, STOPS.to_owned())
    );
    let looped = (
        owned(&["n = 0"]),
        owned(&["a  n: 0 -> 1", "b  n: 1 -> 0"]),
        Some(0),
        "steps 1 to 2 can repeat forever".to_owned(),
    );
    assert_eq!(broken(&outcome, "outAndAFair"), looped);
    assert_eq!(broken(&outcome, "outAndStepFair"), looped);
}
