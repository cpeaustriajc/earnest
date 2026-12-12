//! Checking the level of each expression (constant, state, action or temporal), as SANY does.
//! Explicit substitution also checks constraints that SANY 1.8.0 misses in WITH expressions.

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

#[test]
fn instance_levels_are_checked_at_the_selected_definition() {
    let inner = r"---- MODULE Inner ----
VARIABLE y
Read == y
Primed == y'
Ignore == TRUE
ReadWith(a) == y
IgnoreWith(a) == a
THEOREM Foo == y'=0
====";
    let root = r"---- MODULE Root ----
VARIABLE x
I(z) == INSTANCE Inner WITH y <- z
Apply(Op(_),arg) == Op(arg)
Test == I(x')!Read
Ignored == I(x')!Ignore
Indirect == Apply(I(x')!ReadWith,0)
Other == Apply(I(x')!IgnoreWith,0)
ASSUME I(x')!Ignore
====";
    let load = |name: &str| (name == "Inner").then(|| inner.to_owned());
    let model = read(root, &load).unwrap();
    for (name, level) in [("Test", 2), ("Ignored", 0), ("Indirect", 2), ("Other", 0)] {
        assert_eq!(model.operator_level(name), Some(level), "{name}");
    }
    for bad in [
        "I(x')!Foo",
        "I({x'})!Primed",
        "LET Via(t) == I(t)!Foo IN Via(x')",
    ] {
        let source = root.replace("I(x')!Read\n", &format!("{bad}\n"));
        assert!(
            read(&source, &load)
                .unwrap_err()
                .to_string()
                .contains("level error"),
            "{bad}"
        );
    }
}

#[test]
fn nested_instance_level_constraints_reach_the_outer_arguments() {
    let inner = "---- MODULE Inner ----\nVARIABLE y\nPrimed == y'\n====";
    let wrapper = "---- MODULE Wrapper ----\nVARIABLE w\nJ == INSTANCE Inner WITH y <- w\n====";
    let root = "---- MODULE Nested ----\nVARIABLE x\nI(z) == INSTANCE Wrapper WITH w <- z\nTest == I(x')!J!Primed\n====";
    let load = |name: &str| match name {
        "Inner" => Some(inner.to_owned()),
        "Wrapper" => Some(wrapper.to_owned()),
        _ => None,
    };
    assert!(
        read(root, &load)
            .unwrap_err()
            .to_string()
            .contains("level error")
    );
    assert_eq!(
        read(&root.replace("I(x')", "I(x)"), &load)
            .unwrap()
            .operator_level("Test"),
        Some(2)
    );
}

#[test]
fn higher_order_instance_arguments_determine_weights_and_input_limits() {
    let inner = "---- MODULE Inner ----\nCONSTANT F(_)\nUse(a) == F(a)\n====";
    let main = r"---- MODULE Main ----
VARIABLE x
M(Op(_)) == INSTANCE Inner WITH F <- Op
Ignore(a) == TRUE
Change(a) == UNCHANGED a
Apply(Op(_),a) == Op(a)
Test == M(Ignore)!Use(x')
Via == Apply(M(Ignore)!Use,x')
Forward(Op(_)) == Apply(M(Op)!Use,x')
Indirect == Forward(Ignore)
Legal == M(Change)!Use(x)
====";
    let load = |name: &str| (name == "Inner").then(|| inner.to_owned());
    let model = read(main, &load).unwrap();
    for (name, level) in [("Test", 0), ("Via", 0), ("Indirect", 0), ("Legal", 2)] {
        assert_eq!(model.operator_level(name), Some(level), "{name}");
    }
    for bad in ["M(Change)!Use(x')", "Apply(M(Change)!Use,x')"] {
        assert!(
            read(&main.replace("M(Change)!Use(x)", bad), &load)
                .unwrap_err()
                .to_string()
                .contains("level error"),
            "{bad}"
        );
    }
}

#[test]
fn substitution_preserves_constraints_even_when_the_result_level_is_fixed() {
    for (declaration, replacement, actual) in
        [("VARIABLE", "ENABLED z", "[]x"), ("CONSTANT", "z'", "x'")]
    {
        let inner = format!("---- MODULE Inner ----\n{declaration} y\nRead == y\n====");
        let load = |name: &str| (name == "Inner").then(|| inner.clone());
        let main = format!(
            "---- MODULE Main ----\nVARIABLE x\nI(z) == INSTANCE Inner WITH y <- {replacement}\nTest == I({actual})!Read\n===="
        );
        let expanded = replacement.replace('z', &format!("({actual})"));
        assert!(read_module(&format!("VARIABLE x\nTest == {expanded}")).is_err());
        assert!(
            read(&main, &load)
                .unwrap_err()
                .to_string()
                .contains("level error"),
            "{main}"
        );
        read(&main.replace(actual, "x"), &load).unwrap();
    }
}

#[test]
fn an_operator_captured_in_a_lambda_keeps_its_constraints() {
    let main = r"---- MODULE Main ----
VARIABLE x
Apply(F(_),a) == F(a)
Ignore(a) == TRUE
Change(a) == UNCHANGED a
Forward(Op(_)) == Apply(LAMBDA b: Op(b), x')
Weighted(Op(_)) == Apply(LAMBDA b: Op(b) /\ b, x')
Swapped(Op(_,_)) == Apply(LAMBDA b: Op(TRUE,b),x')
First(a,b) == a
Second(a,b) == b
Ignored == Forward(Ignore)
Independent == Weighted(Ignore)
Left == Swapped(First)
Right == Swapped(Second)
====";
    let model = read(main, &|_| None).unwrap();
    for (name, level) in [
        ("Ignored", 0),
        ("Independent", 2),
        ("Left", 0),
        ("Right", 2),
    ] {
        assert_eq!(model.operator_level(name), Some(level), "{name}");
    }
    for operator in ["Forward", "Weighted"] {
        let source = main.replace("Forward(Ignore)", &format!("{operator}(Change)"));
        assert!(
            read(&source, &|_| None)
                .unwrap_err()
                .to_string()
                .contains("level error")
        );
    }
}

#[test]
fn a_qualified_operator_forwards_the_instance_parameter_to_a_captured_operator() {
    let inner = "---- MODULE Inner ----\nCONSTANT F(_), k\nUse == F(k)\n====";
    let main = r"---- MODULE Main ----
VARIABLE x
Apply(F(_),a) == F(a)
Forward(Op(_)) == LET M(p) == INSTANCE Inner WITH F <- Op, k <- p IN Apply(M!Use,x')
Ignore(a) == TRUE
Change(a) == UNCHANGED a
Ignored == Forward(Ignore)
====";
    let load = |name: &str| (name == "Inner").then(|| inner.to_owned());
    assert_eq!(
        read(main, &load).unwrap().operator_level("Ignored"),
        Some(0)
    );
    assert!(
        read(&main.replace("Forward(Ignore)", "Forward(Change)"), &load)
            .unwrap_err()
            .to_string()
            .contains("level error")
    );
}

#[test]
fn operator_substitution_requires_leibniz_arguments() {
    let inner = "---- MODULE Inner ----\nCONSTANT Op(_)\n====";
    let source = r"---- MODULE Main ----
VARIABLE x
Shift(a) == a'
Ignore(a) == x'
Mixed(a) == <<a, x'>>
Nested(a) == Shift(a)
Apply(F(_),a) == F(a)
Via(a) == Apply(Shift,a)
I == INSTANCE Inner WITH Op <- Mixed
====";
    let load = |name: &str| (name == "Inner").then(|| inner.to_owned());
    for legal in ["Mixed", "Ignore", "LAMBDA a: x'"] {
        read(&source.replace("<- Mixed", &format!("<- {legal}")), &load).unwrap();
    }
    for illegal in [
        "Shift",
        "Nested",
        "Via",
        "LAMBDA a: ENABLED a",
        "LAMBDA a: <<a,a'>>",
    ] {
        let error = read(&source.replace("<- Mixed", &format!("<- {illegal}")), &load).unwrap_err();
        assert!(error.to_string().contains("non-Leibniz"), "{error}");
    }
}
