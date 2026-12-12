//! Checking the level of each expression (constant, state, action or temporal), as SANY does.
//! SANY of TLC 1.8.0 reads each accepted case and refuses each refused one.

use earnest_tla_syntax::read;

fn read_module(body: &str) -> Result<(), String> {
    let text = format!("---- MODULE Main ----\n{body}\n====\n");
    let load = |_: &str| None;
    match read(&text, &load) {
        Ok(_) => Ok(()),
        Err(problem) => Err(problem.to_string()),
    }
}

#[test]
fn levels_sany_accepts_are_accepted() {
    let cases = [
        ("prime_state", "VARIABLE x\nG == x' = x"),
        ("enabled_action", "VARIABLE x\nG == ENABLED (x' = x)"),
        ("always_square", "VARIABLE x\nG == [][x' = x]_x"),
        ("eventually_angle", "VARIABLE x\nG == <><<x' = x>>_x"),
        ("assume_constant", "CONSTANT N\nASSUME N = 1"),
        ("parameter_primed", "VARIABLE x\nF(a) == a'\nG == F(x)"),
        (
            "quantifier_temporal_state_range",
            "VARIABLE x\nG == \\E y \\in {x} : [](y = x)",
        ),
        (
            "function_temporal_body",
            "VARIABLE x\nG == [y \\in {1} |-> [](y = x)]",
        ),
        ("record_temporal", "VARIABLE x\nG == [a |-> [](x = 1)]"),
        (
            "if_temporal",
            "VARIABLE x\nG == IF TRUE THEN [](x = 1) ELSE FALSE",
        ),
        ("temporal_exists", "VARIABLE x\nG == \\EE y : [](y = x)"),
        ("except_at", "VARIABLE x\nG == [x EXCEPT ![1] = @']"),
    ];
    for (name, body) in cases {
        if let Err(problem) = read_module(body) {
            panic!("{name}: SANY reads it, earnest refuses it: {problem}");
        }
    }
}

#[test]
fn level_errors_are_refused() {
    let cases = [
        ("prime_primed", "VARIABLE x\nG == (x')'"),
        ("unchanged_action", "VARIABLE x\nG == UNCHANGED (x')"),
        ("enabled_temporal", "VARIABLE x\nG == ENABLED [](x = 1)"),
        ("always_action", "VARIABLE x\nG == [](x' = x)"),
        ("eventually_action", "VARIABLE x\nG == <>(x' = x)"),
        ("leads_to_action", "VARIABLE x\nG == (x' = x) ~> (x = 1)"),
        ("mixed_and", "VARIABLE x\nG == [](x = 1) /\\ x' = x"),
        (
            "mixed_list",
            "VARIABLE x\nG == /\\ [](x = 1)\n     /\\ x' = x",
        ),
        ("temporal_in_set", "VARIABLE x\nG == {[](x = 1)}"),
        ("assume_variable", "VARIABLE x\nASSUME x = 1"),
        (
            "parameter_primed_action",
            "VARIABLE x\nF(a) == a'\nG == F(x')",
        ),
        (
            "weak_fairness_primed_subscript",
            "VARIABLE x\nG == WF_(x')(x' = x)",
        ),
        ("square_primed_subscript", "VARIABLE x\nG == [x' = x]_(x')"),
        (
            "quantifier_temporal_action_range",
            "VARIABLE x\nG == \\E y \\in {x'} : [](y = x)",
        ),
        ("choose_temporal", "VARIABLE x\nG == CHOOSE y : [](y = x)"),
        (
            "recursive_primed",
            "EXTENDS Naturals\nVARIABLE x\nRECURSIVE R(_)\nR(n) == IF n = 0 THEN x' ELSE R(n - 1)'",
        ),
        ("let_primed", "VARIABLE x\nG == LET H(a) == a' IN H(x')"),
    ];
    for (name, body) in cases {
        let problem = read_module(body).expect_err(name);
        assert!(problem.contains("level error"), "{name}: {problem}");
    }
}

const INSTANCED: [(&str, &str); 4] = [
    ("Counter", "VARIABLE count\nNext == count' = count"),
    ("Sets", "CONSTANT S\nDouble == S \\cup S"),
    ("Mixed", "CONSTANT S\nVARIABLE v\nSame == v = S"),
    ("Primes", "CONSTANT C\nNext == C' = C"),
];

fn read_with_instanced(body: &str) -> Result<(), String> {
    let text = format!("---- MODULE Main ----\nEXTENDS Naturals\n{body}\n====\n");
    let load = |name: &str| {
        INSTANCED
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(known, module_body)| format!("---- MODULE {known} ----\n{module_body}\n====\n"))
    };
    match read(&text, &load) {
        Ok(_) => Ok(()),
        Err(problem) => Err(problem.to_string()),
    }
}

#[test]
fn an_instance_value_may_not_exceed_the_level_of_what_it_replaces() {
    let accepted = [
        "VARIABLE x\nC == INSTANCE Counter WITH count <- x + 0",
        "VARIABLE x\nI == INSTANCE Sets WITH S <- {x}\nG == I!Double",
        "I == INSTANCE Primes WITH C <- 1",
    ];
    for body in accepted {
        if let Err(problem) = read_with_instanced(body) {
            panic!("SANY reads it, earnest refuses it: {problem}\n{body}");
        }
    }
    let refused = [
        "VARIABLE x\nC == INSTANCE Counter WITH count <- x'",
        "VARIABLE x\nI == INSTANCE Mixed WITH S <- {x}, v <- x",
        "VARIABLE x\nI == INSTANCE Primes WITH C <- x",
    ];
    for body in refused {
        let problem = read_with_instanced(body).expect_err(body);
        assert!(problem.contains("level error"), "{problem}");
    }
}

#[test]
fn operator_arguments_determine_which_operands_contribute_to_a_level() {
    let text = r"---- MODULE Weighted ----
VARIABLE x
Apply(Op(_), arg) == Op(arg)
Ignore(arg) == TRUE
Identity(arg) == arg
Together(Op(_)) == Op(x' = x) /\ x' = x
Indirect == Apply(ENABLED, x' = x)
Action == Apply(Identity, x' = x)
Constant == Apply(Ignore, x)
Mixed == Together(ENABLED)
====";
    let specification = read(text, &|_| None).expect("higher-order definitions");
    for (name, level) in [
        ("Indirect", 1),
        ("Action", 2),
        ("Constant", 0),
        ("Mixed", 2),
    ] {
        assert_eq!(specification.operator_level(name), Some(level), "{name}");
    }
}

#[test]
fn unweighted_operator_arguments_still_enforce_their_input_limits() {
    for application in [
        "Apply(UNCHANGED, x' = x)",
        "Apply(ENABLED, [](x = x))",
        "Action(UNCHANGED)",
    ] {
        let body = format!(
            "VARIABLE x\nApply(Op(_), arg) == Op(arg)\nAction(Op(_)) == Op(x' = x)\nBad == {application}"
        );
        assert!(
            read_module(&body)
                .expect_err(application)
                .contains("level error")
        );
    }
}

#[test]
fn operator_arguments_retain_the_level_of_their_instance_parameters() {
    let inner = "---- MODULE Inner ----\nCONSTANT k\nPick(a) == k\n====";
    let outer = r"---- MODULE Outer ----
VARIABLE x
M(p) == INSTANCE Inner WITH k <- p
Apply(Op(_), arg) == Op(arg)
PickX == Apply(M(x)!Pick, TRUE)
====";
    let load = |name: &str| (name == "Inner").then(|| inner.to_owned());
    let spec = read(outer, &load).expect("parameterized instance");
    assert_eq!(spec.operator_level("PickX"), Some(1));
    let invalid = outer.replace("PickX ==", "ASSUME");
    assert!(read(&invalid, &load).is_err());
}

#[test]
fn forwarded_and_nested_operators_keep_their_input_constraints() {
    let definitions = "VARIABLE x\nApply(F(_), a) == F(a)\nForward(G(_), b) == Apply(G, b)\nId(t) == t\nNested(F(_), G(_), a) == F(G(a))";
    for expression in [
        "Forward(UNCHANGED, x' = x)",
        "Nested(Id, UNCHANGED, x' = x)",
    ] {
        let body = format!("{definitions}\nBad == {expression}");
        assert!(
            read_module(&body)
                .expect_err(expression)
                .contains("level error")
        );
    }
    let source =
        format!("---- MODULE Main ----\n{definitions}\nGood == Forward(ENABLED, x' = x)\n====");
    assert_eq!(
        read(&source, &|_| None)
            .expect("enabled action")
            .operator_level("Good"),
        Some(1)
    );
}
