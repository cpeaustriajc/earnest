//! Reading a spec with the modules it names, and resolving its names as SANY resolves them.
//! Each refusal and each acceptance below is what SANY of TLC 1.8.0 says of the same text.

use std::collections::HashMap;
use std::fmt::Write;

use earnest_tla_syntax::{Problem, Specification, read, standard_module};

fn module(name: &str, body: &str) -> String {
    format!("---- MODULE {name} ----\n{body}\n====\n")
}

fn read_with(body: &str, others: &[(&str, &str)]) -> Result<Specification, Problem> {
    let texts: HashMap<String, String> = others
        .iter()
        .map(|(name, body)| ((*name).to_owned(), module(name, body)))
        .collect();
    let load = |name: &str| texts.get(name).cloned();
    read(&module("Main", body), &load)
}

fn accepted(body: &str, others: &[(&str, &str)]) -> Specification {
    read_with(body, others).unwrap_or_else(|problem| panic!("{problem}\n{body}"))
}

fn refused(body: &str, others: &[(&str, &str)]) -> Problem {
    match read_with(body, others) {
        Ok(_) => panic!("the spec is read, SANY refuses it:\n{body}"),
        Err(problem) => problem,
    }
}

const PLUS_ONE: (&str, &str) = ("PlusOne", "EXTENDS Naturals\nF(x) == x + 1");
const PLUS_FIVE: (&str, &str) = ("PlusFive", "EXTENDS Naturals\nF(x) == x + 5");
const TWO_PARAMETERS: (&str, &str) = ("TwoParameters", "F(x, y) == x");
const VARIABLE_F: (&str, &str) = ("VariableF", "VARIABLE F");
const THEOREM_F: (&str, &str) = ("TheoremF", "THEOREM F == TRUE");
const OTHER_THEOREM_F: (&str, &str) = ("OtherTheoremF", "THEOREM F == FALSE");

#[test]
fn the_standard_modules_come_with_the_crate() {
    let specification = accepted("EXTENDS Naturals, Sequences, TLC\nG == Len(<<1>>) + 1", &[]);
    let names: Vec<&str> = specification
        .modules
        .iter()
        .map(|module| module.name.text.as_str())
        .collect();
    assert!(names.contains(&"Naturals"), "{names:?}");
    assert!(names.contains(&"Sequences"), "{names:?}");
    assert!(standard_module("FiniteSets").is_some());
    assert!(standard_module("Nowhere").is_none());
}

#[test]
fn a_module_that_cannot_be_found_is_refused() {
    let problem = refused("EXTENDS Nowhere", &[]);
    assert!(problem.message.contains("Nowhere"), "{problem}");
}

#[test]
fn a_name_never_defined_is_refused() {
    let problem = refused("G == H", &[]);
    assert_eq!(problem.message, "`H` is not defined");
    assert_eq!((problem.line, problem.column), (2, 6));
    refused("G == 1 + 1", &[]);
}

#[test]
fn an_operator_called_with_the_wrong_number_of_arguments_is_refused() {
    refused("F(x) == x\nG == F(1, 2)", &[]);
    refused("F(x) == x\nG == F", &[]);
    accepted("F(x) == x\nG == F(1)", &[]);
}

#[test]
fn an_operator_argument_takes_a_name_of_the_right_arity() {
    accepted("Apply(op(_), x) == op(x)\nF(x) == x\nG == Apply(F, 1)", &[]);
    accepted("Apply(op(_), x) == op(x)\nG == Apply(LAMBDA y : y, 1)", &[]);
    refused(
        "Apply(op(_), x) == op(x)\nF(x, y) == x\nG == Apply(F, 1)",
        &[],
    );
}

#[test]
fn a_name_written_twice_in_one_module_is_refused() {
    refused("G == 3\nG == 3", &[]);
    refused("CONSTANT X\nX == 1", &[]);
    refused("F == TRUE\nTHEOREM F == TRUE", &[]);
    refused("THEOREM F == TRUE\nF == TRUE", &[]);
    refused("G(x) == \\A x \\in {} : TRUE", &[]);
}

#[test]
fn a_theorem_named_again_is_kept_as_the_first() {
    accepted("THEOREM F == TRUE\nTHEOREM F == TRUE", &[]);
    accepted("THEOREM F == TRUE\nASSUME F == TRUE", &[]);
    accepted("EXTENDS TheoremF\nTHEOREM F == FALSE", &[THEOREM_F]);
}

#[test]
fn two_extended_modules_may_define_the_same_name() {
    accepted(
        "EXTENDS PlusOne, PlusFive\nG == F(1)",
        &[PLUS_ONE, PLUS_FIVE],
    );
    accepted(
        "EXTENDS PlusOne, TwoParameters",
        &[PLUS_ONE, TWO_PARAMETERS],
    );
    accepted(
        "EXTENDS TheoremF, OtherTheoremF",
        &[THEOREM_F, OTHER_THEOREM_F],
    );
}

#[test]
fn an_extended_definition_and_declaration_of_one_name_are_refused() {
    refused("EXTENDS PlusOne, VariableF", &[PLUS_ONE, VARIABLE_F]);
    refused("EXTENDS VariableF, PlusOne", &[PLUS_ONE, VARIABLE_F]);
    refused("EXTENDS PlusOne, TheoremF", &[PLUS_ONE, THEOREM_F]);
}

#[test]
fn an_instance_may_bring_a_definition_already_written_with_its_arity() {
    accepted(
        "EXTENDS Naturals\nF(x) == x + 9\nINSTANCE PlusOne\nG == F(1)",
        &[PLUS_ONE],
    );
    accepted(
        "INSTANCE PlusOne\nINSTANCE PlusFive",
        &[PLUS_ONE, PLUS_FIVE],
    );
    accepted(
        "INSTANCE TheoremF\nINSTANCE OtherTheoremF",
        &[THEOREM_F, OTHER_THEOREM_F],
    );
    refused("F(x, y) == x\nINSTANCE PlusOne", &[PLUS_ONE]);
    refused(
        "INSTANCE PlusOne\nINSTANCE TwoParameters",
        &[PLUS_ONE, TWO_PARAMETERS],
    );
    refused("VARIABLE F\nINSTANCE PlusOne", &[PLUS_ONE]);
    refused(
        "INSTANCE PlusOne\nINSTANCE TheoremF",
        &[PLUS_ONE, THEOREM_F],
    );
}

#[test]
fn a_definition_after_an_imported_one_is_refused() {
    refused("INSTANCE PlusOne\nF(x) == x", &[PLUS_ONE]);
    refused("EXTENDS PlusOne\nF(x) == x", &[PLUS_ONE]);
    refused("EXTENDS TheoremF\nF == 1", &[THEOREM_F]);
}

#[test]
fn an_instance_gives_every_constant_and_variable_a_value() {
    let counter = (
        "Counter",
        "CONSTANT Limit\nVARIABLE count\nAtLimit == count = Limit",
    );
    accepted(
        "CONSTANT Limit\nVARIABLE count\nINSTANCE Counter",
        &[counter],
    );
    accepted(
        "VARIABLE n\nC == INSTANCE Counter WITH Limit <- 3, count <- n\nG == C!AtLimit",
        &[counter],
    );
    refused("VARIABLE count\nINSTANCE Counter", &[counter]);
    refused(
        "C == INSTANCE Counter WITH Limit <- 3, count <- 1\nG == C!Missing",
        &[counter],
    );
}

#[test]
fn a_recursive_operator_is_declared_before_it_is_defined() {
    accepted(
        "EXTENDS Naturals\nRECURSIVE Sum(_)\nSum(n) == IF n = 0 THEN 0 ELSE n + Sum(n - 1)",
        &[],
    );
    refused("RECURSIVE Sum(_)\nSum(m, n) == 0", &[]);
}

#[test]
fn the_names_of_an_assume_prove_step_are_seen_only_in_its_proof() {
    accepted(
        "THEOREM TRUE\n<1>1. ASSUME NEW x PROVE x = x\n  <2>1. x = x OBVIOUS\n  <2>2. QED OBVIOUS\n<1>2. QED OBVIOUS",
        &[],
    );
    refused(
        "THEOREM TRUE\n<1>1. ASSUME NEW x PROVE x = x\n  <2>1. QED OBVIOUS\n<1>2. x = x OBVIOUS\n<1>3. QED OBVIOUS",
        &[],
    );
    accepted(
        "THEOREM ASSUME ASSUME NEW x PROVE x = x PROVE \\A x : x = x",
        &[],
    );
}

#[test]
fn a_picked_name_is_seen_after_the_step_and_not_in_its_proof() {
    accepted(
        "THEOREM TRUE\n<1>1. PICK y : y = y\n  OBVIOUS\n<1>2. y = y OBVIOUS\n<1>3. QED OBVIOUS",
        &[],
    );
    refused(
        "THEOREM TRUE\n<1>1. PICK y : y = y\n  <2>1. y = y OBVIOUS\n  <2>2. QED OBVIOUS\n<1>2. QED OBVIOUS",
        &[],
    );
}

#[test]
fn a_theorem_is_named_in_its_proof_and_not_in_its_statement() {
    accepted("THEOREM T == TRUE\n<1>1. T OBVIOUS\n<1>2. QED BY T", &[]);
    refused("THEOREM T == T", &[]);
}

#[test]
fn a_module_that_names_itself_through_others_is_refused() {
    let problem = refused("EXTENDS Loop", &[("Loop", "EXTENDS Main")]);
    assert_eq!(problem.module, "Loop", "{problem}");
}

#[test]
fn field_names_are_unique_within_each_constructor() {
    for body in [
        "Foo == [a |-> 1, b |-> 2, a |-> 1]",
        "Bar == [a : {1}, b : {2}, a : {1}]",
    ] {
        let problem = refused(body, &[]);
        assert!(problem.message.contains("Non-unique fields"));
        assert_eq!(problem.column, 27);
    }
    accepted("Nested == [a |-> [a |-> 1], b |-> [a |-> 2]]", &[]);
}

#[test]
fn hide_distinguishes_facts_from_ordinary_operators() {
    accepted("THEOREM Known == TRUE\nHIDE Known\nUSE TRUE", &[]);
    refused("HIDE TRUE", &[]);
    refused(
        "Predicate == TRUE\nTHEOREM TRUE\n<1>1. HIDE Predicate\n<1>2. QED",
        &[],
    );
}

#[test]
fn suffices_binds_new_names_after_the_subproof() {
    let statement = r"THEOREM TRUE
<1>1. /\ \A x : x = x OBVIOUS
<1>2. SUFFICES ASSUME NEW y, <1>1!1!(y) PROVE TRUE
  <2>1. \A y : TRUE OBVIOUS
  <2>2. QED OBVIOUS
<1>3. y = y OBVIOUS
<1>4. QED OBVIOUS";
    accepted(statement, &[]);
    refused(&statement.replace("!(y)", "!(unknown)"), &[]);
}

#[test]
fn selected_operands_have_their_own_levels_and_share_their_definition() {
    let mut body =
        String::from("VARIABLE x\nPair(a) == <<a,x'>>\nFirst == Pair(1)!1\nSecond == Pair(1)!2\n");
    for value in 0..100 {
        writeln!(body, "ASSUME Pair({value})!1 = {value}").unwrap();
    }
    let specification = accepted(&body, &[]);
    assert_eq!(specification.operator_level("First"), Some(0));
    assert_eq!(specification.operator_level("Second"), Some(2));
    let count = specification
        .root
        .units
        .iter()
        .filter(|unit| matches!(unit, earnest_tla_syntax::Unit::Definition(_)))
        .count();
    assert_eq!(count, 5);
}

#[test]
fn a_nested_declaration_restricts_labels_only_in_its_scope() {
    accepted(
        r"THEOREM T == ASSUME NEW x, ASSUME NEW a \in lab :: {0} PROVE TRUE PROVE top :: TRUE",
        &[],
    );
    for clause in [
        r"NEW v PROVE lab :: TRUE",
        r"NEW u, NEW v \in lab :: {0} PROVE TRUE",
    ] {
        let text = format!("THEOREM T == ASSUME TRUE, ASSUME {clause} PROVE TRUE");
        assert!(
            refused(&text, &[])
                .to_string()
                .contains("Label not allowed"),
            "{text}"
        );
    }
}
