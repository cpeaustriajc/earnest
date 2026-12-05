use crate::build::{Sketch, apply, below, both, int, is, is_not, not, plus, steps, texts, yes};
use earnest_check::{
    FieldStorage, FindingKind, Limits, Outcome, Status, Verdict, explore, packing,
};
use earnest_ir::{Code, Expression, MapOperator, Math, Model, Operator, Order, Pick, SetOperator};
use earnest_value::{Domain, Value};
use std::collections::{BTreeMap, BTreeSet};

const WHO: usize = 0;
const BY: usize = 1;
const GROWN_TO: i64 = 40;

fn set_of(numbers: &[i64]) -> Value {
    Value::set(
        numbers
            .iter()
            .copied()
            .map(Value::Int)
            .collect::<BTreeSet<_>>(),
    )
}

fn set_operator(operator: SetOperator, set: &Expression, item: Expression) -> Expression {
    Expression::Apply(Operator::Set(operator), vec![set.clone(), item])
}

fn picked(mut model: Model, picks: &[(usize, usize, Expression)]) -> Model {
    for (action, input, from) in picks {
        model.actions[*action].inputs[*input].values.clear();
        model.actions[*action].inputs[*input].domain = Domain::Any;
        model.runs.picks.push(Pick {
            script: None,
            action: *action,
            input: *input,
            from: Code::new(from.clone()),
        });
    }
    model
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stops {
    Anywhere,
    OnlyAtAnEnd,
}

fn serving(stops: Stops) -> Model {
    let mut sketch = Sketch::new();
    let pending = sketch.field("pending", Domain::Any, vec![set_of(&[1, 2, 3])]);
    sketch.action_with(
        "serve",
        &[("who", Vec::new())],
        yes(),
        &[(
            &pending,
            set_operator(SetOperator::Delete, &pending, Expression::Local(WHO)),
        )],
    );
    sketch.rule(
        "twoIsNotServedFirst",
        apply(
            Operator::Differ,
            &pending,
            Expression::Const(set_of(&[1, 3])),
        ),
    );
    if stops == Stops::Anywhere {
        sketch.end("anywhere", yes());
    }
    let model = sketch.model();
    picked(model, &[(0, WHO, pending)])
}

fn grows(jobs: usize, max_states: usize) -> Outcome {
    let mut sketch = Sketch::new();
    let seen = sketch.field("seen", Domain::Any, vec![set_of(&[0])]);
    let last = sketch.field("last", Domain::Any, vec![Value::Int(0)]);
    let next = apply(Operator::Math(Math::Add), &Expression::Local(WHO), int(1));
    sketch.action_with(
        "extend",
        &[("x", Vec::new())],
        apply(
            Operator::Order(Order::Less),
            &Expression::Local(WHO),
            int(GROWN_TO - 1),
        ),
        &[
            (&seen, set_operator(SetOperator::Add, &seen, next)),
            (&last, Expression::Local(WHO)),
        ],
    );
    sketch.rule(
        "belowForty",
        apply(
            Operator::Order(Order::Less),
            &Expression::Apply(Operator::Set(SetOperator::Size), vec![seen.clone()]),
            int(GROWN_TO),
        ),
    );
    sketch.end("anywhere", yes());
    let model = picked(sketch.model(), &[(0, WHO, seen)]);
    explore(
        &model,
        &Limits {
            jobs,
            max_states,
            ..Limits::default()
        },
    )
}

#[test]
fn every_item_of_a_set_read_from_the_state_is_tried_in_every_state() {
    let outcome = explore(&serving(Stops::Anywhere), &Limits::default());
    assert_eq!(
        outcome.states, 8,
        "every subset of {{1, 2, 3}} is left pending"
    );
    assert!(outcome.findings.is_empty(), "{:?}", outcome.findings);
}

#[test]
fn a_path_prints_the_item_picked_not_its_position() {
    let outcome = explore(&serving(Stops::Anywhere), &Limits::default());
    let rule = &outcome.rules[0];
    assert_eq!(rule.verdict, Verdict::Broken);
    let path = rule.path.as_ref().expect("a path to {1, 3}");
    assert_eq!(texts(&path.start), ["pending = {1, 2, 3}"]);
    assert_eq!(
        steps(path),
        ["serve  who = 2  pending: {1, 2, 3} -> {1, 3}"]
    );
    assert_eq!(path.steps[0].input[0].value.json, serde_json::json!(2));
}

#[test]
fn an_empty_set_leaves_the_action_unable_to_happen() {
    let outcome = explore(&serving(Stops::OnlyAtAnEnd), &Limits::default());
    assert_eq!(outcome.states, 8);
    let stuck = outcome
        .findings
        .iter()
        .find(|finding| finding.kind == FindingKind::Stuck)
        .expect("nothing is pending at the end, and no end marks it");
    assert_eq!(
        stuck.path.steps.last().map(|step| texts(&step.state)),
        Some(vec!["pending = {}".to_owned()])
    );
}

#[test]
fn a_set_may_read_an_earlier_input_of_the_same_action() {
    let mut sketch = Sketch::new();
    let total = sketch.field("total", Domain::Any, vec![Value::Int(0)]);
    let limit = sketch.field("limit", Domain::Any, vec![Value::Int(2)]);
    sketch.action_with(
        "add",
        &[("who", Vec::new()), ("by", Vec::new())],
        apply(Operator::Order(Order::Less), &total, int(100)),
        &[(
            &total,
            apply(
                Operator::Math(Math::Add),
                &apply(
                    Operator::Math(Math::Multiply),
                    &Expression::Local(WHO),
                    int(10),
                ),
                Expression::Local(BY),
            ),
        )],
    );
    sketch.end("anywhere", yes());
    let up_to_limit = Expression::Apply(Operator::Interval, vec![int(1), limit]);
    let up_to_who = Expression::Apply(Operator::Interval, vec![int(0), Expression::Local(WHO)]);
    let model = picked(sketch.model(), &[(0, WHO, up_to_limit), (0, BY, up_to_who)]);
    let outcome = explore(&model, &Limits::default());
    assert_eq!(
        outcome.states, 6,
        "the start, then 10 and 11 for who = 1, 20, 21 and 22 for who = 2"
    );
}

#[test]
fn a_set_that_grows_to_forty_items_is_searched_alike_by_one_worker_and_by_four() {
    let one = grows(1, Limits::default().max_states);
    let four = grows(4, Limits::default().max_states);
    assert_eq!(
        one.states, 781,
        "1 + (1 + 2 + ... + 39): seen = {{0..k}}, last below k"
    );
    assert_eq!(four.states, one.states);
    assert_eq!(one.rules[0].verdict, Verdict::Broken);
    assert_eq!(four.rules[0].verdict, Verdict::Broken);
    let path = one.rules[0].path.as_ref().expect("a path to forty items");
    assert_eq!(path.steps.len(), 39, "each step adds the next number");
    assert_eq!(
        four.rules[0].path.as_ref().map(steps),
        Some(steps(path)),
        "the same path with four workers"
    );
}

#[test]
fn the_state_limit_met_while_an_action_tries_its_items_leaves_the_search_unfinished() {
    let outcome = grows(1, 50);
    assert_ne!(outcome.status, Status::Pass);
    assert_eq!(outcome.status, Status::Unfinished, "{:?}", outcome.rules);
    assert_eq!(outcome.reason.as_deref(), Some("state limit of 50"));
}

#[test]
fn a_set_that_is_not_a_set_is_a_fault_of_the_action() {
    let mut sketch = Sketch::new();
    let number = sketch.field("n", Domain::Any, vec![Value::Int(0)]);
    sketch.action_with(
        "go",
        &[("who", Vec::new())],
        yes(),
        &[(&number, Expression::Local(WHO))],
    );
    sketch.end("anywhere", yes());
    let model = picked(sketch.model(), &[(0, WHO, number)]);
    let outcome = explore(&model, &Limits::default());
    assert_eq!(outcome.status, Status::Fail);
    let fault = outcome
        .findings
        .iter()
        .find(|finding| finding.kind == FindingKind::Fault)
        .expect("a number has no items to pick");
    assert!(fault.message.contains("go"), "{}", fault.message);
}

fn served_by_witness(who: i64) -> Outcome {
    let mut model = serving(Stops::Anywhere);
    model.runs.witnesses.push(earnest_ir::Witness {
        id: "serveFirst".to_owned(),
        says: "serve one".to_owned(),
        line: 1,
        setup: None,
        steps: vec![earnest_ir::Played {
            action: 0,
            input: vec![Value::Int(who)],
        }],
        expect: Code::new(yes()),
        slots: 0,
    });
    explore(&model, &Limits::default())
}

#[test]
fn a_witness_takes_a_picked_input_only_when_the_set_holds_its_value() {
    let pending = served_by_witness(2);
    let held = pending
        .rules
        .iter()
        .find(|rule| rule.id == "serveFirst")
        .expect("the witness is played");
    assert_eq!(held.verdict, Verdict::Holds, "2 is pending at the start");
    let absent = served_by_witness(7);
    let broken = absent
        .rules
        .iter()
        .find(|rule| rule.id == "serveFirst")
        .expect("the witness is played");
    assert_eq!(broken.verdict, Verdict::Broken, "7 is never pending");
    assert_eq!(
        broken.reason.as_deref(),
        Some("step 1, `serve`, can't happen here")
    );
}

const PADDING_THAT_IS_REMEMBERED: usize = 5_000;

const STATES_TAKEN: usize = 96;

fn taking(padding: usize, jobs: usize, max_states: usize) -> Outcome {
    let mut sketch = Sketch::new();
    let pending = sketch.field("pending", Domain::Any, vec![set_of(&[1, 2, 3])]);
    let cap = sketch.field("cap", Domain::Any, vec![Value::Int(0)]);
    let clock = sketch.field("clock", Domain::Any, vec![Value::Int(0)]);
    let padded = Expression::Apply(
        Operator::Set(SetOperator::Size),
        vec![Expression::SetOf(vec![pending.clone(); padding])],
    );
    sketch.action_with(
        "take",
        &[("who", Vec::new())],
        Expression::And(
            Box::new(apply(
                Operator::Differ,
                &Expression::Local(WHO),
                cap.clone(),
            )),
            Box::new(apply(Operator::Equal, &padded, int(1))),
        ),
        &[(
            &pending,
            set_operator(SetOperator::Delete, &pending, Expression::Local(WHO)),
        )],
    );
    sketch.action("raise", below(&cap, 2), &[(&cap, plus(&cap, 1))]);
    let untouched = apply(
        Operator::Equal,
        &pending,
        Expression::Const(set_of(&[1, 2, 3])),
    );
    sketch.action(
        "tick",
        both(below(&clock, 3), untouched),
        &[(&clock, plus(&clock, 1))],
    );
    sketch.rule(
        "somethingIsLeftOnceTheCapIsTwo",
        not(&both(
            apply(Operator::Equal, &pending, Expression::Const(set_of(&[]))),
            is(&cap, 2),
        )),
    );
    sketch.end("anywhere", yes());
    let model = picked(sketch.model(), &[(0, WHO, pending)]);
    explore(
        &model,
        &Limits {
            jobs,
            max_states,
            ..Limits::default()
        },
    )
}

#[test]
fn a_large_picked_action_remembered_from_state_to_state_offers_what_it_offers_tried_anew() {
    for jobs in [1, 3] {
        let anew = taking(1, jobs, Limits::default().max_states);
        let remembered = taking(
            PADDING_THAT_IS_REMEMBERED,
            jobs,
            Limits::default().max_states,
        );
        assert_eq!(
            anew.states, STATES_TAKEN,
            "each clock from 0 to 3 before the first take, then every subset at each cap from 0 to 2"
        );
        assert_eq!(remembered.states, anew.states, "with {jobs} workers");
        assert_eq!(remembered.rules[0].verdict, Verdict::Broken);
        assert_eq!(
            remembered.rules[0].path.as_ref().map(steps),
            anew.rules[0].path.as_ref().map(steps),
            "the same path with {jobs} workers"
        );
    }
}

#[test]
fn a_large_picked_action_remembered_from_state_to_state_stops_where_it_stops_tried_anew() {
    for jobs in [1, 3] {
        for max_states in 1..=STATES_TAKEN {
            let anew = taking(1, jobs, max_states);
            let remembered = taking(PADDING_THAT_IS_REMEMBERED, jobs, max_states);
            let at = format!("{max_states} states at most with {jobs} workers");
            assert_eq!(remembered.states, anew.states, "{at}");
            assert_eq!(remembered.status, anew.status, "{at}");
            assert_eq!(remembered.reason, anew.reason, "{at}");
            assert_eq!(remembered.rules[0].verdict, anew.rules[0].verdict, "{at}");
        }
    }
}

const WIDE_KEYS: i64 = 10;

const FAR_KEY: i64 = WIDE_KEYS - 1;

const WIDE_BITS: u32 = 90;

#[derive(Clone, Copy, Debug)]
enum Wide {
    Read,
    Written,
    ReadAndWritten,
}

fn wide_map(far: i64) -> Value {
    Value::map(
        (0..WIDE_KEYS)
            .map(|key| {
                let value = match key {
                    0 => 200,
                    FAR_KEY => far,
                    _ => 0,
                };
                (Value::Int(key), Value::Int(value))
            })
            .collect::<BTreeMap<_, _>>(),
    )
}

fn far_of(wide: &Expression) -> Expression {
    apply(Operator::Map(MapOperator::Get), wide, int(FAR_KEY))
}

fn with_far(wide: Expression, value: Expression) -> Expression {
    Expression::Apply(
        Operator::Map(MapOperator::Set),
        vec![wide, int(FAR_KEY), value],
    )
}

fn padded_by(padding: usize, read: &Expression) -> Expression {
    apply(
        Operator::Equal,
        &Expression::Apply(
            Operator::Set(SetOperator::Size),
            vec![Expression::SetOf(vec![read.clone(); padding])],
        ),
        int(1),
    )
}

fn over_a_wide_field(wide: Wide, padding: usize) -> Model {
    let mut sketch = Sketch::new();
    let count = sketch.number("count", 0, 3, &[0]);
    let map = sketch.field(
        "wide",
        Domain::Map(
            Box::new(Domain::Int {
                low: 0,
                high: WIDE_KEYS - 1,
            }),
            Box::new(Domain::Int { low: 0, high: 255 }),
        ),
        vec![wide_map(0)],
    );
    let far = far_of(&map);
    match wide {
        Wide::Read => {
            sketch.action_with(
                "take",
                &[("who", Vec::new())],
                both(is(&far, 2), padded_by(padding, &count)),
                &[(&count, Expression::Local(WHO))],
            );
            sketch.action(
                "bump",
                below(&far, 3),
                &[(&map, with_far(map.clone(), plus(&far, 1)))],
            );
            sketch.rule("neverTaken", is(&count, 0));
        }
        Wide::Written => {
            let other = sketch.number("other", 0, 1, &[0]);
            sketch.action_with(
                "place",
                &[("who", Vec::new())],
                both(is(&count, 0), padded_by(padding, &count)),
                &[
                    (
                        &map,
                        with_far(Expression::Const(wide_map(0)), Expression::Local(WHO)),
                    ),
                    (&count, int(1)),
                ],
            );
            sketch.action("flip", below(&other, 1), &[(&other, plus(&other, 1))]);
            sketch.rule("placedIsThree", not(&both(is(&count, 1), is_not(&far, 3))));
        }
        Wide::ReadAndWritten => {
            sketch.action_with(
                "grow",
                &[("who", Vec::new())],
                both(below(&far, 3), padded_by(padding, &count)),
                &[(
                    &map,
                    with_far(
                        map.clone(),
                        apply(Operator::Math(Math::Add), &far, Expression::Local(WHO)),
                    ),
                )],
            );
            sketch.rule("neverThree", is_not(&far, 3));
        }
    }
    sketch.end("anywhere", yes());
    let picks = match wide {
        Wide::Written => Expression::Const(set_of(&[3])),
        Wide::Read | Wide::ReadAndWritten => Expression::Const(set_of(&[1])),
    };
    picked(sketch.model(), &[(0, WHO, picks)])
}

fn remembered_as_tried_anew(wide: Wide, states: usize, verdict: Verdict) {
    let remembered = over_a_wide_field(wide, PADDING_THAT_IS_REMEMBERED);
    let field = &packing(&remembered).fields[1];
    assert_eq!(
        (&field.storage, field.bits),
        (&FieldStorage::Flat, WIDE_BITS),
        "a flat field wider than a word"
    );
    let anew = over_a_wide_field(wide, 1);
    for jobs in [1, 3] {
        let limited = |max_states: usize| Limits {
            jobs,
            max_states,
            ..Limits::default()
        };
        let tried = explore(&anew, &limited(Limits::default().max_states));
        assert_eq!(tried.states, states, "{wide:?} with {jobs} workers");
        assert_eq!(
            tried.rules[0].verdict, verdict,
            "{wide:?} with {jobs} workers"
        );
        assert_eq!(
            explore(&remembered, &limited(Limits::default().max_states)),
            tried,
            "{wide:?} with {jobs} workers"
        );
        for max_states in 1..=states {
            assert_eq!(
                explore(&remembered, &limited(max_states)),
                explore(&anew, &limited(max_states)),
                "{wide:?}, {max_states} states at most with {jobs} workers"
            );
        }
    }
}

#[test]
fn a_large_picked_action_that_reads_a_field_wider_than_a_word_offers_what_it_offers_tried_anew() {
    remembered_as_tried_anew(Wide::Read, 6, Verdict::Broken);
}

#[test]
fn a_large_picked_action_that_writes_a_field_wider_than_a_word_offers_what_it_offers_tried_anew() {
    remembered_as_tried_anew(Wide::Written, 4, Verdict::Holds);
}

#[test]
fn a_large_picked_action_that_reads_and_writes_a_field_wider_than_a_word_offers_what_it_offers_tried_anew()
 {
    remembered_as_tried_anew(Wide::ReadAndWritten, 4, Verdict::Broken);
}
