//! A search hands one frame's buffers to the next state's frame and puts each action's inputs
//! in their slots before its codes run. Codes prepared together with `Code::across` give, in
//! each state, each answer, each fault and the note of a number beyond 32 bits that the
//! reference walk gives in that state, also where a part repeats from an earlier state.

use earnest_ir::{Code, Expression, Fault, Frame, Math, Operator, Shelf, Spare, eval};
use earnest_value::Value;

const FIRST_INPUT: usize = 0;
const SECOND_INPUT: usize = 1;
const TOTAL: usize = 2;
const STEP: usize = 3;
const NAMED: usize = 4;
const SLOTS: usize = 5;
const LEFT: usize = 0;
const RIGHT: usize = 1;
const NUMBER: usize = 2;
const MORE_STATES_THAN_ARE_KEPT: i64 = 20_000;
const BEYOND_32_BITS: i64 = 1 << 33;

fn int(number: i64) -> Expression {
    Expression::Const(Value::Int(number))
}

fn math(math: Math, left: Expression, right: Expression) -> Expression {
    Expression::Apply(Operator::Math(math), vec![left, right])
}

fn fold_of(source: Expression, scale: Expression) -> Expression {
    Expression::Fold {
        shelf: Shelf::Sequence,
        source: Box::new(source),
        start: Box::new(int(0)),
        total: TOTAL,
        item: STEP,
        body: Box::new(math(
            Math::Add,
            Expression::Local(TOTAL),
            math(Math::Multiply, Expression::Local(STEP), scale),
        )),
    }
}

fn list(items: &[i64]) -> Value {
    Value::sequence(items.iter().copied().map(Value::Int).collect())
}

fn groups() -> Vec<(Vec<Expression>, Vec<usize>)> {
    let read_through_a_name = Expression::Bind {
        slot: NAMED,
        value: Box::new(Expression::Field(RIGHT)),
        body: Box::new(fold_of(Expression::Local(NAMED), Expression::Field(NUMBER))),
    };
    vec![
        (
            vec![
                math(
                    Math::Add,
                    fold_of(Expression::Field(LEFT), Expression::Local(FIRST_INPUT)),
                    int(1),
                ),
                fold_of(Expression::Field(LEFT), Expression::Field(NUMBER)),
                read_through_a_name.clone(),
            ],
            vec![FIRST_INPUT],
        ),
        (
            vec![
                math(
                    Math::Subtract,
                    fold_of(Expression::Field(LEFT), Expression::Local(SECOND_INPUT)),
                    Expression::Field(NUMBER),
                ),
                read_through_a_name,
                fold_of(Expression::Field(RIGHT), Expression::Local(SECOND_INPUT)),
            ],
            vec![SECOND_INPUT],
        ),
    ]
}

#[derive(Debug, PartialEq)]
struct Seen {
    answers: Vec<Result<Value, Fault>>,
    beyond_32_bits: bool,
}

fn reference(groups: &[(Vec<Expression>, Vec<usize>)], state: &[Value], inputs: &[i64]) -> Seen {
    let mut frame = Frame::new(state, SLOTS);
    let mut answers = Vec::new();
    for ((expressions, slots), number) in groups.iter().zip(inputs) {
        for slot in slots {
            frame.put(*slot, Value::Int(*number));
        }
        answers.extend(
            expressions
                .iter()
                .map(|expression| eval(expression, &mut frame)),
        );
    }
    Seen {
        answers,
        beyond_32_bits: frame.computed_beyond_32_bits(),
    }
}

fn prepared(
    codes: &[Vec<Code>],
    groups: &[(Vec<Expression>, Vec<usize>)],
    state: &[Value],
    inputs: &[i64],
    spare: Spare,
) -> (Seen, Spare) {
    let mut frame = Frame::reusing(state, SLOTS, spare);
    let mut answers = Vec::new();
    for ((group, (_, slots)), number) in codes.iter().zip(groups).zip(inputs) {
        for slot in slots {
            frame.put(*slot, Value::Int(*number));
        }
        answers.extend(group.iter().map(|code| code.eval(&mut frame)));
    }
    let seen = Seen {
        answers,
        beyond_32_bits: frame.computed_beyond_32_bits(),
    };
    (seen, frame.into_spare())
}

fn each_state_alike(states: &[(Vec<Value>, [i64; 2])]) {
    let groups = groups();
    let codes = Code::across(groups.clone());
    let mut spare = Spare::default();
    for (at, (state, inputs)) in states.iter().enumerate() {
        let (seen, after) = prepared(&codes, &groups, state, inputs, spare);
        spare = after;
        assert_eq!(
            seen,
            reference(&groups, state, inputs),
            "state {at}: {state:?} with the inputs {inputs:?}"
        );
    }
}

#[test]
fn a_part_read_again_in_a_later_state_gives_the_walk_s_answer_when_another_field_changed() {
    let left = list(&[1, 2, 3]);
    let right = list(&[4, 5]);
    each_state_alike(&[
        (vec![left.clone(), right.clone(), Value::Int(2)], [2, 3]),
        (vec![left.clone(), right.clone(), Value::Int(7)], [2, 3]),
        (vec![left.clone(), list(&[6]), Value::Int(7)], [2, 3]),
        (vec![left.clone(), right.clone(), Value::Int(2)], [3, 2]),
        (vec![left, right, Value::Int(2)], [2, 3]),
    ]);
}

#[test]
fn a_field_read_only_through_a_name_bound_in_the_part_is_part_of_what_it_was_worked_out_for() {
    let left = list(&[1, 2, 3]);
    each_state_alike(&[
        (vec![left.clone(), list(&[4, 5]), Value::Int(2)], [2, 2]),
        (vec![left.clone(), list(&[9, 9, 9]), Value::Int(2)], [2, 2]),
        (vec![left, list(&[4, 5]), Value::Int(2)], [2, 2]),
    ]);
}

#[test]
fn equal_lists_built_apart_in_each_state_give_the_walk_s_answers() {
    let states: Vec<(Vec<Value>, [i64; 2])> = (0..6)
        .map(|round| {
            (
                vec![list(&[1, 2, 3]), list(&[4, 5]), Value::Int(round % 2)],
                [round % 3, 2],
            )
        })
        .collect();
    each_state_alike(&states);
}

#[test]
fn more_states_than_are_kept_each_give_the_walk_s_answers() {
    let left = list(&[1, 2, 3]);
    let right = list(&[4, 5]);
    let states: Vec<(Vec<Value>, [i64; 2])> = (0..MORE_STATES_THAN_ARE_KEPT)
        .map(|number| {
            (
                vec![left.clone(), right.clone(), Value::Int(number % 97)],
                [number, number % 5],
            )
        })
        .collect();
    each_state_alike(&states);
}

#[test]
fn an_answer_read_back_from_an_earlier_state_notes_a_number_beyond_32_bits_again() {
    let left = list(&[1, 2, 3]);
    let right = list(&[4, 5]);
    each_state_alike(&[
        (
            vec![left.clone(), right.clone(), Value::Int(0)],
            [BEYOND_32_BITS, 1],
        ),
        (
            vec![left.clone(), right.clone(), Value::Int(1)],
            [BEYOND_32_BITS, 1],
        ),
        (vec![left, right, Value::Int(1)], [1, 1]),
    ]);
}

#[test]
fn a_part_that_faulted_in_one_state_faults_again_in_the_next() {
    let broken = Value::sequence(vec![Value::Int(1), Value::Null]);
    let right = list(&[4, 5]);
    each_state_alike(&[
        (vec![broken.clone(), right.clone(), Value::Int(2)], [2, 2]),
        (vec![broken.clone(), right.clone(), Value::Int(2)], [2, 2]),
        (vec![list(&[1, 2]), right.clone(), Value::Int(2)], [2, 2]),
        (vec![broken, right, Value::Int(2)], [2, 2]),
    ]);
}

#[test]
fn codes_prepared_in_two_calls_keep_their_own_answers_through_one_spare() {
    let doubled = vec![(
        vec![fold_of(Expression::Field(LEFT), int(2))],
        vec![FIRST_INPUT],
    )];
    let tripled = vec![(
        vec![fold_of(Expression::Field(LEFT), int(3))],
        vec![FIRST_INPUT],
    )];
    let first = Code::across(doubled.clone());
    let second = Code::across(tripled.clone());
    let state = vec![list(&[1, 2, 3]), list(&[4]), Value::Int(0)];
    let mut spare = Spare::default();
    for round in 0..3 {
        for (codes, groups) in [(&first, &doubled), (&second, &tripled)] {
            let (seen, after) = prepared(codes, groups, &state, &[1], spare);
            spare = after;
            assert_eq!(seen, reference(groups, &state, &[1]), "round {round}");
        }
    }
}

#[test]
fn an_update_that_read_a_part_another_update_worked_out_notes_its_number_beyond_32_bits_later() {
    let total = fold_of(Expression::Field(LEFT), int(1));
    let when_asked = Expression::Choose(
        Box::new(Expression::Apply(
            Operator::Equal,
            vec![Expression::Field(NUMBER), int(1)],
        )),
        Box::new(math(Math::Multiply, total.clone(), int(2))),
        Box::new(int(0)),
    );
    let groups = vec![(
        vec![
            when_asked,
            math(Math::Add, total, int(1)),
            Expression::Field(RIGHT),
        ],
        vec![FIRST_INPUT],
    )];
    let codes = Code::across(groups.clone());
    let big = list(&[BEYOND_32_BITS]);
    let mut spare = Spare::default();
    for (at, number) in [1, 0, 0].into_iter().enumerate() {
        let state = [big.clone(), list(&[4]), Value::Int(number)];
        let (seen, after) = prepared(&codes, &groups, &state, &[1], spare);
        spare = after;
        assert_eq!(seen, reference(&groups, &state, &[1]), "state {at}");
    }
}

#[test]
fn an_update_that_reads_its_input_reads_it_anew_where_another_action_binds_that_slot() {
    let groups = vec![
        (
            vec![
                Expression::Bind {
                    slot: FIRST_INPUT,
                    value: Box::new(int(7)),
                    body: Box::new(int(0)),
                },
                Expression::Field(RIGHT),
            ],
            vec![FIRST_INPUT],
        ),
        (
            vec![
                fold_of(Expression::Field(LEFT), Expression::Local(FIRST_INPUT)),
                Expression::Field(NUMBER),
            ],
            vec![FIRST_INPUT],
        ),
    ];
    let codes = Code::across(groups.clone());
    let left = list(&[1, 2, 3]);
    let mut spare = Spare::default();
    for (at, number) in [2, 5, 2, 7].into_iter().enumerate() {
        let state = [left.clone(), list(&[4]), Value::Int(0)];
        let inputs = [1, number];
        let (seen, after) = prepared(&codes, &groups, &state, &inputs, spare);
        spare = after;
        assert_eq!(seen, reference(&groups, &state, &inputs), "state {at}");
    }
}

#[test]
fn a_part_that_reads_a_name_bound_around_it_is_worked_out_again_when_the_name_changes() {
    let twice = math(
        Math::Add,
        fold_of(Expression::Field(LEFT), Expression::Local(NAMED)),
        fold_of(Expression::Field(LEFT), Expression::Local(NAMED)),
    );
    let groups = vec![(
        vec![
            Expression::Bind {
                slot: NAMED,
                value: Box::new(Expression::Field(NUMBER)),
                body: Box::new(twice),
            },
            Expression::Field(RIGHT),
        ],
        vec![FIRST_INPUT],
    )];
    let codes = Code::across(groups.clone());
    let left = list(&[1, 2, 3]);
    let mut spare = Spare::default();
    for (at, number) in [2, 5, 2, 7].into_iter().enumerate() {
        let state = [left.clone(), list(&[4]), Value::Int(number)];
        let (seen, after) = prepared(&codes, &groups, &state, &[1], spare);
        spare = after;
        assert_eq!(seen, reference(&groups, &state, &[1]), "state {at}");
    }
}

#[test]
fn an_update_that_binds_a_slot_a_later_code_reads_unbound_binds_it_in_each_state() {
    let binds_the_input = Expression::Bind {
        slot: FIRST_INPUT,
        value: Box::new(Expression::Field(NUMBER)),
        body: Box::new(fold_of(
            Expression::Field(LEFT),
            Expression::Local(FIRST_INPUT),
        )),
    };
    let reads_the_input = math(
        Math::Add,
        Expression::Local(FIRST_INPUT),
        Expression::Field(RIGHT),
    );
    let groups = vec![(vec![binds_the_input, reads_the_input], vec![FIRST_INPUT])];
    let codes = Code::across(groups.clone());
    let left = list(&[1, 2, 3]);
    let mut spare = Spare::default();
    for (at, number) in [100, 200, 300, 400].into_iter().enumerate() {
        let state = [
            left.clone(),
            Value::Int(at.try_into().expect("a few states")),
            Value::Int(5),
        ];
        let (seen, after) = prepared(&codes, &groups, &state, &[number], spare);
        spare = after;
        assert_eq!(seen, reference(&groups, &state, &[number]), "state {at}");
    }
}

#[test]
fn a_name_two_codes_bind_alike_that_another_action_puts_as_its_input_is_worked_out_in_each_state() {
    let named = |body: Expression| Expression::Bind {
        slot: NAMED,
        value: Box::new(fold_of(Expression::Field(LEFT), int(1))),
        body: Box::new(body),
    };
    let groups = vec![
        (
            vec![
                named(math(
                    Math::Add,
                    Expression::Local(NAMED),
                    Expression::Local(FIRST_INPUT),
                )),
                named(math(Math::Multiply, Expression::Local(NAMED), int(2))),
            ],
            vec![FIRST_INPUT],
        ),
        (
            vec![math(
                Math::Add,
                Expression::Local(NAMED),
                Expression::Field(NUMBER),
            )],
            vec![NAMED],
        ),
    ];
    let codes = Code::across(groups.clone());
    let mut spare = Spare::default();
    for round in 0..6 {
        let state = [list(&[1, 2, round % 2]), list(&[4]), Value::Int(round)];
        let inputs = [round % 2 + 1, (round % 2 + 1) * 10];
        let (seen, after) = prepared(&codes, &groups, &state, &inputs, spare);
        spare = after;
        assert_eq!(seen, reference(&groups, &state, &inputs), "state {round}");
    }
}
