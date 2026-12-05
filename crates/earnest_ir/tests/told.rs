//! An action expanded the way the search expands it, once trying every combination with the
//! reference walk and once skipping values not told apart with the prepared codes, must offer
//! the same successors from the same combinations, note the same first fault and mark the same
//! width. Fixed actions pin each rule by which values the table tells apart, and where a wrong
//! table would make the search skip a value it must try, by the expansion that shows it.

use earnest_ir::{
    Action, Code, Expression, Fault, Frame, Input, Math, Operator, Order, SetOperator, Shelf, Sweep,
};
use earnest_value::{Domain, Symbol, Symbols, Value};
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;

const SLOTS: usize = 5;
const NAMES: usize = 3;
const FIELDS: usize = 3;

fn name(position: usize) -> Symbol {
    let mut symbols = Symbols::default();
    let mut named = symbols.intern("a");
    for text in ["b", "c"].iter().take(position) {
        named = symbols.intern(text);
    }
    named
}

fn any_name() -> impl Strategy<Value = Symbol> {
    (0..NAMES).prop_map(name)
}

fn small() -> impl Strategy<Value = Value> {
    prop_oneof![
        4 => (0..3_i64).prop_map(Value::Int),
        1 => Just(Value::Int(i64::MAX)),
        1 => Just(Value::Int(1 << 31)),
        1 => Just(Value::Null),
        1 => any::<bool>().prop_map(Value::Bool),
    ]
}

fn any_input_value() -> impl Strategy<Value = Value> {
    let leaf = small();
    leaf.prop_recursive(2, 8, 3, |inner| {
        prop_oneof![
            6 => proptest::collection::btree_map(any_name(), inner.clone(), 1..=NAMES)
                .prop_map(|fields| Value::record(fields.into_iter().collect())),
            1 => proptest::collection::btree_set(inner, 0..3).prop_map(Value::set),
        ]
    })
}

#[derive(Clone, Copy, Debug)]
enum Reading {
    Plain,
    Optional,
}

fn any_reading() -> impl Strategy<Value = Reading> {
    prop_oneof![Just(Reading::Plain), Just(Reading::Optional)]
}

fn local_read_as(slot: usize, reading: Reading) -> Expression {
    match reading {
        Reading::Plain => Expression::Local(slot),
        Reading::Optional => Expression::Apply(Operator::SomeOf, vec![Expression::Local(slot)]),
    }
}

#[derive(Clone, Copy, Debug)]
enum Walk<'told> {
    EveryCombination,
    SkippingValuesNotToldApart(&'told [Vec<bool>]),
}

fn any_reading_expression() -> impl Strategy<Value = Expression> {
    let leaf = prop_oneof![
        2 => small().prop_map(Expression::Const),
        2 => (0..FIELDS).prop_map(Expression::Field),
        1 => (0..SLOTS).prop_map(Expression::Local),
        6 => (0..SLOTS, any_reading(), any_name())
            .prop_map(|(slot, reading, name)| Expression::Get(Box::new(local_read_as(slot, reading)), name)),
        2 => (0..SLOTS, any_name(), any_name()).prop_map(|(slot, outer, inner)| Expression::Get(
            Box::new(Expression::Get(Box::new(Expression::Local(slot)), outer)),
            inner
        )),
    ];
    leaf.prop_recursive(4, 28, 3, |inner| {
        let boxed = || inner.clone().prop_map(Box::new);
        let operators = prop_oneof![
            Just(Operator::Math(Math::Add)),
            Just(Operator::Math(Math::Divide)),
            Just(Operator::Math(Math::Multiply)),
            Just(Operator::Order(Order::Less)),
            Just(Operator::Equal),
            Just(Operator::Differ),
            Just(Operator::Not),
            Just(Operator::Unwrap),
            Just(Operator::Set(SetOperator::Has)),
            Just(Operator::Set(SetOperator::Add)),
            Just(Operator::Set(SetOperator::Size)),
        ];
        prop_oneof![
            4 => (operators, proptest::collection::vec(inner.clone(), 1..3))
                .prop_map(|(operator, arguments)| Expression::Apply(operator, arguments)),
            2 => (boxed(), boxed()).prop_map(|(left, right)| Expression::And(left, right)),
            2 => (boxed(), boxed()).prop_map(|(left, right)| Expression::Or(left, right)),
            1 => (boxed(), boxed(), boxed()).prop_map(|(test, yes, no)| Expression::Choose(test, yes, no)),
            3 => (2..SLOTS, 0..SLOTS, any_reading(), boxed()).prop_map(|(slot, source, reading, body)| Expression::Bind {
                slot,
                value: Box::new(local_read_as(source, reading)),
                body,
            }),
            2 => (2..SLOTS, boxed(), boxed())
                .prop_map(|(slot, value, body)| Expression::Bind { slot, value, body }),
            1 => (2..SLOTS, boxed(), boxed()).prop_map(|(slot, source, body)| Expression::Sweep {
                sweep: Sweep::Some,
                shelf: Shelf::Set,
                slot,
                source,
                body,
            }),
            1 => proptest::collection::vec(inner.clone(), 1..3).prop_map(Expression::SetOf),
            1 => proptest::collection::vec((any_name(), inner.clone()), 1..3).prop_map(Expression::Record),
            1 => (boxed(), proptest::collection::vec((any_name(), inner), 1..2))
                .prop_map(|(base, changes)| Expression::With(base, changes)),
        ]
    })
}

fn shared_unit() -> impl Strategy<Value = Vec<Expression>> {
    (
        (2..SLOTS, any_reading_expression()),
        proptest::collection::vec((any_reading_expression(), any::<bool>()), 1..4),
    )
        .prop_map(|((slot, value), parts)| {
            parts
                .into_iter()
                .map(|(body, wrapped)| {
                    if wrapped {
                        Expression::Bind {
                            slot,
                            value: Box::new(value.clone()),
                            body: Box::new(body),
                        }
                    } else {
                        body
                    }
                })
                .collect()
        })
}

fn action_of(values: [Vec<Value>; 2], expressions: Vec<Expression>) -> (Action, Vec<Expression>) {
    let mut codes = Code::together(expressions.clone()).into_iter();
    let guard = codes.next().expect("at least one expression");
    let action = Action {
        id: "act".to_owned(),
        label: "acts".to_owned(),
        line: 1,
        inputs: [0, 1]
            .into_iter()
            .zip(values)
            .enumerate()
            .map(|(position, (slot, values))| Input {
                name: format!("input{position}"),
                slot,
                domain: Domain::OneOf(values.clone()),
                values,
            })
            .collect(),
        guard,
        updates: codes.map(Some).collect(),
        slots: SLOTS,
    };
    (action, expressions)
}

#[derive(Debug, PartialEq)]
enum Faulted {
    Guard(Fault),
    Update(Fault),
}

#[derive(Debug, PartialEq)]
struct Expanded {
    offered: Vec<(usize, Vec<Value>)>,
    first_fault: Option<Faulted>,
    enabled: bool,
    unsure: bool,
    wide: bool,
}

fn digits(action: &Action, combination: usize) -> Vec<usize> {
    let mut rest = combination;
    action
        .inputs
        .iter()
        .map(|input| {
            let count = input.values.len();
            let digit = rest % count;
            rest /= count;
            digit
        })
        .collect()
}

fn expanded(
    action: &Action,
    expressions: &[Expression],
    state: &[Value],
    left_over: &[Value],
    walk: Walk<'_>,
) -> Expanded {
    let mut frame = Frame::new(state, SLOTS);
    for (slot, value) in left_over.iter().enumerate() {
        frame.put(slot, value.clone());
    }
    let mut found = Expanded {
        offered: Vec::new(),
        first_fault: None,
        enabled: false,
        unsure: false,
        wide: false,
    };
    let total: usize = action
        .inputs
        .iter()
        .map(|input| input.values.len())
        .product();
    let codes: Vec<&Code> = std::iter::once(&action.guard)
        .chain(action.updates.iter().flatten())
        .collect();
    let truth_of = |at: usize, frame: &mut Frame<'_>| match walk {
        Walk::EveryCombination => earnest_ir::truth(&expressions[at], frame),
        Walk::SkippingValuesNotToldApart(_) => codes[at].truth(frame),
    };
    let value_of = |at: usize, frame: &mut Frame<'_>| match walk {
        Walk::EveryCombination => earnest_ir::eval(&expressions[at], frame),
        Walk::SkippingValuesNotToldApart(_) => codes[at].eval(frame),
    };
    for combination in 0..total {
        let digits = digits(action, combination);
        if let Walk::SkippingValuesNotToldApart(told) = walk
            && !told.iter().zip(&digits).all(|(apart, digit)| apart[*digit])
        {
            continue;
        }
        for (input, digit) in action.inputs.iter().zip(&digits) {
            frame.put(input.slot, input.values[*digit].clone());
        }
        match truth_of(0, &mut frame) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(fault) => {
                found.first_fault.get_or_insert(Faulted::Guard(fault));
                found.unsure = true;
                continue;
            }
        }
        found.enabled = true;
        let mut updates = Vec::new();
        let mut faulted = None;
        for at in 1..codes.len() {
            match value_of(at, &mut frame) {
                Ok(value) => updates.push(value),
                Err(fault) => {
                    faulted = Some(fault);
                    break;
                }
            }
        }
        match faulted {
            Some(fault) => {
                found.first_fault.get_or_insert(Faulted::Update(fault));
            }
            None => {
                if !found.offered.iter().any(|(_, seen)| *seen == updates) {
                    found.offered.push((combination, updates));
                }
            }
        }
    }
    found.wide = frame.computed_beyond_32_bits();
    found
}

const CASES: u32 = 800;
const LEAST_SHARE_SKIPPING: usize = 10;

#[derive(Debug)]
struct Case {
    action: Action,
    expressions: Vec<Expression>,
    state: Vec<Value>,
    left_over: Vec<Value>,
}

fn any_case() -> impl Strategy<Value = Case> {
    (
        proptest::collection::vec(any_input_value(), 1..6),
        proptest::collection::vec(any_input_value(), 1..4),
        shared_unit(),
        proptest::collection::vec(small(), FIELDS),
        proptest::collection::vec(small(), SLOTS),
    )
        .prop_map(
            |(first_values, second_values, expressions, state, left_over)| {
                let (action, expressions) = action_of([first_values, second_values], expressions);
                Case {
                    action,
                    expressions,
                    state,
                    left_over,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(CASES))]

    #[test]
    fn an_expansion_that_skips_values_not_told_apart_matches_the_walk_of_every_combination(
        case in any_case()
    ) {
        let Case { action, expressions, state, left_over } = case;
        let told = action.told_apart();
        prop_assert_eq!(told.len(), action.inputs.len(), "one answer for each input");
        for (apart, input) in told.iter().zip(&action.inputs) {
            prop_assert_eq!(apart.len(), input.values.len(), "one answer for each value");
            prop_assert!(apart.first().copied().unwrap_or(true), "the first value is always new");
        }
        let reference = expanded(&action, &expressions, &state, &left_over, Walk::EveryCombination);
        let skipping = expanded(
            &action,
            &expressions,
            &state,
            &left_over,
            Walk::SkippingValuesNotToldApart(&told),
        );
        prop_assert_eq!(reference, skipping, "told apart: {:?}", told);
    }
}

#[test]
fn a_fair_share_of_the_generated_actions_skip_a_value() {
    let mut runner = TestRunner::deterministic();
    let strategy = any_case();
    let skipping = (0..CASES)
        .filter(|_| {
            let case = strategy
                .new_tree(&mut runner)
                .expect("a case is generated")
                .current();
            case.action.told_apart().iter().flatten().any(|new| !new)
        })
        .count();
    assert!(
        skipping * 100
            >= usize::try_from(CASES).expect("the cases fit a count") * LEAST_SHARE_SKIPPING,
        "only {skipping} of {CASES} generated actions skip a value"
    );
}

fn record(fields: &[(usize, i64)]) -> Value {
    Value::record(
        fields
            .iter()
            .map(|(position, number)| (name(*position), Value::Int(*number)))
            .collect(),
    )
}

fn number(value: i64) -> Expression {
    Expression::Const(Value::Int(value))
}

fn yes() -> Expression {
    Expression::Const(Value::Bool(true))
}

fn read(slot: usize, field: usize) -> Expression {
    Expression::Get(Box::new(Expression::Local(slot)), name(field))
}

fn equal(left: Expression, right: Expression) -> Expression {
    Expression::Apply(Operator::Equal, vec![left, right])
}

fn bind(slot: usize, value: Expression, body: Expression) -> Expression {
    Expression::Bind {
        slot,
        value: Box::new(value),
        body: Box::new(body),
    }
}

fn some_of(expression: Expression) -> Expression {
    Expression::Apply(Operator::SomeOf, vec![expression])
}

fn lone_value() -> Vec<Value> {
    vec![Value::Int(0)]
}

fn action_over(
    first_values: Vec<Value>,
    expressions: Vec<Expression>,
) -> (Action, Vec<Expression>) {
    action_of([first_values, lone_value()], expressions)
}

fn told_for_first(first_values: Vec<Value>, expressions: Vec<Expression>) -> Vec<Vec<bool>> {
    action_over(first_values, expressions).0.told_apart()
}

fn table(first: &[bool]) -> Vec<Vec<bool>> {
    vec![first.to_vec(), vec![true]]
}

fn expansions_with(
    first_values: Vec<Value>,
    expressions: Vec<Expression>,
    skipping: &[Vec<bool>],
) -> (Expanded, Expanded) {
    let (action, expressions) = action_over(first_values, expressions);
    let state = vec![Value::Int(0); FIELDS];
    let left_over = vec![Value::Null; SLOTS];
    (
        expanded(
            &action,
            &expressions,
            &state,
            &left_over,
            Walk::EveryCombination,
        ),
        expanded(
            &action,
            &expressions,
            &state,
            &left_over,
            Walk::SkippingValuesNotToldApart(skipping),
        ),
    )
}

fn assert_the_table_skips_safely(first_values: Vec<Value>, expressions: Vec<Expression>) {
    let told = told_for_first(first_values.clone(), expressions.clone());
    let (every, skipping) = expansions_with(first_values, expressions, &told);
    assert_eq!(
        every, skipping,
        "skipping by the table sees what every combination sees"
    );
}

fn assert_the_skip_is_seen(
    first_values: Vec<Value>,
    expressions: Vec<Expression>,
    skipping: &[Vec<bool>],
) {
    let (every, skipped) = expansions_with(first_values, expressions, skipping);
    assert_ne!(
        every, skipped,
        "skipping by this table loses what a combination offers"
    );
}

#[test]
fn values_that_agree_on_every_field_read_are_tried_once() {
    let values = vec![
        record(&[(0, 1), (1, 1), (2, 1)]),
        record(&[(0, 1), (1, 2), (2, 1)]),
        record(&[(0, 2), (1, 1), (2, 1)]),
        record(&[(0, 1), (1, 1), (2, 2)]),
    ];
    let guard = equal(read(0, 0), read(0, 1));
    let told = told_for_first(values.clone(), vec![guard.clone()]);
    assert_eq!(told, table(&[true, true, true, false]));
    assert_the_table_skips_safely(values, vec![guard]);
}

#[test]
fn a_field_read_only_by_an_update_still_tells_values_apart() {
    let values = vec![
        record(&[(0, 1), (1, 1)]),
        record(&[(0, 1), (1, 2)]),
        record(&[(0, 1), (1, 1)]),
    ];
    let told = told_for_first(values, vec![yes(), read(0, 1)]);
    assert_eq!(told, table(&[true, true, false]));
}

#[test]
fn reading_the_input_whole_tells_every_value_apart() {
    let values = vec![record(&[(0, 1), (1, 1)]), record(&[(0, 1), (1, 2)])];
    let expressions = vec![
        equal(Expression::Local(0), Expression::Const(values[1].clone())),
        number(7),
    ];
    assert_eq!(
        told_for_first(values.clone(), expressions.clone()),
        table(&[true, true])
    );
    assert_the_table_skips_safely(values.clone(), expressions.clone());
    assert_the_skip_is_seen(values, expressions, &table(&[true, false]));
}

#[test]
fn a_slot_bound_to_the_input_counts_as_the_input_for_a_field_read() {
    let values = vec![
        record(&[(0, 1), (1, 1)]),
        record(&[(0, 2), (1, 1)]),
        record(&[(0, 1), (1, 2)]),
    ];
    let guard = bind(2, Expression::Local(0), equal(read(2, 0), number(1)));
    let told = told_for_first(values.clone(), vec![guard.clone()]);
    assert_eq!(told, table(&[true, true, false]));
    assert_the_table_skips_safely(values, vec![guard]);
}

#[test]
fn a_slot_bound_to_a_slot_bound_to_the_input_counts_as_the_input() {
    let values = vec![
        record(&[(0, 1), (1, 1)]),
        record(&[(0, 2), (1, 1)]),
        record(&[(0, 1), (1, 2)]),
    ];
    let guard = bind(
        3,
        Expression::Local(0),
        bind(2, Expression::Local(3), equal(read(2, 0), number(1))),
    );
    assert_eq!(
        told_for_first(values, vec![guard]),
        table(&[true, true, false])
    );
}

#[test]
fn reading_a_copy_of_the_input_whole_tells_every_value_apart() {
    let values = vec![record(&[(0, 1), (1, 1)]), record(&[(0, 1), (1, 2)])];
    let guard = bind(
        2,
        Expression::Local(0),
        equal(Expression::Local(2), Expression::Const(values[1].clone())),
    );
    assert_eq!(told_for_first(values, vec![guard]), table(&[true, true]));
}

#[test]
fn a_slot_bound_to_a_computed_value_is_no_copy_of_the_input() {
    let values = vec![
        record(&[(0, 1), (1, 1)]),
        record(&[(0, 2), (1, 1)]),
        record(&[(0, 1), (1, 2)]),
    ];
    let guard = bind(2, read(0, 0), equal(Expression::Local(2), number(1)));
    assert_eq!(
        told_for_first(values, vec![guard]),
        table(&[true, true, false])
    );
}

#[test]
fn a_slot_bound_to_the_input_in_one_expression_and_to_a_computed_value_in_another_is_no_copy() {
    let nested = |inner: i64| Value::record(vec![(name(0), record(&[(1, inner)]))]);
    let values = vec![nested(1), nested(2)];
    let expressions = vec![
        bind(2, Expression::Local(0), yes()),
        bind(2, read(0, 0), equal(read(2, 1), number(1))),
    ];
    assert_eq!(
        told_for_first(values.clone(), expressions.clone()),
        table(&[true, true])
    );
    assert_the_table_skips_safely(values.clone(), expressions.clone());
    assert_the_skip_is_seen(values, expressions, &table(&[true, false]));
}

#[test]
fn what_the_value_of_a_computed_binding_reads_still_counts() {
    let values = vec![record(&[(0, 1)]), record(&[(0, 2)])];
    let expressions = vec![
        bind(2, read(0, 0), equal(Expression::Local(2), number(2))),
        number(7),
    ];
    assert_eq!(
        told_for_first(values.clone(), expressions.clone()),
        table(&[true, true])
    );
    assert_the_table_skips_safely(values.clone(), expressions.clone());
    assert_the_skip_is_seen(values, expressions, &table(&[true, false]));
}

#[test]
fn a_slot_read_outside_its_binder_tells_every_value_apart() {
    let values = vec![record(&[(0, 1)]), record(&[(0, 2)]), record(&[(0, 1)])];
    let expressions = vec![
        Expression::Or(
            Box::new(equal(Expression::Local(2), number(99))),
            Box::new(yes()),
        ),
        Expression::Choose(
            Box::new(equal(Expression::Local(2), number(2))),
            Box::new(number(100)),
            Box::new(number(200)),
        ),
        bind(2, read(0, 0), number(0)),
    ];
    assert_eq!(
        told_for_first(values.clone(), expressions.clone()),
        table(&[true, true, true])
    );
    assert_the_table_skips_safely(values.clone(), expressions.clone());
    assert_the_skip_is_seen(values, expressions, &table(&[true, true, false]));
}

#[test]
fn an_input_whose_slot_the_action_binds_again_is_told_apart_in_every_value() {
    let values = vec![record(&[(0, 1)]), record(&[(0, 2)])];
    let guard = bind(0, number(1), yes());
    assert_eq!(told_for_first(values, vec![guard]), table(&[true, true]));
}

#[test]
fn a_field_read_through_an_optional_wrapper_counts_as_a_field_read() {
    let values = vec![
        record(&[(0, 1), (1, 1)]),
        record(&[(0, 2), (1, 1)]),
        record(&[(0, 1), (1, 2)]),
    ];
    let guard = equal(
        Expression::Get(Box::new(some_of(Expression::Local(0))), name(0)),
        number(1),
    );
    assert_eq!(
        told_for_first(values, vec![guard]),
        table(&[true, true, false])
    );
}

#[test]
fn a_binding_of_the_input_through_an_optional_wrapper_is_a_copy() {
    let values = vec![
        record(&[(0, 1), (1, 1)]),
        record(&[(0, 2), (1, 1)]),
        record(&[(0, 1), (1, 2)]),
    ];
    let guard = bind(
        2,
        some_of(Expression::Local(0)),
        equal(read(2, 0), number(1)),
    );
    assert_eq!(
        told_for_first(values, vec![guard]),
        table(&[true, true, false])
    );
}

#[test]
fn values_on_which_a_read_field_faults_the_same_way_count_as_agreeing_on_it() {
    let values = vec![
        Value::Int(1),
        Value::Int(2),
        Value::Null,
        record(&[(0, 1)]),
        record(&[(1, 1)]),
    ];
    let guard = equal(read(0, 0), number(1));
    let told = told_for_first(values.clone(), vec![guard.clone()]);
    assert_eq!(told, table(&[true, false, true, true, false]));
    assert_the_table_skips_safely(values, vec![guard]);
}
