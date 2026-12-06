use crate::build::{bind, body_of, both, choose, either, int, null, one, two, yes};
use crate::operators::{Stage, stage};
use earnest_ir::{Expression, Math, Operator, Order, Shelf, Sweep};
use earnest_tla::Invariants;
use earnest_value::{IntType, Value};

fn asked_first(mut stage: Stage, guard: Expression) -> String {
    stage.sketch.action("act", guard, &[]);
    let module = stage.sketch.written().module;
    body_of(&module, "Action_act")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("the action has a guard line: {module}"))
}

fn present(stage: &Stage) -> Expression {
    one(Operator::Unwrap, &stage.maybe)
}

fn above_zero(value: &Expression) -> Expression {
    two(Operator::Order(Order::Greater), value, int(0))
}

fn halves(value: &Expression) -> Expression {
    two(Operator::Math(Math::Remainder), value, int(2))
}

#[test]
fn a_guard_that_reads_an_optional_first_asks_that_it_is_present() {
    let stage = stage();
    let guard = above_zero(&present(&stage));
    assert_eq!(
        asked_first(stage, guard),
        "IF InRange /\\ (maybe # <<>>) /\\ (maybe[1] > 0)"
    );
}

#[test]
fn a_guard_that_takes_a_remainder_first_asks_that_it_has_one() {
    let stage = stage();
    let guard = two(Operator::Equal, &halves(&stage.number), int(0));
    assert_eq!(
        asked_first(stage, guard),
        "IF InRange /\\ ((n >= 0) /\\ (2 >= 1)) /\\ (Remainder(n, 2) = 0)"
    );
}

#[test]
fn an_operation_asks_for_its_arguments_before_itself() {
    let first = stage();
    let sum = two(Operator::Math(Math::Add), &present(&first), present(&first));
    assert_eq!(
        asked_first(first, above_zero(&sum)),
        "IF InRange /\\ ((maybe # <<>>) /\\ (maybe # <<>>)) /\\ ((maybe[1] + maybe[1]) > 0)"
    );
    let second = stage();
    let guard = two(Operator::Equal, &halves(&present(&second)), int(0));
    assert_eq!(
        asked_first(second, guard),
        "IF InRange /\\ ((maybe # <<>>) /\\ ((maybe[1] >= 0) /\\ (2 >= 1))) /\\ \
         (Remainder(maybe[1], 2) = 0)"
    );
}

#[test]
fn the_second_side_of_an_or_is_asked_about_only_when_the_first_is_false() {
    let stage = stage();
    let guard = either(
        two(Operator::Equal, &stage.maybe, null()),
        above_zero(&present(&stage)),
    );
    assert_eq!(
        asked_first(stage, guard),
        "IF InRange /\\ ((maybe = <<>>) \\/ (maybe # <<>>)) /\\ \
         ((maybe = <<>>) \\/ (maybe[1] > 0))"
    );
}

#[test]
fn the_second_side_of_an_and_is_asked_about_only_when_the_first_is_true() {
    let stage = stage();
    let guard = both(stage.flag.clone(), above_zero(&present(&stage)));
    assert_eq!(
        asked_first(stage, guard),
        "IF InRange /\\ ((~flag) \\/ (maybe # <<>>)) /\\ (flag /\\ (maybe[1] > 0))"
    );
}

#[test]
fn both_sides_are_asked_about_in_order_when_both_can_fault() {
    let stage = stage();
    let guard = both(
        above_zero(&present(&stage)),
        two(Operator::Equal, &halves(&stage.number), int(0)),
    );
    assert_eq!(
        asked_first(stage, guard),
        "IF InRange /\\ ((maybe # <<>>) /\\ ((~(maybe[1] > 0)) \\/ ((n >= 0) /\\ (2 >= 1)))) /\\ \
         ((maybe[1] > 0) /\\ (Remainder(n, 2) = 0))"
    );
}

#[test]
fn only_the_chosen_branch_of_a_choice_is_asked_about() {
    let stage = stage();
    let chosen = choose(stage.flag.clone(), present(&stage), int(0));
    assert_eq!(
        asked_first(stage, above_zero(&chosen)),
        "IF InRange /\\ (IF flag THEN (maybe # <<>>) ELSE TRUE) /\\ \
         ((IF flag THEN maybe[1] ELSE 0) > 0)"
    );
}

#[test]
fn a_choice_with_a_test_that_can_fault_asks_about_the_test_first() {
    let stage = stage();
    let chosen = choose(above_zero(&present(&stage)), int(1), halves(&stage.number));
    assert_eq!(
        asked_first(stage, above_zero(&chosen)),
        "IF InRange /\\ ((maybe # <<>>) /\\ \
         (IF (maybe[1] > 0) THEN TRUE ELSE ((n >= 0) /\\ (2 >= 1)))) /\\ \
         ((IF (maybe[1] > 0) THEN 1 ELSE Remainder(n, 2)) > 0)"
    );
}

#[test]
fn a_bound_value_is_asked_about_even_when_the_body_cannot_fault() {
    let stage = stage();
    let guard = bind(0, present(&stage), above_zero(&Expression::Local(0)));
    assert_eq!(
        asked_first(stage, guard),
        "IF InRange /\\ (maybe # <<>>) /\\ (LET local == maybe[1] IN (local > 0))"
    );
}

#[test]
fn a_body_that_can_fault_is_asked_about_with_the_value_bound() {
    let stage = stage();
    let guard = bind(
        0,
        stage.number.clone(),
        two(Operator::Equal, &halves(&Expression::Local(0)), int(0)),
    );
    assert_eq!(
        asked_first(stage, guard),
        "IF InRange /\\ (LET local == n IN ((local >= 0) /\\ (2 >= 1))) /\\ \
         (LET local == n IN (Remainder(local, 2) = 0))"
    );
}

#[test]
fn a_test_over_a_set_of_numbers_is_asked_about_until_an_item_decides() {
    let stage = stage();
    let divides = two(
        Operator::Equal,
        &two(
            Operator::Math(Math::Remainder),
            &Expression::Local(0),
            stage.number.clone(),
        ),
        int(0),
    );
    let guard = Expression::Sweep {
        sweep: Sweep::Some,
        shelf: Shelf::Set,
        slot: 0,
        source: Box::new(stage.seen.clone()),
        body: Box::new(divides),
    };
    assert_eq!(
        asked_first(stage, guard),
        "IF InRange /\\ (LET Ok(item) == ((item >= 0) /\\ (n >= 1)) IN LET Hit(item_2) == \
         (((item_2 >= 0) /\\ (n >= 1)) /\\ (Remainder(item_2, n) = 0)) IN \\A at \\in seen : \
         Ok(at) \\/ \\E before \\in seen : (before < at) /\\ Hit(before)) /\\ \
         (\\E item \\in seen : (((item >= 0) /\\ (n >= 1)) /\\ (Remainder(item, n) = 0)))"
    );
}

#[test]
fn a_test_over_a_sequence_is_asked_about_in_the_order_of_its_items() {
    let stage = stage();
    let divides = two(
        Operator::Equal,
        &two(
            Operator::Math(Math::Remainder),
            &Expression::Local(0),
            stage.number.clone(),
        ),
        int(0),
    );
    let guard = Expression::Sweep {
        sweep: Sweep::Every,
        shelf: Shelf::Sequence,
        slot: 0,
        source: Box::new(Expression::Const(Value::sequence(vec![
            Value::Int(3),
            Value::Int(1),
        ]))),
        body: Box::new(divides),
    };
    assert_eq!(
        asked_first(stage, guard),
        "IF InRange /\\ (LET Ok(item) == ((item >= 0) /\\ (n >= 1)) IN LET Hit(item_2) == \
         (((item_2 >= 0) /\\ (n >= 1)) /\\ (~(Remainder(item_2, n) = 0))) IN \\A at \\in \
         1..Len(<<3, 1>>) : Ok(<<3, 1>>[at]) \\/ \\E before \\in 1..(at - 1) : \
         Hit(<<3, 1>>[before])) /\\ (\\A item \\in SeqItems(<<3, 1>>) : \
         ((~((item >= 0) /\\ (n >= 1))) \\/ (Remainder(item, n) = 0)))"
    );
}

#[test]
fn the_parts_of_a_built_value_are_asked_about() {
    let mut stage = stage();
    let symbol_x = stage.sketch.symbol("x");
    let record = Expression::Record(vec![(symbol_x, present(&stage))]);
    let read = Expression::Get(Box::new(record), symbol_x);
    let listed = Expression::SequenceOf(vec![read, halves(&stage.number)]);
    let guard = two(Operator::Equal, &listed, Expression::SequenceOf(Vec::new()));
    assert_eq!(
        asked_first(stage, guard),
        "IF InRange /\\ ((maybe # <<>>) /\\ ((n >= 0) /\\ (2 >= 1))) /\\ \
         (<<[x |-> maybe[1]].x, Remainder(n, 2)>> = <<>>)"
    );
}

#[test]
fn an_update_that_can_fault_is_asked_about_after_the_guard() {
    let mut stage = stage();
    let number = stage.number.clone();
    let maybe = stage.maybe.clone();
    let present = present(&stage);
    stage.sketch.action(
        "take",
        above_zero(&number),
        &[
            (&number, present),
            (&maybe, one(Operator::SomeOf, &halves(&number))),
        ],
    );
    let module = stage.sketch.written().module;
    assert_eq!(
        body_of(&module, "Action_take"),
        [
            "IF InRange /\\ (n > 0) /\\ (maybe # <<>>) /\\ ((n >= 0) /\\ (2 >= 1))",
            "THEN /\\ n' = maybe[1]",
            "     /\\ maybe' = <<Remainder(n, 2)>>",
            "     /\\ UNCHANGED <<flag, seen, book, loose, line, gaps>>",
            "ELSE FALSE",
        ]
    );
}

#[test]
fn an_action_that_can_always_happen_still_asks_about_its_update() {
    let mut stage = stage();
    let number = stage.number.clone();
    let present = present(&stage);
    stage.sketch.action("take", yes(), &[(&number, present)]);
    let module = stage.sketch.written().module;
    assert_eq!(
        body_of(&module, "Action_take").first().map(String::as_str),
        Some("IF InRange /\\ (maybe # <<>>)")
    );
}

#[test]
fn an_end_that_cannot_be_read_does_not_stop_the_checker() {
    let mut stage = stage();
    let when = two(Operator::Equal, &present(&stage), int(0));
    stage.sketch.end("drained", when);
    let module = stage.sketch.written().module;
    assert_eq!(
        body_of(&module, "End_drained"),
        ["((~(maybe # <<>>)) \\/ (maybe[1] = 0))"]
    );
}

#[test]
fn a_rule_that_cannot_be_read_is_true_there_and_a_second_invariant_says_where() {
    let mut stage = stage();
    let holds = above_zero(&present(&stage));
    stage.sketch.rule("positive", holds);
    let files = stage.sketch.written();
    assert_eq!(
        body_of(&files.module, "Rule_positive"),
        ["InRange => ((~(maybe # <<>>)) \\/ (maybe[1] > 0))"],
        "the rule is not judged where the optional is absent"
    );
    assert_eq!(
        body_of(&files.module, "Judged_positive"),
        ["InRange => (maybe # <<>>)"],
        "a state where the optional is absent breaks this invariant"
    );
    assert_eq!(
        files.invariants(),
        ["Rule_positive"],
        "the configuration names one invariant for the rule"
    );
    assert_eq!(
        files.config_judging(&files.rules[0]),
        "INIT Init\nNEXT Next\nCHECK_DEADLOCK FALSE\nINVARIANT Rule_positive\n\
         INVARIANT Judged_positive\n",
        "a run that judges the rule checks both"
    );
    assert_eq!(
        files.rules,
        [Invariants {
            rule: "positive".to_owned(),
            holds: "Rule_positive".to_owned(),
            judged: Some("Judged_positive".to_owned()),
        }]
    );
}

#[test]
fn a_rule_that_always_has_a_value_has_no_second_invariant() {
    let mut stage = stage();
    let holds = above_zero(&stage.number);
    stage.sketch.rule("positive", holds);
    stage.sketch.rule("Judged_positive", yes());
    let files = stage.sketch.written();
    assert_eq!(
        body_of(&files.module, "Rule_positive"),
        ["InRange => (n > 0)"]
    );
    assert_eq!(
        files.invariants(),
        ["Rule_positive", "Rule_Judged_positive"],
        "one invariant for each rule"
    );
    assert_eq!(files.rules[0].judged, None, "nothing can fault");
    assert_eq!(
        files.config_judging(&files.rules[0]),
        "INIT Init\nNEXT Next\nCHECK_DEADLOCK FALSE\nINVARIANT Rule_positive\n",
        "a run that judges the rule checks it alone"
    );
}

#[test]
fn the_second_invariant_of_a_rule_gets_a_name_nothing_else_has() {
    let mut stage = stage();
    stage
        .sketch
        .field("Judged_positive", earnest_value::Domain::Bool, Vec::new());
    let holds = above_zero(&present(&stage));
    stage.sketch.rule("positive", holds);
    let files = stage.sketch.written();
    assert_eq!(
        files.rules[0].judged.as_deref(),
        Some("Judged_positive_2"),
        "the field has the plain name"
    );
    assert_eq!(
        body_of(&files.module, "Judged_positive_2"),
        ["InRange => (maybe # <<>>)"]
    );
}

fn one_less(stage: &Stage, value_type: IntType) -> Expression {
    let less = two(Operator::Math(Math::Subtract), &stage.number, int(1));
    two(
        Operator::Order(Order::LessOrEqual),
        &one(Operator::Fit(value_type), &less),
        int(2),
    )
}

#[test]
fn a_number_that_must_fit_a_narrow_integer_type_is_asked_to_be_inside_it() {
    let stage = stage();
    let guard = one_less(&stage, IntType::U8);
    assert_eq!(
        asked_first(stage, guard),
        "IF InRange /\\ ((n - 1) \\in 0..255) /\\ ((n - 1) <= 2)"
    );
    let signed = self::stage();
    let guard = one_less(&signed, IntType::I8);
    assert_eq!(
        asked_first(signed, guard),
        "IF InRange /\\ ((n - 1) \\in (-128)..127) /\\ ((n - 1) <= 2)"
    );
}

#[test]
fn a_type_wider_than_tlc_counts_is_asked_only_for_the_bound_tlc_can_reach() {
    let size = stage();
    let guard = one_less(&size, IntType::Usize);
    assert_eq!(
        asked_first(size, guard),
        "IF InRange /\\ ((n - 1) >= 0) /\\ ((n - 1) <= 2)",
        "a `usize` has no number below zero, and its top is beyond what TLC holds"
    );
    let unsigned = stage();
    let guard = one_less(&unsigned, IntType::U32);
    assert_eq!(
        asked_first(unsigned, guard),
        "IF InRange /\\ ((n - 1) >= 0) /\\ ((n - 1) <= 2)",
        "the top of a `u32` is beyond what TLC holds"
    );
    let wide = stage();
    let guard = one_less(&wide, IntType::I32);
    assert_eq!(
        asked_first(wide, guard),
        "IF InRange /\\ ((n - 1) <= 2)",
        "TLC holds exactly an `i32`, so it stops by itself outside one"
    );
}
