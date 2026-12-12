//! Reading TLA+ modules: how each expression groups, each unit reads, and what is refused, as SANY does.

use earnest_tla_syntax::{
    Assumed, Defined, Expression, ExpressionKind, Module, Problem, Proof, Selector, Statement,
    StepBody, Unit, parse,
};

fn module(body: &str) -> Module {
    let text = format!("---- MODULE M ----\n{body}\n====\n");
    let mut modules = parse(&text).unwrap_or_else(|problem| panic!("{problem}\n{text}"));
    assert_eq!(modules.len(), 1, "one module");
    modules.remove(0)
}

fn refused(body: &str) -> Problem {
    let text = format!("---- MODULE M ----\n{body}\n====\n");
    parse(&text).expect_err("the module is refused")
}

fn body_of(unit: &Unit) -> &Expression {
    match unit {
        Unit::Definition(definition) => match &definition.body {
            Defined::Operator { body, .. } | Defined::Function { body, .. } => body,
            other => panic!("not an operator: {other:?}"),
        },
        other => panic!("not a definition: {other:?}"),
    }
}

fn shape(expression: &Expression) -> String {
    let list = |items: &[Expression]| items.iter().map(shape).collect::<Vec<_>>().join(" ");
    match &expression.kind {
        ExpressionKind::Name(segments) => segments
            .iter()
            .map(|segment| {
                if segment.arguments.is_empty() {
                    segment.name.text.clone()
                } else {
                    format!("({} {})", segment.name.text, list(&segment.arguments))
                }
            })
            .collect::<Vec<_>>()
            .join("!"),
        ExpressionKind::Number(number) => number.clone(),
        ExpressionKind::Text(text) => format!("{text:?}"),
        ExpressionKind::Old => "@".to_owned(),
        ExpressionKind::Parens(inner) => shape(inner),
        ExpressionKind::Prefix(name, operand) | ExpressionKind::Postfix(name, operand) => {
            format!("({} {})", name.text, shape(operand))
        }
        ExpressionKind::Infix(name, left, right) => {
            format!("({} {} {})", name.text, shape(left), shape(right))
        }
        ExpressionKind::Product(factors) => format!("(\\X {})", list(factors)),
        ExpressionKind::Bullets(true, items) => format!("(and {})", list(items)),
        ExpressionKind::Bullets(false, items) => format!("(or {})", list(items)),
        ExpressionKind::If(condition, then, otherwise) => format!(
            "(if {} {} {})",
            shape(condition),
            shape(then),
            shape(otherwise)
        ),
        ExpressionKind::Case(arms, other) => {
            let arms: Vec<String> = arms
                .iter()
                .map(|(condition, value)| format!("({} {})", shape(condition), shape(value)))
                .collect();
            let other = other
                .as_ref()
                .map_or_else(String::new, |other| format!(" (other {})", shape(other)));
            format!("(case {}{other})", arms.join(" "))
        }
        ExpressionKind::Let(units, body) => format!("(let {} {})", units.len(), shape(body)),
        ExpressionKind::Quantified(quantifier, bounds, body) => {
            format!("({quantifier:?} {} {})", bounds.len(), shape(body))
        }
        ExpressionKind::Choose(_, body) => format!("(choose {})", shape(body)),
        ExpressionKind::SetOf(items) => format!("{{{}}}", list(items)),
        ExpressionKind::Filter(bound, body) => format!(
            "(filter {} {})",
            bound.set.as_ref().map_or_else(String::new, shape),
            shape(body)
        ),
        ExpressionKind::Image(value, bounds) => {
            format!("(image {} {})", shape(value), bounds.len())
        }
        ExpressionKind::Function(bounds, body) => format!("(fn {} {})", bounds.len(), shape(body)),
        ExpressionKind::Functions(domain, range) => {
            format!("(-> {} {})", shape(domain), shape(range))
        }
        ExpressionKind::Record(fields) => {
            let fields: Vec<String> = fields
                .iter()
                .map(|(name, value)| format!("{}={}", name.text, shape(value)))
                .collect();
            format!("[{}]", fields.join(" "))
        }
        ExpressionKind::Records(fields) => {
            let fields: Vec<String> = fields
                .iter()
                .map(|(name, value)| format!("{}:{}", name.text, shape(value)))
                .collect();
            format!("[{}]", fields.join(" "))
        }
        ExpressionKind::Except(function, changes) => {
            format!("(except {} {})", shape(function), changes.len())
        }
        ExpressionKind::Tuple(items) => format!("<<{}>>", list(items)),
        ExpressionKind::Apply(function, arguments) => {
            format!("(apply {} {})", shape(function), list(arguments))
        }
        ExpressionKind::Field(record, field) => format!("(. {} {})", shape(record), field.text),
        ExpressionKind::Square(action, subscript) => {
            format!("([] {} {})", shape(action), shape(subscript))
        }
        ExpressionKind::Angle(action, subscript) => {
            format!("(<> {} {})", shape(action), shape(subscript))
        }
        ExpressionKind::Fair(strong, subscript, action) => format!(
            "({} {} {})",
            if *strong { "SF" } else { "WF" },
            shape(subscript),
            shape(action)
        ),
        ExpressionKind::Lambda(names, body) => format!("(lambda {} {})", names.len(), shape(body)),
        ExpressionKind::Label(name, _, body) => format!("({}:: {})", name.text, shape(body)),
        other => format!("{other:?}"),
    }
}

fn reads(expression: &str) -> String {
    let parsed = module(&format!("Op == {expression}"));
    shape(body_of(&parsed.units[0]))
}

#[test]
fn operators_apply_in_the_order_of_their_precedence() {
    assert_eq!(reads("a + b * c"), "(+ a (* b c))");
    assert_eq!(reads("a * b + c"), "(+ (* a b) c)");
    assert_eq!(reads("a + b - c"), "(+ a (- b c))");
    assert_eq!(reads("a - b - c"), "(- (- a b) c)");
    assert_eq!(reads("a /\\ b => c \\/ d"), "(=> (/\\ a b) (\\/ c d))");
    assert_eq!(reads("x \\in S \\cup T"), "(\\in x (\\cup S T))");
    assert_eq!(reads("a = b /\\ c # d"), "(/\\ (= a b) (/= c d))");
    assert_eq!(reads("1..n"), "(.. 1 n)");
    assert_eq!(reads("a \\o b \\o c"), "(\\circ (\\circ a b) c)");
}

#[test]
fn prefix_operators_take_what_binds_tighter() {
    assert_eq!(reads("~a /\\ b"), "(/\\ (~ a) b)");
    assert_eq!(reads("~a = b"), "(~ (= a b))");
    assert_eq!(reads("-a + b"), "(+ (-. a) b)");
    assert_eq!(reads("-a ^ 2"), "(-. (^ a 2))");
    assert_eq!(reads("[]P => <>Q"), "(=> ([] P) (<> Q))");
    assert_eq!(reads("UNCHANGED <<x, y>>"), "(UNCHANGED <<x y>>)");
    assert_eq!(reads("DOMAIN f \\cup S"), "(\\cup (DOMAIN f) S)");
    assert_eq!(reads("SUBSET (S \\cup T)"), "(SUBSET (\\cup S T))");
}

#[test]
fn postfix_and_selectors_bind_tightest() {
    assert_eq!(reads("x' = x + 1"), "(= (' x) (+ x 1))");
    assert_eq!(reads("f[a, b].c'"), "(' (. (apply f a b) c))");
    assert_eq!(reads("r^+"), "(^+ r)");
    assert_eq!(reads("M!Op(1)!x"), "M!(Op 1)!x");
}

#[test]
fn overlapping_precedence_needs_parentheses() {
    for expression in [
        "a /\\ b \\/ c",
        "a \\/ b /\\ c",
        "a = b = c",
        "a < b < c",
        "x \\in S = TRUE",
        "a => b => c",
        "SUBSET S \\cup T",
        "[]a = b",
        "ENABLED x = y",
    ] {
        let problem = refused(&format!("Op == {expression}"));
        assert!(
            problem.message.contains("parentheses"),
            "{expression}: {problem}"
        );
    }
    assert_eq!(reads("(a /\\ b) \\/ c"), "(\\/ (/\\ a b) c)");
}

#[test]
fn a_cartesian_product_is_one_list_of_factors() {
    assert_eq!(reads("A \\X B \\X C"), "(\\X A B C)");
    assert_eq!(reads("(A \\X B) \\X C"), "(\\X (\\X A B) C)");
    assert_eq!(reads("A \\times B"), "(\\X A B)");
}

#[test]
fn bullets_group_by_their_column() {
    let text = "Op ==\n  /\\ a\n  /\\ \\/ b\n     \\/ c\n  /\\ d";
    assert_eq!(shape(body_of(&module(text).units[0])), "(and a (or b c) d)");
    let text = "Op == /\\ a\n      /\\ b\nNext == c";
    let parsed = module(text);
    assert_eq!(shape(body_of(&parsed.units[0])), "(and a b)");
    assert_eq!(shape(body_of(&parsed.units[1])), "c");
    let text = "Op == /\\ a = 1\n        + 2\n      /\\ b";
    assert_eq!(
        shape(body_of(&module(text).units[0])),
        "(and (= a (+ 1 2)) b)"
    );
}

#[test]
fn a_token_left_of_a_bullet_ends_its_list() {
    let text = "Op == /\\ a\n      /\\ b\n     = c";
    assert_eq!(shape(body_of(&module(text).units[0])), "(= (and a b) c)");
}

#[test]
fn tabs_count_to_the_next_stop_of_eight() {
    let text = "Op ==\n\t/\\ a\n        /\\ b";
    assert_eq!(shape(body_of(&module(text).units[0])), "(and a b)");
}

#[test]
fn every_kind_of_bracket_reads() {
    assert_eq!(reads("{}"), "{}");
    assert_eq!(reads("{1, 2}"), "{1 2}");
    assert_eq!(reads("{x \\in S : x > 1}"), "(filter S (> x 1))");
    assert_eq!(reads("{x + 1 : x \\in S, y \\in T}"), "(image (+ x 1) 2)");
    assert_eq!(
        reads("{<<x, y>> \\in S \\X T : x = y}"),
        "(filter (\\X S T) (= x y))"
    );
    assert_eq!(reads("[x \\in S, y \\in T |-> x]"), "(fn 2 x)");
    assert_eq!(reads("[x, y \\in S |-> x]"), "(fn 1 x)");
    assert_eq!(reads("[S -> T]"), "(-> S T)");
    assert_eq!(reads("[a |-> 1, b |-> 2]"), "[a=1 b=2]");
    assert_eq!(reads("[a : S, b : T]"), "[a:S b:T]");
    assert_eq!(reads("<<>>"), "<<>>");
    assert_eq!(reads("<<1, \"two\">>"), "<<1 \"two\">>");
    assert_eq!(reads("[Next]_vars"), "([] Next vars)");
    assert_eq!(reads("[][Next]_<<x, y>>"), "([] ([] Next <<x y>>))");
    assert_eq!(reads("<<A>>_v"), "(<> A v)");
    assert_eq!(
        reads("WF_vars(Next) /\\ SF_<<x>>(A)"),
        "(/\\ (WF vars Next) (SF <<x>> A))"
    );
}

#[test]
fn except_paths_read_fields_and_indexes() {
    let parsed = module("Op == [f EXCEPT ![a, b].c = @ + 1, !.d = 2]");
    let ExpressionKind::Except(_, changes) = &body_of(&parsed.units[0]).kind else {
        panic!("an EXCEPT");
    };
    assert_eq!(changes.len(), 2, "two changes");
    assert!(
        matches!(&changes[0].path[..], [Selector::Index(index), Selector::Field(field)] if index.len() == 2 && field.text == "c")
    );
    assert_eq!(shape(&changes[0].value), "(+ @ 1)");
}

#[test]
fn keywords_read_their_parts() {
    assert_eq!(reads("IF a THEN b ELSE c + 1"), "(if a b (+ c 1))");
    assert_eq!(
        reads("CASE a -> 1 [] b -> 2 [] OTHER -> 3"),
        "(case (a 1) (b 2) (other 3))"
    );
    assert_eq!(
        reads("LET x == 1\n    y(z) == z IN x + y(2)"),
        "(let 2 (+ x (y 2)))"
    );
    assert_eq!(
        reads("\\A x \\in S, y \\in T : x = y"),
        "(Forall 2 (= x y))"
    );
    assert_eq!(reads("\\E x, y : x"), "(Exists 1 x)");
    assert_eq!(reads("\\EE x : x"), "(TemporalExists 1 x)");
    assert_eq!(reads("CHOOSE x \\in S : TRUE"), "(choose TRUE)");
    assert_eq!(
        reads("F(LAMBDA x, y : x + y, +)"),
        "(F (lambda 2 (+ x y)) +)"
    );
    assert_eq!(reads("lbl :: x"), "(lbl:: x)");
    assert_eq!(reads("\\cup(a, b)"), "(\\cup a b)");
    assert_eq!(
        reads("\\b101 + \\o17 + \\hFF + 1.5"),
        "(+ (+ (+ \\b101 \\o17) \\hFF) 1.5)"
    );
}

#[test]
fn units_read_with_their_names() {
    let parsed = module(
        "EXTENDS Naturals, Sequences\nCONSTANTS N, F(_, _), _ ++ _\nVARIABLE x\n----\nRECURSIVE G(_)\nG(n) == IF n = 0 THEN 0 ELSE G(n - 1)\nf[n \\in Nat] == n\na \\prec b == a < b\nLOCAL I == INSTANCE Inner WITH x <- 1\nINSTANCE Other\nASSUME A == N > 0\n---- MODULE Inner ----\nVARIABLE x\n====\n",
    );
    assert_eq!(parsed.name.text, "M");
    assert_eq!(parsed.extends.len(), 2, "two modules extended");
    assert!(
        matches!(&parsed.units[0], Unit::Constants(constants) if constants.len() == 3 && constants[1].arity == 2 && constants[2].name.text == "++")
    );
    assert!(
        matches!(&parsed.units[5], Unit::Definition(definition) if definition.name.text == "\\prec")
    );
    assert!(
        matches!(&parsed.units[6], Unit::Definition(definition) if definition.local && matches!(&definition.body, Defined::Instance { instance, .. } if instance.substitutions.len() == 1))
    );
    assert!(matches!(&parsed.units[8], Unit::Assume(assumption) if assumption.name.is_some()));
    assert!(matches!(&parsed.units[9], Unit::Module(inner) if inner.name.text == "Inner"));
}

#[test]
fn proofs_read_to_their_qed() {
    let parsed = module(
        "THEOREM T == ASSUME NEW x \\in Nat, x > 0 PROVE x # 0\n<1>1. x > 0\n  OBVIOUS\n<1>2. CASE x = 1\n  <2>1. QED BY <1>1 DEF T\n<1> QED BY <1>1, <1>2\nLEMMA TRUE\nOp == 1",
    );
    let Unit::Theorem(theorem) = &parsed.units[0] else {
        panic!("a theorem");
    };
    assert!(
        matches!(&theorem.body, Statement::AssumeProve { assumptions, .. } if matches!(assumptions[0], Assumed::New { .. }))
    );
    let Some(Proof::Steps(steps)) = &theorem.proof else {
        panic!("proof steps");
    };
    assert_eq!(steps.len(), 3, "three steps");
    assert!(matches!(steps[1].body, StepBody::Case(_)));
    assert!(matches!(&steps[1].proof, Some(Proof::Steps(inner)) if inner.len() == 1));
    assert!(matches!(&steps[2].proof, Some(Proof::By(usage)) if usage.facts.len() == 2));
    assert!(matches!(&parsed.units[1], Unit::Theorem(lemma) if lemma.proof.is_none()));
    assert_eq!(shape(body_of(&parsed.units[2])), "1");
}

#[test]
fn text_around_the_modules_is_ignored() {
    let text = "a \"stray quote and (* an open comment\n---- MODULE A ----\nX == 1\n====\nbetween (*\n------- MODULE B -------\nY == 2\n=======\nafter";
    let modules = parse(text).expect("both modules read");
    let names: Vec<&str> = modules
        .iter()
        .map(|module| module.name.text.as_str())
        .collect();
    assert_eq!(names, ["A", "B"]);
}

#[test]
fn unicode_operators_read_as_their_ascii_forms() {
    assert_eq!(
        reads("∀ x ∈ S : x′ ≠ x ∧ y"),
        "(Forall 1 (/\\ (/= (' x) x) y))"
    );
}

#[test]
fn comments_nest() {
    assert_eq!(reads("(* a (* b *) c *) 1 \\* end"), "1");
}

#[test]
fn problems_name_their_place() {
    let problem = refused("Op == (1 + 2");
    assert_eq!((problem.line, problem.column), (3, 1), "{problem}");
    assert!(parse("no module here").is_err());
    assert!(refused("Op == \"open").message.contains("closing quote"));
    assert!(refused("VARIABLE IF").message.contains("identifier"));
}

#[test]
fn deep_nesting_is_refused_before_the_stack_runs_out() {
    let depth = earnest_tla_syntax::MOST_NESTING + 10;
    let expression = format!("{}1{}", "(".repeat(depth), ")".repeat(depth));
    let problem = refused(&format!("Op == {expression}"));
    assert!(problem.message.contains("nest"), "{problem}");
    let depth = earnest_tla_syntax::MOST_NESTING / 2;
    let expression = format!("{}1{}", "(".repeat(depth), ")".repeat(depth));
    module(&format!("Op == {expression}"));
}

#[test]
fn unary_substitutions_stop_before_the_next_unit() {
    for following in [
        "",
        "ASSUME TRUE",
        "F(x) == x",
        "G == TRUE",
        "----\nCONSTANT k",
    ] {
        module(&format!(
            "M == INSTANCE Inner WITH Op <- DOMAIN\n{following}"
        ));
    }
    module("M == INSTANCE Inner WITH k <- DOMAIN [i \\in BOOLEAN |-> i]");
}
