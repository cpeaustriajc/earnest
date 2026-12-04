//! The actions of one model often fold the same list over the same input, each under its own
//! input slot. Prepared together with `Code::across`, such a fold is worked out once for each
//! state and each value of the inputs it reads, and every action that reads it with that value
//! reads the answer back. Each answer is the one the reference walk gives.

use earnest_ir::{Code, Expr, Fault, Frame, Math, Op, Order, Shelf, eval};
use earnest_value::Value;
use std::time::Instant;

const FIRST_INPUT: usize = 0;
const SECOND_INPUT: usize = 1;
const THIRD_INPUT: usize = 2;
const TOTAL: usize = 3;
const STEP: usize = 4;
const SLOTS: usize = 5;
const LONG_LIST: i64 = 400;
const LOOPS_BEFORE_A_DEADLINE_IS_READ: i64 = 1024;
const ONE_FOLD_OF_EACH_KIND_FITS_AND_FOUR_DO_NOT: () = assert!(
    2 * LONG_LIST < LOOPS_BEFORE_A_DEADLINE_IS_READ
        && 4 * LONG_LIST > LOOPS_BEFORE_A_DEADLINE_IS_READ,
    "one fold of each kind fits before the deadline is read, four do not"
);

fn int(number: i64) -> Expr {
    Expr::Const(Value::Int(number))
}

fn apply(op: Op, arguments: Vec<Expr>) -> Expr {
    Expr::Apply(op, arguments)
}

fn math(math: Math, left: Expr, right: Expr) -> Expr {
    apply(Op::Math(math), vec![left, right])
}

fn scaled_total(input: usize) -> Expr {
    Expr::Fold {
        shelf: Shelf::Seq,
        source: Box::new(Expr::Field(0)),
        start: Box::new(int(0)),
        total: TOTAL,
        item: STEP,
        body: Box::new(math(
            Math::Add,
            Expr::Local(TOTAL),
            math(Math::Multiply, Expr::Local(STEP), Expr::Local(input)),
        )),
    }
}

fn plain_total() -> Expr {
    Expr::Fold {
        shelf: Shelf::Seq,
        source: Box::new(Expr::Field(0)),
        start: Box::new(int(0)),
        total: TOTAL,
        item: STEP,
        body: Box::new(math(Math::Add, Expr::Local(TOTAL), Expr::Local(STEP))),
    }
}

fn list(last: i64) -> Value {
    Value::seq((1..=last).map(Value::Int).collect())
}

struct Actions {
    groups: Vec<(Vec<Expr>, Vec<usize>)>,
}

fn three_actions() -> Actions {
    let first = vec![
        math(Math::Add, scaled_total(FIRST_INPUT), int(1)),
        math(Math::Add, plain_total(), Expr::Local(FIRST_INPUT)),
    ];
    let second = vec![math(Math::Multiply, scaled_total(SECOND_INPUT), int(2))];
    let third = vec![
        math(
            Math::Subtract,
            scaled_total(THIRD_INPUT),
            Expr::Local(SECOND_INPUT),
        ),
        plain_total(),
    ];
    Actions {
        groups: vec![
            (first, vec![FIRST_INPUT]),
            (second, vec![SECOND_INPUT]),
            (third, vec![THIRD_INPUT, SECOND_INPUT]),
        ],
    }
}

#[derive(Debug, PartialEq)]
struct Answers(Vec<Result<Value, Fault>>);

fn reference(actions: &Actions, state: &[Value], inputs: &[(usize, i64)]) -> Answers {
    let mut frame = Frame::new(state, SLOTS);
    for (slot, number) in inputs {
        frame.put(*slot, Value::Int(*number));
    }
    Answers(
        actions
            .groups
            .iter()
            .flat_map(|(exprs, _)| exprs.iter())
            .map(|expr| eval(expr, &mut frame))
            .collect(),
    )
}

fn prepared(codes: &[Vec<Code>], frame: &mut Frame<'_>, inputs: &[(usize, i64)]) -> Answers {
    let mut found = Vec::new();
    for (group, (slot, number)) in codes.iter().zip(inputs.iter().cycle()) {
        frame.put(*slot, Value::Int(*number));
        found.extend(group.iter().map(|code| code.eval(frame)));
    }
    Answers(found)
}

#[test]
fn a_fold_over_an_input_read_by_several_actions_gives_the_walk_s_answer_for_each_value() {
    let actions = three_actions();
    let codes = Code::across(actions.groups.clone());
    let state = [list(5)];
    let mut frame = Frame::new(&state, SLOTS);
    for inputs in [
        [(FIRST_INPUT, 2), (SECOND_INPUT, 2), (THIRD_INPUT, 2)],
        [(FIRST_INPUT, 2), (SECOND_INPUT, 3), (THIRD_INPUT, 2)],
        [(FIRST_INPUT, 3), (SECOND_INPUT, 2), (THIRD_INPUT, 3)],
        [(FIRST_INPUT, 3), (SECOND_INPUT, 3), (THIRD_INPUT, 2)],
    ] {
        assert_eq!(
            prepared(&codes, &mut frame, &inputs),
            reference(&actions, &state, &inputs),
            "the inputs {inputs:?}"
        );
    }
}

#[test]
fn an_answer_kept_for_one_state_is_not_read_back_in_the_next() {
    let actions = three_actions();
    let codes = Code::across(actions.groups.clone());
    let inputs = [(FIRST_INPUT, 2), (SECOND_INPUT, 2), (THIRD_INPUT, 2)];
    let first = [list(5)];
    let mut frame = Frame::new(&first, SLOTS);
    assert_eq!(
        prepared(&codes, &mut frame, &inputs),
        reference(&actions, &first, &inputs)
    );
    let spare = frame.into_spare();
    let second = [list(7)];
    let mut frame = Frame::reusing(&second, SLOTS, spare);
    assert_eq!(
        prepared(&codes, &mut frame, &inputs),
        reference(&actions, &second, &inputs)
    );
}

#[test]
fn actions_that_read_one_fold_with_one_value_fold_the_list_once() {
    let actions = three_actions();
    let codes = Code::across(actions.groups);
    let state = [list(LONG_LIST)];
    let inputs = [(FIRST_INPUT, 2), (SECOND_INPUT, 2), (THIRD_INPUT, 2)];
    let free = prepared(&codes, &mut Frame::new(&state, SLOTS), &inputs);
    assert!(
        free.0.iter().all(Result::is_ok),
        "every update has a value: {free:?}"
    );
    let () = ONE_FOLD_OF_EACH_KIND_FITS_AND_FOUR_DO_NOT;
    let mut late = Frame::new(&state, SLOTS).until(Some(Instant::now()));
    assert_eq!(
        prepared(&codes, &mut late, &inputs),
        free,
        "the scaled and the plain total are each worked out once for the three actions"
    );
}

fn two_scaled_totals() -> Actions {
    Actions {
        groups: vec![
            (vec![scaled_total(FIRST_INPUT)], vec![FIRST_INPUT]),
            (vec![scaled_total(SECOND_INPUT)], vec![SECOND_INPUT]),
        ],
    }
}

const SUM_TO_FIVE: i64 = 15;

#[test]
fn an_action_read_right_after_another_with_no_input_put_between_reads_its_own_input() {
    let codes = Code::across(two_scaled_totals().groups);
    let state = [list(5)];
    let mut frame = Frame::new(&state, SLOTS);
    frame.put(FIRST_INPUT, Value::Int(2));
    frame.put(SECOND_INPUT, Value::Int(3));
    let found: Vec<Result<Value, Fault>> = codes
        .iter()
        .rev()
        .flatten()
        .map(|code| code.eval(&mut frame))
        .collect();
    assert_eq!(
        found,
        vec![
            Ok(Value::Int(3 * SUM_TO_FIVE)),
            Ok(Value::Int(2 * SUM_TO_FIVE))
        ],
        "the first action scales by its own input, not by the input the second action read"
    );
}

const MORE_VALUES_THAN_ARE_KEPT: i64 = 20;

#[test]
fn a_part_read_with_more_values_than_are_kept_gives_the_walk_s_answer_for_each() {
    let actions = two_scaled_totals();
    let codes = Code::across(actions.groups.clone());
    let state = [list(5)];
    let mut frame = Frame::new(&state, SLOTS);
    for round in 0..2 {
        for number in 0..MORE_VALUES_THAN_ARE_KEPT {
            let inputs = [(FIRST_INPUT, number), (SECOND_INPUT, number)];
            assert_eq!(
                prepared(&codes, &mut frame, &inputs),
                reference(&actions, &state, &inputs),
                "the value {number} in round {round}"
            );
        }
    }
}

#[test]
fn a_part_that_faults_for_one_value_faults_for_every_action_that_reads_it_so() {
    let actions = two_scaled_totals();
    let codes = Code::across(actions.groups.clone());
    let state = [Value::seq(vec![Value::Int(1), Value::Null])];
    let mut frame = Frame::new(&state, SLOTS);
    let inputs = [(FIRST_INPUT, 2), (SECOND_INPUT, 2)];
    let found = prepared(&codes, &mut frame, &inputs);
    assert_eq!(found, reference(&actions, &state, &inputs));
    assert!(
        found.0.iter().all(Result::is_err),
        "both actions read the fault: {found:?}"
    );
}

fn squared_total() -> Expr {
    Expr::Fold {
        shelf: Shelf::Seq,
        source: Box::new(Expr::Field(0)),
        start: Box::new(int(0)),
        total: TOTAL,
        item: STEP,
        body: Box::new(math(
            Math::Add,
            Expr::Local(TOTAL),
            math(Math::Multiply, Expr::Local(STEP), Expr::Local(STEP)),
        )),
    }
}

fn twice(total: &Expr) -> Actions {
    Actions {
        groups: vec![
            (vec![total.clone()], Vec::new()),
            (vec![total.clone()], Vec::new()),
        ],
    }
}

#[test]
fn codes_prepared_in_two_calls_and_read_in_one_frame_keep_their_own_answers() {
    let plain = twice(&plain_total());
    let squared = twice(&squared_total());
    let first = Code::across(plain.groups.clone());
    let second = Code::across(squared.groups.clone());
    let state = [list(5)];
    let mut frame = Frame::new(&state, SLOTS);
    let mut each = |codes: &[Vec<Code>]| {
        Answers(
            codes
                .iter()
                .flatten()
                .map(|code| code.eval(&mut frame))
                .collect(),
        )
    };
    assert_eq!(each(&first), reference(&plain, &state, &[]));
    assert_eq!(
        each(&second),
        reference(&squared, &state, &[]),
        "the sum of squares is not the plain sum the first codes kept under the same slot"
    );
}

#[test]
fn a_part_read_again_after_another_code_binds_its_input_slot_reads_the_slot_anew() {
    let rebound = Expr::Bind {
        slot: FIRST_INPUT,
        value: Box::new(int(7)),
        body: Box::new(int(0)),
    };
    let actions = Actions {
        groups: vec![
            (
                vec![
                    scaled_total(FIRST_INPUT),
                    rebound,
                    scaled_total(FIRST_INPUT),
                ],
                vec![FIRST_INPUT],
            ),
            (vec![scaled_total(SECOND_INPUT)], vec![SECOND_INPUT]),
        ],
    };
    let codes = Code::across(actions.groups);
    let state = [list(5)];
    let inputs = [(FIRST_INPUT, 2), (SECOND_INPUT, 2)];
    assert_eq!(
        prepared(&codes, &mut Frame::new(&state, SLOTS), &inputs),
        Answers(vec![
            Ok(Value::Int(2 * SUM_TO_FIVE)),
            Ok(Value::Int(0)),
            Ok(Value::Int(7 * SUM_TO_FIVE)),
            Ok(Value::Int(2 * SUM_TO_FIVE)),
        ]),
        "the last update of the first action reads the 7 its middle update bound"
    );
}

#[test]
fn a_part_that_reads_one_input_of_its_action_is_worked_out_once_for_each_value_of_that_input() {
    let actions = Actions {
        groups: vec![(
            vec![
                math(
                    Math::Add,
                    scaled_total(FIRST_INPUT),
                    Expr::Local(SECOND_INPUT),
                ),
                math(
                    Math::Subtract,
                    scaled_total(FIRST_INPUT),
                    Expr::Local(SECOND_INPUT),
                ),
            ],
            vec![FIRST_INPUT, SECOND_INPUT],
        )],
    };
    let codes = Code::across(actions.groups.clone());
    let state = [list(LONG_LIST)];
    let each_second_value = |frame: &mut Frame<'_>| -> Vec<Result<Value, Fault>> {
        frame.put(FIRST_INPUT, Value::Int(2));
        (0..3)
            .flat_map(|second| {
                frame.put(SECOND_INPUT, Value::Int(second));
                codes[0]
                    .iter()
                    .map(|code| code.eval(frame))
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let free = each_second_value(&mut Frame::new(&state, SLOTS));
    let mut walked = Frame::new(&state, SLOTS);
    walked.put(FIRST_INPUT, Value::Int(2));
    let expected: Vec<Result<Value, Fault>> = (0..3)
        .flat_map(|second| {
            walked.put(SECOND_INPUT, Value::Int(second));
            actions.groups[0]
                .0
                .iter()
                .map(|expr| eval(expr, &mut walked))
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(free, expected);
    let () = ONE_FOLD_OF_EACH_KIND_FITS_AND_FOUR_DO_NOT;
    let mut late = Frame::new(&state, SLOTS).until(Some(Instant::now()));
    assert_eq!(
        each_second_value(&mut late),
        free,
        "the total is folded once for the three values of the input it does not read"
    );
}

#[test]
fn a_part_that_reads_every_input_of_its_only_action_gives_the_walk_s_answer_for_each_value() {
    let actions = Actions {
        groups: vec![
            (
                vec![
                    scaled_total(FIRST_INPUT),
                    math(Math::Add, scaled_total(FIRST_INPUT), int(1)),
                ],
                vec![FIRST_INPUT],
            ),
            (vec![squared_total()], vec![SECOND_INPUT]),
        ],
    };
    let codes = Code::across(actions.groups.clone());
    let state = [list(5)];
    let mut frame = Frame::new(&state, SLOTS);
    for round in 0..2 {
        for number in 0..MORE_VALUES_THAN_ARE_KEPT {
            let inputs = [(FIRST_INPUT, number), (SECOND_INPUT, number)];
            assert_eq!(
                prepared(&codes, &mut frame, &inputs),
                reference(&actions, &state, &inputs),
                "the value {number} in round {round}"
            );
        }
    }
}

fn guard_prefix() -> Expr {
    Expr::And(
        Box::new(apply(
            Op::Order(Order::GreaterOrEqual),
            vec![Expr::Local(SECOND_INPUT), int(0)],
        )),
        Box::new(apply(
            Op::Order(Order::Greater),
            vec![scaled_total(FIRST_INPUT), int(0)],
        )),
    )
}

fn branch(own_test: Op) -> Expr {
    Expr::And(
        Box::new(guard_prefix()),
        Box::new(apply(own_test, vec![Expr::Local(FIRST_INPUT), int(2)])),
    )
}

const BRANCH_INPUTS: [usize; 2] = [FIRST_INPUT, SECOND_INPUT];
const VALUES_OF_THE_INPUT_THE_FOLD_DOES_NOT_READ: i64 = 3;

fn each_value_of_the_input_the_fold_does_not_read(
    groups: &[(Vec<Expr>, Vec<usize>)],
    deadline: Option<Instant>,
) -> Vec<Result<Value, Fault>> {
    let codes = Code::across(groups.to_vec());
    let state = [list(LONG_LIST)];
    let mut frame = Frame::new(&state, SLOTS).until(deadline);
    frame.put(FIRST_INPUT, Value::Int(2));
    (0..VALUES_OF_THE_INPUT_THE_FOLD_DOES_NOT_READ)
        .flat_map(|second| {
            frame.put(SECOND_INPUT, Value::Int(second));
            codes
                .iter()
                .flatten()
                .map(|code| code.eval(&mut frame))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn walked(groups: &[(Vec<Expr>, Vec<usize>)]) -> Vec<Result<Value, Fault>> {
    let state = [list(LONG_LIST)];
    let mut frame = Frame::new(&state, SLOTS);
    frame.put(FIRST_INPUT, Value::Int(2));
    (0..VALUES_OF_THE_INPUT_THE_FOLD_DOES_NOT_READ)
        .flat_map(|second| {
            frame.put(SECOND_INPUT, Value::Int(second));
            groups
                .iter()
                .flat_map(|(exprs, _)| exprs.iter())
                .map(|expr| eval(expr, &mut frame))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn a_guard_prefix_two_branches_share_folds_once_for_every_value_of_an_input_its_fold_does_not_read()
{
    let groups = vec![
        (vec![branch(Op::Equal)], BRANCH_INPUTS.to_vec()),
        (vec![branch(Op::Differ)], BRANCH_INPUTS.to_vec()),
    ];
    let free = each_value_of_the_input_the_fold_does_not_read(&groups, None);
    assert_eq!(free, walked(&groups));
    let () = ONE_FOLD_OF_EACH_KIND_FITS_AND_FOUR_DO_NOT;
    assert_eq!(
        each_value_of_the_input_the_fold_does_not_read(&groups, Some(Instant::now())),
        free,
        "the prefix, which reads both inputs, is not held: the fold in it is held alone and \
         read back for each value of the second input"
    );
}

#[test]
fn a_part_one_branch_reads_twice_folds_once_for_every_value_of_an_input_its_fold_does_not_read() {
    let groups = vec![
        (
            vec![branch(Op::Equal), guard_prefix()],
            BRANCH_INPUTS.to_vec(),
        ),
        (vec![branch(Op::Differ)], BRANCH_INPUTS.to_vec()),
    ];
    let free = each_value_of_the_input_the_fold_does_not_read(&groups, None);
    assert_eq!(free, walked(&groups));
    let () = ONE_FOLD_OF_EACH_KIND_FITS_AND_FOUR_DO_NOT;
    assert_eq!(
        each_value_of_the_input_the_fold_does_not_read(&groups, Some(Instant::now())),
        free,
        "the prefix is held in both branches, and the fold in it is still held on its own"
    );
}

fn sum_of_folds(input: usize) -> Expr {
    math(Math::Add, scaled_total(input), squared_total())
}

#[test]
fn a_sum_of_folds_that_several_actions_read_with_every_input_folds_each_list_once_for_each_value() {
    let actions = Actions {
        groups: vec![
            (
                vec![math(Math::Add, sum_of_folds(FIRST_INPUT), int(1))],
                vec![FIRST_INPUT],
            ),
            (
                vec![math(Math::Multiply, sum_of_folds(SECOND_INPUT), int(2))],
                vec![SECOND_INPUT],
            ),
            (vec![sum_of_folds(THIRD_INPUT)], vec![THIRD_INPUT]),
        ],
    };
    let codes = Code::across(actions.groups.clone());
    let inputs = [(FIRST_INPUT, 2), (SECOND_INPUT, 2), (THIRD_INPUT, 2)];
    let small = [list(5)];
    assert_eq!(
        prepared(&codes, &mut Frame::new(&small, SLOTS), &inputs),
        reference(&actions, &small, &inputs)
    );
    let state = [list(LONG_LIST)];
    let free = prepared(&codes, &mut Frame::new(&state, SLOTS), &inputs);
    let () = ONE_FOLD_OF_EACH_KIND_FITS_AND_FOUR_DO_NOT;
    let mut late = Frame::new(&state, SLOTS).until(Some(Instant::now()));
    assert_eq!(
        prepared(&codes, &mut late, &inputs),
        free,
        "the sum is worked out once for the three actions"
    );
}
