//! Reachability and temporal verdicts compared with TLC 1.8.0.

use earnest_tla_evaluator::{Limits, Report, Strategy, check};
use earnest_tla_syntax::{parse_config, read};
use std::time::Duration;

const LIMITS: Limits = Limits {
    strategy: Strategy::BreadthFirst,
    max_states: 100,
    time_limit: None,
};
const COUNT: &str = r"---- MODULE Count ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == x' = x + 1
Limit == x < 3
Stop == x' < 3
Inv == x <= 2
Same == x = x
Spec == Init /\ [][Next]_x
====";

const FAIR: &str = r"
---- MODULE Fair ----
VARIABLE x
Init == x = 0
Toggle == (x = 0 /\ x' = 1) \/ (x = 1 /\ x' = 0)
Finish == x = 1 /\ x' = 2
Next == Toggle \/ Finish \/ (x = 2 /\ UNCHANGED x)
Base == Init /\ [][Next]_x
Weak == Base /\ WF_x(Toggle) /\ WF_x(Finish)
Strong == Base /\ WF_x(Toggle) /\ SF_x(Finish)
Done == <>(x = 2)
Forever == <>[](x = 2)
Often == []<>(x = 1)
Leads == (x = 0) ~> (x = 2)
====
";

fn run(text: &str, configuration: &str, limits: Limits) -> Report {
    let specification = read(text, &|_| None).expect("valid module");
    let configuration = parse_config(configuration).expect("valid configuration");
    check(&specification, &configuration, limits).expect("supported specification")
}

#[test]
fn circular_constant_substitutions_fail_without_exhausting_the_stack() {
    let specification = read(
        "---- MODULE Circular ----\nCONSTANT Bound\nLoop == Bound\nASSUME Bound = 1\n====",
        &|_| None,
    )
    .expect("valid module");
    let configuration = parse_config("CONSTANT Bound <- Loop").expect("valid configuration");
    let failure = check(&specification, &configuration, LIMITS).expect_err("circular substitution");
    assert!(failure.to_string().contains("Circular substitution"));
}

#[test]
fn unused_constant_substitutions_are_checked_before_assumptions() {
    let specification = read(
        r#"---- MODULE Setup ----
EXTENDS TLC
CONSTANT Limit
VARIABLE position
Current == position
Hidden == IF TRUE THEN 1 ELSE position
Size == TLCGet("diameter")
Fixed == 3
Init == position = 0
Next == UNCHANGED position
ASSUME FALSE
===="#,
        &|_| None,
    )
    .expect("valid module");
    for target in ["Current", "Hidden", "Size", "Fixed"] {
        let configuration =
            parse_config(&format!("CONSTANT Limit <- {target}\nINIT Init NEXT Next"))
                .expect("valid configuration");
        let result = check(&specification, &configuration, LIMITS);
        if target == "Fixed" {
            assert!(matches!(
                result.expect("constant substitution").violation,
                Some(earnest_tla_evaluator::Violation::Assumption)
            ));
        } else {
            assert!(
                matches!(result, Err(earnest_tla_evaluator::EvaluationFailure::Configuration(message))
                if message.contains(&format!("substitutes constant Limit with non-constant {target}")))
            );
        }
    }
}

#[test]
fn constrained_successor_still_breaks_an_invariant() {
    let report = run(
        COUNT,
        "SPECIFICATION Spec CONSTRAINT Limit INVARIANT Inv",
        LIMITS,
    );
    assert_eq!((report.generated, report.distinct), (4, 3));
    assert_eq!(
        report.failure.as_deref(),
        Some("Invariant Inv is violated.")
    );
    assert_eq!(report.trace, ["x = 0", "x = 1", "x = 2", "x = 3"]);
}

#[test]
fn constraints_and_view_bound_the_search() {
    for directive in ["ACTION_CONSTRAINT Stop", "CONSTRAINT Limit"] {
        let report = run(COUNT, &format!("INIT Init NEXT Next {directive}"), LIMITS);
        assert_eq!(report.failure, None);
        assert_eq!((report.generated, report.distinct), (4, 3));
    }
    let report = run(COUNT, "SPECIFICATION Spec VIEW Same", LIMITS);
    assert_eq!((report.generated, report.distinct), (2, 1));
    assert_eq!(report.failure, None);
}

#[test]
fn deadlock_and_limits_never_pass_silently() {
    let finite = COUNT.replace("x' = x + 1", "x < 2 /\\ x' = x + 1");
    let report = run(&finite, "SPECIFICATION Spec", LIMITS);
    assert_eq!(report.trace, ["x = 0", "x = 1", "x = 2"]);
    assert_eq!(report.failure.as_deref(), Some("Deadlock reached"));
    assert_eq!(
        run(&finite, "SPECIFICATION Spec CHECK_DEADLOCK FALSE", LIMITS).failure,
        None
    );
    for limits in [
        LIMITS,
        Limits {
            time_limit: Some(Duration::ZERO),
            ..LIMITS
        },
    ] {
        let report = run(COUNT, "SPECIFICATION Spec", limits);
        assert!(
            report
                .failure
                .is_some_and(|reason| reason.starts_with("Incomplete")),
            "unbounded counter"
        );
    }
}

#[test]
fn fairness_distinguishes_continuous_and_repeated_enablement() {
    for specification in ["Weak", "Strong"] {
        for property in ["Done", "Forever", "Often", "Leads"] {
            let report = run(
                FAIR,
                &format!("SPECIFICATION {specification} PROPERTY {property}"),
                LIMITS,
            );
            assert_eq!((report.generated, report.distinct), (5, 3));
            let violated = specification == "Weak" || property == "Often";
            assert_eq!(
                report.failure.is_some(),
                violated,
                "{specification} {property}"
            );
            assert_eq!(report.loop_start.is_some(), violated);
            if let Some(start) = report.loop_start {
                assert_eq!(report.trace[0], "x = 0");
                assert!(start < report.trace.len(), "loop starts in the trace");
                if property != "Often" {
                    assert!(
                        report.trace[start..].contains(&"x = 1".to_owned()),
                        "toggle must run"
                    );
                    assert!(
                        report.trace[start..].contains(&"x = 0".to_owned()),
                        "finish must become disabled"
                    );
                }
            }
        }
    }
}

#[test]
fn stuttering_is_a_behavior_even_when_next_changes_the_state() {
    let report = run(FAIR, "SPECIFICATION Base PROPERTY Done", LIMITS);
    assert!(report.loop_start.is_some(), "can stutter forever");
    assert!(
        !report.trace.contains(&"x = 2".to_owned()),
        "Done never holds"
    );
}

#[test]
fn symmetry_renames_function_domains_and_results_together() {
    let module = r"
---- MODULE Sym ----
EXTENDS TLC
CONSTANT Actors
VARIABLE x
Init == x \in [Actors -> Actors]
Next == UNCHANGED x
Perms == Permutations(Actors)
====
";
    let report = run(
        module,
        "CONSTANT Actors = {a, b, c} INIT Init NEXT Next SYMMETRY Perms",
        LIMITS,
    );
    assert_eq!(report.failure, None);
    assert_eq!((report.generated, report.distinct), (34, 7));
}

#[test]
fn assumptions_run_before_exploration_and_share_output() {
    let module = COUNT.replace(
        "EXTENDS Naturals",
        "EXTENDS Naturals, TLC\nASSUME PrintT(42)\nASSUME FALSE",
    );
    let report = run(&module, "SPECIFICATION Spec", LIMITS);
    assert_eq!(report.printed, ["42"]);
    assert_eq!(report.generated, 0);
    assert!(report.failure.is_some(), "false assumption");
}

#[test]
fn iterative_deepening_requires_a_complete_search_for_a_pass() {
    let run_to = |depth| {
        run(
            FAIR,
            "SPECIFICATION Base",
            Limits {
                strategy: Strategy::IterativeDeepening(depth),
                ..LIMITS
            },
        )
    };
    assert_eq!(
        run_to(2).failure.as_deref(),
        Some("Incomplete: depth limit reached")
    );
    let complete = run_to(3);
    assert_eq!(complete.distinct, 3);
    assert_eq!(complete.failure, None);
    let counter = run(
        COUNT,
        "SPECIFICATION Spec INVARIANT Inv",
        Limits {
            strategy: Strategy::IterativeDeepening(4),
            ..LIMITS
        },
    );
    assert_eq!(counter.trace, ["x = 0", "x = 1", "x = 2", "x = 3"]);
}

#[test]
fn a_seeded_simulation_keeps_repeated_states_in_its_path() {
    let sample = || {
        run(
            FAIR,
            "SPECIFICATION Base",
            Limits {
                strategy: Strategy::Simulate {
                    depth: 10,
                    seed: 42,
                },
                ..LIMITS
            },
        )
    };
    let result = sample();
    assert_eq!(result.failure, None);
    assert_eq!(result.trace.len(), 11);
    assert_eq!(result.trace, sample().trace);
    assert!(
        result.distinct <= 3,
        "repetitions do not inflate the state count"
    );
}

#[test]
fn quantifies_over_temporal_operator_arguments() {
    let module = FAIR.replace(
        "====",
        r"Visits(number) == <>(x = number)
All == \A number \in {0,1,2} : Visits(number)
====",
    );
    assert_eq!(
        run(&module, "SPECIFICATION Strong PROPERTY All", LIMITS).failure,
        None
    );
    assert!(
        run(&module, "SPECIFICATION Weak PROPERTY All", LIMITS)
            .loop_start
            .is_some(),
        "a fair cycle skips 2"
    );
}

#[test]
fn strong_fairness_allows_a_subcycle_that_never_enables_the_action() {
    let module = FAIR.replace("WF_x(Toggle) /\\ SF_x(Finish)", "SF_x(Finish)");
    let report = run(&module, "SPECIFICATION Strong PROPERTY Done", LIMITS);
    let start = report.loop_start.expect("stuttering at zero is fair");
    assert!(
        report.trace[start..].iter().all(|state| state == "x = 0"),
        "Finish is disabled throughout the loop"
    );
}

#[test]
fn checks_a_temporal_property_through_an_instance() {
    let module = r"---- MODULE Concrete ----
VARIABLE x
Init == x = 0
Next == x' = 1
Spec == Init /\ [][Next]_x /\ WF_x(Next)
AbstractView == INSTANCE Abstract WITH observed <- x
Refines == AbstractView!EventuallyOne
====";
    let library = r"---- MODULE Abstract ----
VARIABLE observed
EventuallyOne == <>(observed = 1)
====";
    let specification = read(module, &|name| {
        (name == "Abstract").then(|| library.to_owned())
    })
    .expect("valid instance");
    let configuration =
        parse_config("SPECIFICATION Spec PROPERTY Refines").expect("valid configuration");
    let report =
        check(&specification, &configuration, LIMITS).expect("property resolves through instance");
    assert_eq!(report.failure, None);
}

#[test]
fn checks_local_temporal_definitions_and_equivalence() {
    let module = FAIR.replace(
        "====",
        r"Equivalent == LET Reaches(number) == <>(x = number)
              IN Reaches(2) <=> Forever
====",
    );
    assert_eq!(
        run(&module, "SPECIFICATION Base PROPERTY Equivalent", LIMITS).failure,
        None
    );
}

#[test]
fn a_view_can_collapse_states_without_losing_the_temporal_counterexample() {
    let module = FAIR.replace(
        "====",
        r"One == x = x
Safe == <>[](x /= 2)
Display == [position |-> x]
====",
    );
    let report = run(
        &module,
        "SPECIFICATION Strong PROPERTY Safe VIEW One ALIAS Display",
        LIMITS,
    );
    assert_eq!(report.distinct, 1);
    assert!(
        report.trace.contains(&"position = 2".to_owned()),
        "reached the hidden state"
    );
    assert!(
        report.loop_start.is_some(),
        "trace includes the fair suffix"
    );
}

#[test]
fn two_state_liveness_matches_reachability_with_and_without_fairness() {
    let sets = ["{}", "{0}", "{1}", "{0, 1}"];
    for initial in 1..4 {
        for left in 0..4 {
            for right in 0..4 {
                let reachable = initial
                    | if initial & 1 != 0 { left } else { 0 }
                    | if initial & 2 != 0 { right } else { 0 };
                for goal in 0..4 {
                    let module = format!(
                        r"---- MODULE Pair ----
VARIABLE x
Init == x \in {}
Next == x' \in IF x = 0 THEN {} ELSE {}
Base == Init /\ [][Next]_x
Weak == Base /\ WF_x(Next)
Strong == Base /\ SF_x(Next)
Goal == x \in {}
Once == <>Goal
Often == []<>Goal
====",
                        sets[initial], sets[left], sets[right], sets[goal]
                    );
                    let can_reach = goal
                        | usize::from(left & goal != 0)
                        | (usize::from(right & goal != 0) << 1);
                    for spec in ["Base", "Weak", "Strong"] {
                        let guaranteed = if spec == "Base" { goal } else { can_reach };
                        for (property, starts) in [("Once", initial), ("Often", reachable)] {
                            let config = format!(
                                "SPECIFICATION {spec} PROPERTY {property} CHECK_DEADLOCK FALSE"
                            );
                            let report = run(&module, &config, LIMITS);
                            let violation = starts & !guaranteed != 0;
                            assert_eq!(
                                (report.failure.is_some(), report.loop_start.is_some()),
                                (violation, violation),
                                "{module}\n{config}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn simulation_checks_all_candidates_before_sampling() {
    for (initial, expected) in [("x \\in {0, 1}", 1), ("x = 0", 2)] {
        let module = format!(
            r"---- MODULE Sample ----
VARIABLE x
Init == {initial}
Next == x' \in {{0, 1}}
Zero == x = 0
===="
        );
        for seed in 0..8 {
            let limits = Limits {
                strategy: Strategy::Simulate { depth: 4, seed },
                ..LIMITS
            };
            let report = run(
                &module,
                "INIT Init NEXT Next CONSTRAINT Zero INVARIANT Zero",
                limits,
            );
            assert_eq!(
                report.failure.as_deref(),
                Some("Invariant Zero is violated.")
            );
            assert_eq!(report.trace.len(), expected);
        }
    }
}

#[test]
fn simulation_checks_invariants_at_constraint_boundaries() {
    for constraint in ["CONSTRAINT Limit", "ACTION_CONSTRAINT Stop"] {
        let report = run(
            COUNT,
            &format!("SPECIFICATION Spec {constraint} INVARIANT Inv"),
            Limits {
                strategy: Strategy::Simulate { depth: 3, seed: 0 },
                ..LIMITS
            },
        );
        assert_eq!(
            report.failure.as_deref(),
            Some("Invariant Inv is violated.")
        );
        assert_eq!(report.trace, ["x = 0", "x = 1", "x = 2", "x = 3"]);
    }
}

#[test]
fn rejects_invalid_predicates_even_without_successors() {
    let module = r"---- MODULE Empty ----
VARIABLE x
Init == x = 0
Next == FALSE
Arg(value) == value
====";
    let specification = read(module, &|_| None).expect("valid module");
    for kind in ["ACTION_CONSTRAINT", "CONSTRAINT", "INVARIANT"] {
        for name in ["Typo", "Arg"] {
            let configuration = parse_config(&format!(
                "INIT Init NEXT Next CHECK_DEADLOCK FALSE {kind} {name}"
            ))
            .expect("valid configuration");
            let error =
                check(&specification, &configuration, LIMITS).expect_err("invalid predicate");
            assert!(
                matches!(error, earnest_tla_evaluator::EvaluationFailure::Configuration(ref message) if message.contains(name)),
                "{error}"
            );
        }
    }
}

#[test]
fn recursive_temporal_conditionals_expand_only_the_selected_branch() {
    let module = r"---- MODULE Recursive ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == x' = 1 - x
RECURSIVE Reach(_, _)
Reach(n, target) == IF n = 0 THEN <>(x = target) ELSE Reach(n - 1, target)
Spec == Init /\ [][Next]_x /\ WF_x(Next)
Possible == Reach(3, 1)
Impossible == Reach(3, 2)
====";
    assert_eq!(
        run(module, "SPECIFICATION Spec PROPERTY Possible", LIMITS).failure,
        None
    );
    let violation = run(module, "SPECIFICATION Spec PROPERTY Impossible", LIMITS);
    assert!(violation.loop_start.is_some());
}

#[test]
fn classification_stops_at_recursive_calls_without_skipping_nested_arguments() {
    let module = r"---- MODULE Branches ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == UNCHANGED x
RECURSIVE P(_)
P(n) == IF n = 0 THEN x = 0 ELSE P(n - 1) /\ P(n - 1)
Identity(value) == value
Holds == <>P(0)
Fails == Identity(Identity(<>(x = 1)))
====";
    assert_eq!(
        run(module, "INIT Init NEXT Next PROPERTY Holds", LIMITS).failure,
        None
    );
    assert!(
        run(module, "INIT Init NEXT Next PROPERTY Fails", LIMITS)
            .loop_start
            .is_some()
    );
}

#[test]
fn boxed_state_properties_are_checked_before_constraints() {
    let module = COUNT.replace("====", "Safe == []Inv\nInline == [](x < 2)\n====");
    for (property, invariant, generated) in [("Safe", "Inv", 4), ("Inline", "Inline", 3)] {
        let report = run(
            &module,
            &format!("SPECIFICATION Spec CONSTRAINT Limit PROPERTY {property}"),
            LIMITS,
        );
        assert_eq!(
            report.failure,
            Some(format!("Invariant {invariant} is violated."))
        );
        assert_eq!(report.generated, generated);
        assert_eq!(report.loop_start, None);
    }
}

#[test]
fn conditional_temporal_properties_use_the_state_where_the_guard_is_reached() {
    let module = FAIR.replace(
        "====",
        r"Correct == [](IF x = 0 THEN <>(x = 0) ELSE <>(x /= 0))
Wrong == [](IF x = 0 THEN <>(x = 0) ELSE <>(x = 0))
====",
    );
    assert_eq!(
        run(&module, "SPECIFICATION Base PROPERTY Correct", LIMITS).failure,
        None
    );
    let report = run(&module, "SPECIFICATION Base PROPERTY Wrong", LIMITS);
    assert!(report.loop_start.is_some());
}

#[test]
fn recursive_temporal_expansion_reports_unsupported_inputs() {
    let module = r"---- MODULE RecursiveGuard ----
VARIABLE x
Init == x = FALSE
Next == UNCHANGED x
RECURSIVE Reach(_)
Reach(flag) == IF flag THEN <>x ELSE Reach(flag)
Loop == Reach(FALSE)
Dependent == Reach(x)
====";
    let specification = read(module, &|_| None).expect("valid module");
    for property in ["Loop", "Dependent"] {
        let config = parse_config(&format!("INIT Init NEXT Next PROPERTY {property}"))
            .expect("valid configuration");
        let failure =
            check(&specification, &config, LIMITS).expect_err("unsupported recursive property");
        assert!(failure.unsupported().is_some(), "{failure}");
    }
}

#[test]
fn colliding_fingerprints_preserve_states_and_edges() {
    let module = r#"---- MODULE Collision ----
VARIABLE x
Init == x = "A"
Next == x' = CASE x = "A" -> "Ł" [] x = "Ł" -> "Ɂ" [] OTHER -> "Ł"
First == x = "A"
Projection == <<x>>
ConstantView == x = x
Returns == []<>First
===="#;
    for view in ["", "VIEW Projection"] {
        let config = format!("INIT Init NEXT Next {view}");
        let report = run(module, &config, LIMITS);
        assert_eq!((report.generated, report.distinct), (4, 3));
        let failed = run(module, &format!("{config} INVARIANT First"), LIMITS);
        assert_eq!(failed.trace, [r#"x = "A""#, r#"x = "Ł""#]);
        let limited = run(
            module,
            &config,
            Limits {
                max_states: 2,
                ..LIMITS
            },
        );
        assert_eq!(
            limited.failure.as_deref(),
            Some("Incomplete: state limit reached")
        );
        let temporal = run(module, &format!("{config} PROPERTY Returns"), LIMITS);
        assert_eq!(temporal.distinct, 3);
        assert!(temporal.trace.contains(&r#"x = "Ł""#.to_owned()));
    }
    let collapsed = run(module, "INIT Init NEXT Next VIEW ConstantView", LIMITS);
    assert_eq!(collapsed.distinct, 1);
}

#[test]
fn colliding_initial_states_are_checked_individually() {
    let module = r#"---- MODULE InitialCollision ----
VARIABLE x
Init == x \in {"A", "Ł"}
Next == UNCHANGED x
First == x = "A"
===="#;
    let report = run(module, "INIT Init NEXT Next INVARIANT First", LIMITS);
    assert_eq!(report.trace, [r#"x = "Ł""#]);
    assert_eq!(report.distinct, 2);
}

#[test]
fn recursive_overrides_stop_in_setup_initial_and_successor_evaluation() {
    let specification = read(
        r"---- MODULE Overrides ----
VARIABLE position
Init == position = 0
Step == position' = 1
ReInit == position = 0 /\ Init
ReStep == position = 0 /\ Step
Again == Step
Next == Step \/ Step
====",
        &|_| None,
    )
    .expect("valid module");
    for substitution in [
        "Init <- ReInit",
        "Step <- ReStep",
        "Step <- Again Again <- Step",
    ] {
        let configuration = parse_config(&format!("INIT Init NEXT Next CONSTANT {substitution}"))
            .expect("valid configuration");
        let failure = check(&specification, &configuration, LIMITS).expect_err("cyclic override");
        assert!(failure.to_string().contains("override"));
    }
}

#[test]
fn unused_constant_parameters_still_require_assignments() {
    for declaration in ["Limit", "Limit(_)"] {
        let specification = read(
            &format!("---- MODULE Missing ----\nCONSTANT {declaration}\nASSUME TRUE\n===="),
            &|_| None,
        )
        .expect("valid module");
        let configuration = parse_config("").expect("empty configuration");
        let result = check(&specification, &configuration, LIMITS);
        assert!(
            matches!(result, Err(earnest_tla_evaluator::EvaluationFailure::Configuration(message)) if message.contains("constant parameter Limit is not assigned"))
        );
    }
}

#[test]
fn state_cache_keys_are_checked_and_scoped_to_the_current_state() {
    let source = r#"---- MODULE Cache ----
EXTENDS TLC, TLCExt
VARIABLE position
Init == position = 0
Next == position' = 1
Cached == TLCCache(position, 0)
Inv == Cached = position
Bad == TLCCache(position, Assert(FALSE, "bad key")) = position
===="#;
    let report = run(source, "INIT Init NEXT Next INVARIANT Inv", LIMITS);
    assert_eq!(report.distinct, 2);
    assert_eq!(report.failure, None);
    let specification = read(source, &|_| None).expect("valid module");
    let configuration =
        parse_config("INIT Init NEXT Next INVARIANT Bad").expect("valid configuration");
    let failure =
        check(&specification, &configuration, LIMITS).expect_err("closure evaluation failed");
    assert!(failure.to_string().contains("bad key"));
}

#[test]
fn interval_sampling_keeps_only_selected_elements() {
    let source = r"---- MODULE Sample ----
EXTENDS Naturals, Randomization, FiniteSets
VARIABLE sample
Init == sample = RandomSubset(8, 1..2147483647)
Next == UNCHANGED sample
Inv == Cardinality(sample) = 8 /\ sample \subseteq 1..2147483647
====";
    let report = run(source, "INIT Init NEXT Next INVARIANT Inv", LIMITS);
    assert_eq!(report.distinct, 1);
    assert_eq!(report.failure, None);
}

#[test]
fn large_quantifiers_stop_at_the_first_witness() {
    let source = r"---- MODULE ShortCircuit ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == UNCHANGED x
Inv == /\ \E a, b, c \in 1..2147483647 : a + b + c = 3
       /\ ENABLED (x' \in 1..2147483647)
       /\ (CHOOSE n \in 1..2147483647 : n = 1) = 1
       /\ (CHOOSE s \in SUBSET (1..30) : s # {}) = {1}
       /\ ~ (\E a \in 1..2147483647, b \in {} : TRUE)
====";
    let report = run(source, "INIT Init NEXT Next INVARIANT Inv", LIMITS);
    assert_eq!(report.distinct, 1);
    assert_eq!(report.failure, None);
}

#[test]
fn deadlines_interrupt_initial_and_successor_generation() {
    let source = r"---- MODULE Deadline ----
EXTENDS Naturals
VARIABLE x
Many == x \in 1..2147483647
Subsets == x \in SUBSET (1..30)
Power == x = <<SUBSET (1..30)>>
Interval == x = 1..2147483647
One == x = 0
Next == x' \in 1..2147483647
====";
    for configuration in [
        "INIT Many NEXT Next",
        "INIT One NEXT Next",
        "INIT Subsets NEXT Next",
        "INIT Power NEXT Next",
        "INIT Interval NEXT Next",
    ] {
        let report = run(
            source,
            configuration,
            Limits {
                max_states: usize::MAX,
                time_limit: Some(Duration::from_millis(5)),
                ..LIMITS
            },
        );
        assert_eq!(
            report.failure.as_deref(),
            Some("Incomplete: time limit reached")
        );
        assert!(report.violation.is_none());
        assert!(report.evaluation_error.is_none());
    }
}

#[test]
fn sparse_samples_preserve_product_and_function_domains() {
    let source = r"---- MODULE SampleProduct ----
EXTENDS Naturals, Randomization, FiniteSets
VARIABLE x
Large == (1..100000) \X (1..20000)
Functions == [{2, 4, 6} -> 1..1000]
Valid(S, T) == Cardinality(S) = 10 /\ S \subseteq T
Init == x = 0
Next == UNCHANGED x
Inv == /\ Valid(RandomSubset(10, Large), Large)
       /\ Valid(RandomSubset(10, Functions), Functions)
       /\ RandomSubset(8, {1,2} \X {3,4}) = {1,2} \X {3,4}
====";
    let report = run(source, "INIT Init NEXT Next INVARIANT Inv", LIMITS);
    assert_eq!(report.failure, None);
}

#[test]
fn nested_recursive_functions_only_force_the_requested_entry() {
    let source = r"---- MODULE Nested ----
EXTENDS Naturals
VARIABLE x
Init == x = 2
Next == UNCHANGED x
Grid[i, j \in 0..2] == [k \in 0..2 |->
    IF k > 0 THEN Grid[i,j][k-1] + x
    ELSE IF i > 0 THEN Grid[i-1,j][0] + 1 ELSE j]
Inv == Grid[2,1][2] = 7 /\ Grid[1,2] = [n \in 0..2 |-> 3 + 2*n]
====";
    let report = run(source, "INIT Init NEXT Next INVARIANT Inv", LIMITS);
    assert_eq!(report.failure, None);
}

#[test]
fn random_samples_use_distinct_domain_elements() {
    let source = r"---- MODULE SampleUnion ----
EXTENDS Naturals, Randomization, FiniteSets
VARIABLE x
Init == x = 0
Next == UNCHANGED x
S == UNION {1..2,2..3}
Inv == /\ RandomSubset(3, S \X {0}) = {1,2,3} \X {0}
       /\ RandomSubset(8, [S -> BOOLEAN]) = [{1,2,3} -> BOOLEAN]
====";
    let report = run(source, "INIT Init NEXT Next INVARIANT Inv", LIMITS);
    assert_eq!(report.failure, None);
}

#[test]
fn completed_successors_check_remaining_predicates_once() {
    let source = r"---- MODULE Assigned ----
VARIABLE x
Init == x = 0
Next == x' = 0 /\ (TRUE \/ TRUE)
====";
    let report = run(source, "INIT Init NEXT Next", LIMITS);
    assert_eq!(report.generated, 2);
    let specification = read(source, &|_| None).expect("valid module");
    let config = parse_config("INIT Init NEXT Next").expect("valid configuration");
    let enumerated = earnest_tla_evaluator::check_with_successor_policy(
        &specification,
        &config,
        earnest_tla_evaluator::InvariantPolicy::Stop,
        LIMITS,
        earnest_tla_evaluator::SuccessorPolicy::Enumerate,
    )
    .expect("enumerate both branches");
    assert_eq!(enumerated.generated, 3);
}

#[test]
fn fair_counterexamples_keep_the_recurring_violation_on_the_loop() {
    let source = r"---- MODULE Triple ----
VARIABLE x
Next == x' \in IF x = 0 THEN {1} ELSE IF x = 1 THEN {2} ELSE {0, 1}
Progress == Next /\ x' = 2
Base == x = 0 /\ [][Next]_x
Weak == Base /\ WF_x(Progress)
Strong == Base /\ SF_x(Progress)
Stable == <>[](x \in {1, 2})
====";
    for specification in ["Weak", "Strong"] {
        let configuration = format!("SPECIFICATION {specification} PROPERTY Stable");
        let report = run(source, &configuration, LIMITS);
        let start = report.loop_start.expect("a liveness counterexample");
        let cycle = &report.trace[start..];
        assert!(cycle.iter().any(|state| state == "x = 0"), "{cycle:?}");
        assert!(cycle.iter().any(|state| state == "x = 2"), "{cycle:?}");
    }
}

#[test]
fn unbounded_search_reports_an_already_reachable_fair_cycle() {
    let source = r"---- MODULE Walk ----
EXTENDS Naturals
VARIABLE x
Up == x' = x + 1
Next == Up \/ (x > 0 /\ x' = x - 1)
Spec == x = 0 /\ [][Next]_x /\ WF_x(Up)
Reach == <>(x = 3)
====";
    let report = run(
        source,
        "SPECIFICATION Spec PROPERTY Reach",
        Limits {
            max_states: 3000,
            ..LIMITS
        },
    );
    let start = report
        .loop_start
        .expect("cycle before exhausting the state budget");
    let cycle = &report.trace[start..];
    assert!(cycle.iter().all(|state| state != "x = 3"));
    assert!(cycle.windows(2).any(|pair| pair[0] != pair[1]));
    assert!(report.remaining > 0);
    assert!(report.distinct < 3000);
}

#[test]
fn temporal_probes_do_not_prove_an_incomplete_search_or_capture_transient_registers() {
    let source = r"---- MODULE Frontier ----
EXTENDS Naturals, TLC
VARIABLE x
Up == x' = x + 1
Next == IF x = 1100 THEN UNCHANGED x ELSE Up
Init == x = 0 /\ TLCSet(1, FALSE)
Spec == Init /\ [][Next]_x /\ WF_x(Up)
Record == IF x = 1100 THEN TLCSet(1, TRUE) ELSE TRUE
Reach == <>(x = 1100)
Final == <>TLCGet(1)
====";
    let configuration = "SPECIFICATION Spec INVARIANT Record PROPERTY Reach";
    let report = run(
        source,
        configuration,
        Limits {
            max_states: 1050,
            ..LIMITS
        },
    );
    assert_eq!(
        report.failure.as_deref(),
        Some("Incomplete: state limit reached")
    );
    assert!(report.loop_start.is_none());
    let complete = run(
        source,
        configuration,
        Limits {
            max_states: 1200,
            ..LIMITS
        },
    );
    assert_eq!(complete.failure, None);
    assert_eq!(complete.distinct, 1101);
    let registers = run(
        source,
        "INIT Init NEXT Next INVARIANT Record PROPERTY Final",
        Limits {
            max_states: 1200,
            ..LIMITS
        },
    );
    assert_eq!(registers.failure, None);
    assert_eq!(registers.distinct, 1101);
}

#[test]
fn temporal_counterexample_uses_the_action_returning_to_an_existing_state() {
    let model = r#"---- MODULE Cycle ----
EXTENDS TLCExt
VARIABLE x
Rise == x = 0 /\ x' = 1
Fall == x = 1 /\ x' = 0
Next == Rise \/ Fall
Spec == x = 0 /\ [][Next]_x /\ WF_x(Next)
Reach == <>(x = 2)
Check == {edge[2].name : edge \in CounterExample.action} = {"Rise", "Fall"}
===="#;
    let report = run(
        model,
        "SPECIFICATION Spec PROPERTY Reach POSTCONDITION Check",
        LIMITS,
    );
    assert_eq!(report.loop_start, Some(0));
    assert_eq!(report.failed_postconditions, Vec::<String>::new());
    assert_eq!(report.postcondition_errors, Vec::<String>::new());
}

#[test]
fn simulation_shares_registers_and_resets_the_path_between_traces() {
    let module = r#"---- MODULE Sample ----
EXTENDS TLC, Naturals
VARIABLE x
ASSUME TLCSet(1, 0)
Init == x = 0
Next == /\ x' = x + 1
        /\ TLCSet(1, TLCGet(1) + 1)
Inv == TLCGet(1) < 4 /\ TLCGet("level") = x + 1
===="#;
    let limits = Limits {
        strategy: Strategy::SimulateTraces {
            traces: 3,
            depth: 2,
            seed: 7,
        },
        max_states: 3,
        ..LIMITS
    };
    let report = run(module, "INIT Init NEXT Next INVARIANT Inv", limits);
    assert_eq!(
        report.failure.as_deref(),
        Some("Invariant Inv is violated.")
    );
    assert_eq!(report.generated, 5);
    assert_eq!(report.distinct, 3);
    assert_eq!(report.trace, ["x = 0", "x = 1", "x = 2"]);
}

#[test]
fn configuration_reflects_effective_search_settings_before_initialization() {
    let module = r#"---- MODULE Settings ----
EXTENDS TLC
ASSUME TLCGet("config").mode = "bfs"
ASSUME TLCGet("config").worker = 1
ASSUME ~TLCGet("config").deadlock
ASSUME TLCGet("config").seed \in STRING
ASSUME TLCGet("config").fingerprint \in STRING
===="#;
    let report = run(module, "CHECK_DEADLOCK FALSE", LIMITS);
    assert_eq!(report.failure, None);
}

#[test]
fn simulation_counts_all_generated_initial_states_before_an_invariant_failure() {
    let model = r"---- MODULE Candidates ----
VARIABLE x
Init == x \in {1, 2, 3}
Next == UNCHANGED x
Zero == x = 0
====";
    let report = run(
        model,
        "INIT Init NEXT Next INVARIANT Zero",
        Limits {
            strategy: Strategy::SimulateTraces {
                depth: 2,
                traces: 3,
                seed: 1,
            },
            ..LIMITS
        },
    );
    assert_eq!(report.generated, 3);
    assert_eq!(report.trace, ["x = 1"]);
}

#[test]
fn enabled_binds_instance_variables_before_applying_outer_substitutions() {
    let library = r"---- MODULE Pair ----
VARIABLES left, right
Separate == left' = FALSE /\ right' = TRUE
Can(step) == ENABLED step
Retain == ENABLED UNCHANGED left
Nested == ENABLED (left' = TRUE /\ Retain')
Direct == ENABLED Separate
Indirect == Can(Separate)
Keep == ENABLED (UNCHANGED left /\ right' = ~left /\ left' # right')
Conflict == ENABLED (left' = TRUE /\ left' = FALSE)
Equal == ENABLED (left = right /\ Separate)
====";
    let module = r"---- MODULE Bound ----
VARIABLE flag
Pairing == INSTANCE Pair WITH left <- flag, right <- flag
Init == flag = FALSE
Next == flag' = ~flag /\ Pairing!Retain'
Inv == /\ Pairing!Nested /\ ENABLED (flag' = flag /\ Pairing!Retain')
       /\ Pairing!Direct /\ Pairing!Indirect /\ Pairing!Keep /\ Pairing!Equal
       /\ ~Pairing!Conflict /\ ~Pairing!Can(Pairing!Separate)
       /\ ~ENABLED Pairing!Separate
====";
    let specification =
        read(module, &|name| (name == "Pair").then(|| library.to_owned())).expect("valid module");
    let configuration =
        parse_config("INIT Init NEXT Next INVARIANT Inv").expect("valid configuration");
    let report = check(&specification, &configuration, LIMITS).expect("check instance");
    assert_eq!(report.failure, None);
    assert_eq!(report.distinct, 2);
}

#[test]
fn fairness_observes_the_scope_of_the_enabled_action() {
    let library = r"---- MODULE Pair ----
VARIABLES left, right
Separate == left' = FALSE /\ right' = TRUE
Fair == WF_<<left,right>>(Separate)
====";
    let module = r"---- MODULE Bound ----
VARIABLE flag
Pairing == INSTANCE Pair WITH left <- flag, right <- flag
Init == flag = FALSE
Next == flag' = ~flag
Base == Init /\ [][Next]_flag
Inside == Base /\ Pairing!Fair
Outside == Base /\ WF_flag(Pairing!Separate)
Reach == <>flag
====";
    let specification =
        read(module, &|name| (name == "Pair").then(|| library.to_owned())).expect("valid module");
    for (name, failure) in [
        ("Inside", None),
        ("Outside", Some("Property Reach is violated.")),
    ] {
        let configuration = parse_config(&format!("SPECIFICATION {name} PROPERTY Reach"))
            .expect("valid configuration");
        let report = check(&specification, &configuration, LIMITS).expect("check instance");
        assert_eq!(report.failure.as_deref(), failure);
    }
}

#[test]
fn empty_initial_domains_and_constant_directives_have_distinct_outcomes() {
    let model = r"---- MODULE Empty ----
VARIABLE x
Init == x \in {}
Next == UNCHANGED x
Yes == TRUE
No == FALSE
Spec == Init /\ No /\ [][Next]_x
Empty == FALSE /\ x = 0
Valid == Empty /\ [][Next]_x
Inv == x = 0
Number == 42
Action == x' = 1
Invalid == Init /\ Number /\ [][Next]_x
====";
    assert_eq!(run(model, "SPECIFICATION Valid", LIMITS).failure, None);
    let report = run(model, "INIT Init NEXT Next PROPERTY Yes", LIMITS);
    assert_eq!(report.failure, None);
    assert_eq!(report.generated, 0);
    let specification = read(model, &|_| None).expect("valid module");
    for configuration in [
        "INIT Init INVARIANT Inv",
        "INIT Init NEXT Next CONSTANT Inv <- Action PROPERTY Inv",
        "SPECIFICATION Invalid",
        "INIT No NEXT Next",
        "INIT Init NEXT No",
        "INIT Init NEXT Next PROPERTY No",
        "INIT Init NEXT Next CONSTRAINT No",
        "INIT Init NEXT Next INVARIANT No",
        "INIT Init NEXT Next PROPERTY Unknown",
        "SPECIFICATION Spec",
    ] {
        let parsed = parse_config(configuration).expect("valid configuration");
        let error = check(&specification, &parsed, LIMITS).expect_err(configuration);
        assert!(
            matches!(
                error,
                earnest_tla_evaluator::EvaluationFailure::Configuration(_)
            ),
            "{configuration} {error}"
        );
    }
}

#[test]
fn theorem_properties_require_the_configured_premise_and_valid_conclusions() {
    let module = r"---- MODULE Verify ----
VARIABLE x
Init == x = 0
Next == UNCHANGED x
Spec == Init /\ [][Next]_x
THEOREM Start == x = 0
THEOREM Unconditional == [](x = 0)
Pair == Unconditional /\ [](x = 0)
Alias == Pair
ViaLet == LET Inner == Unconditional IN Inner
Identity(p) == p
ViaArgument == Identity(Unconditional)
ViaUniversal == \A i \in {0} : Unconditional
THEOREM Nested == Spec => Pair
THEOREM NoNext == Init => [](x = 0)
THEOREM Action == Init => (x' = x)
====";
    let specification = read(module, &|_| None).expect("valid module");
    for (config, reason) in [
        ("INIT Start NEXT Next", "initial predicate"),
        ("SPECIFICATION Spec PROPERTY Alias", "Unconditional"),
        ("SPECIFICATION Spec PROPERTY ViaLet", "Unconditional"),
        ("SPECIFICATION Spec PROPERTY ViaArgument", "Unconditional"),
        ("SPECIFICATION Spec PROPERTY ViaUniversal", "Unconditional"),
        ("SPECIFICATION Spec PROPERTY Nested", "Unconditional"),
        ("SPECIFICATION Spec PROPERTY NoNext", "theorem"),
        ("SPECIFICATION Init PROPERTY NoNext", "next-state"),
        ("SPECIFICATION Init PROPERTY Action", "action-level"),
    ] {
        let configuration = parse_config(config).expect("valid configuration");
        let error = check(&specification, &configuration, LIMITS).expect_err(config);
        assert!(
            matches!(error, earnest_tla_evaluator::EvaluationFailure::Configuration(ref message) if message.contains(reason)),
            "{config} gave {error}"
        );
    }
}

#[test]
fn live_statistics_never_hide_an_unvisited_sibling() {
    for (initial, next) in [
        (
            r#"(x = 0) \/ (TLCGet("distinct") = 1 /\ x = 1)"#,
            "UNCHANGED x",
        ),
        ("x = 0", r#"(x' = 1) \/ (TLCGet("distinct") = 2 /\ x' = 2)"#),
    ] {
        let module = format!(
            "---- MODULE Branch ----\nEXTENDS TLC\nVARIABLE x\nInit == {initial}\nNext == {next}\n===="
        );
        let specification = read(&module, &|_| None).expect("valid module");
        let configuration = parse_config("INIT Init NEXT Next").expect("valid configuration");
        let report = check(&specification, &configuration, LIMITS).expect("live statistics");
        assert!(report.failure.is_none(), "{report:?}");
        assert_eq!(report.distinct, if initial == "x = 0" { 3 } else { 2 });
    }
}

#[test]
fn unselected_function_updates_still_evaluate_their_domains() {
    let module = r"---- MODULE BadDomain ----
EXTENDS Integers
ASSUME [[i \in {0, 1} |-> 0] EXCEPT ![0] = [j \in (1 \div 0) |-> 0]][1] = 0
====";
    let specification = read(module, &|_| None).expect("valid module");
    let configuration = parse_config("").expect("empty configuration");
    let error = check(&specification, &configuration, LIMITS).expect_err("division by zero");
    assert!(
        error
            .to_string()
            .contains(r"The second argument of \div is 0"),
        "{error}"
    );
}

#[test]
fn action_properties_check_back_edges_and_preserve_the_violating_target() {
    let module = include_str!("../../../tasks/tla/regressions/SafetyProperties.tla");
    for strategy in [
        Strategy::BreadthFirst,
        Strategy::Simulate { depth: 3, seed: 1 },
        Strategy::IterativeDeepening(3),
    ] {
        let report = run(
            module,
            "INIT Init NEXT Next PROPERTY Increasing",
            Limits { strategy, ..LIMITS },
        );
        assert_eq!(
            report.failure.as_deref(),
            Some("Action property Increasing is violated.")
        );
        assert_eq!(report.trace, ["x = 0", "x = 1", "x = 0"]);
    }
}

#[test]
fn continuation_does_not_hide_a_failed_initial_property() {
    use earnest_tla_evaluator::{InvariantPolicy, check_with_progress};
    let module = include_str!("../../../tasks/tla/regressions/SafetyProperties.tla");
    let specification = read(module, &|_| None).expect("valid module");
    let configuration =
        parse_config("INIT Several NEXT Next PROPERTY Zero").expect("valid configuration");
    let report = check_with_progress(
        &specification,
        &configuration,
        InvariantPolicy::Continue(&|_| panic!("initial property failure must stop exploration")),
        LIMITS,
    )
    .expect("supported property");
    assert_eq!(report.trace, ["x = 1"]);
}

#[test]
fn projected_states_keep_concrete_sources_for_action_checks() {
    let module = r"---- MODULE Projected ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == x' = (x + 1) % 4
View == x % 2
Property == [][x' # 3]_x
====";
    let report = run(
        module,
        "INIT Init NEXT Next VIEW View PROPERTY Property",
        LIMITS,
    );
    assert_eq!(report.trace, ["x = 0", "x = 1", "x = 2", "x = 3"]);
    assert_eq!(report.distinct, 2);
}

#[test]
fn enabled_passed_as_an_argument_still_binds_the_next_state() {
    let module = include_str!("../../../tasks/tla/divergences/EnabledArgument.tla");
    let config = include_str!("../../../tasks/tla/divergences/EnabledArgument.cfg");
    let report = run(module, config, LIMITS);
    assert!(report.failure.is_none());
    assert_eq!((report.generated, report.distinct), (2, 1));
    let impossible = module.replace("Op(x' = x)", "Op(x' = x /\\ x' # x)");
    let report = run(&impossible, config, LIMITS);
    assert_eq!(report.trace, ["x = FALSE"]);
}

#[test]
fn evaluated_operator_arguments_keep_state_dependent_instance_bindings() {
    let inner = "---- MODULE Inner ----\nCONSTANT k\nPick(a) == k\n====";
    let outer = r"---- MODULE StateArgument ----
EXTENDS TLC, Naturals
VARIABLE x
M(p) == INSTANCE Inner WITH k <- p
Apply(Op(_),arg) == Op(arg)
Init == x = 0
Next == x' = 1 - x
Inv == TLCEval(Apply(M(x)!Pick,x)) = 0
====";
    let specification = read(outer, &|name| (name == "Inner").then(|| inner.to_owned()))
        .expect("parameterized instance");
    let configuration = parse_config("INIT Init NEXT Next INVARIANT Inv").expect("valid config");
    let report = check(&specification, &configuration, LIMITS).expect("supported evaluation");
    assert_eq!(report.trace, ["x = 0", "x = 1"]);
}

#[test]
fn domain_as_an_instance_substitution_returns_the_original_keys() {
    let inner = include_str!("../../../tasks/tla/divergences/UnaryModule.tla");
    let outer = include_str!("../../../tasks/tla/divergences/UnaryInstance.tla");
    let specification = read(outer, &|name| {
        (name == "UnaryModule").then(|| inner.to_owned())
    })
    .expect("unary instance");
    let configuration = parse_config(include_str!(
        "../../../tasks/tla/divergences/UnaryInstance.cfg"
    ))
    .expect("valid config");
    let report = check(&specification, &configuration, LIMITS).expect("supported substitution");
    assert!(report.failure.is_none());
    assert_eq!((report.generated, report.distinct), (2, 1));
}

#[test]
fn universal_properties_observe_the_captured_infinite_function_and_filter() {
    let module = include_str!("../../../tasks/tla/regressions/InfiniteQuantifier.tla");
    let config = include_str!("../../../tasks/tla/regressions/InfiniteQuantifier.cfg");
    for (source, name) in [
        (module.replace("{{0, 1}}", "{{0}}"), "Function"),
        (module.replace("K == {0,1}", "K == {0}"), "Predicate"),
    ] {
        let report = run(&source, config, LIMITS);
        assert_eq!(
            report.failure,
            Some(format!("Invariant {name} is violated."))
        );
        assert_eq!(report.trace, ["x = 0", "x = 1"]);
    }
}

#[test]
fn deferred_property_bindings_leave_unused_let_definitions_unevaluated() {
    let module = r"---- MODULE LazyScope ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == x' = 1
Inv == \A F \in {LET Bad == 1 \div 0
                       Good(n) == n + 1
                   IN [n \in Nat |-> Good(n)]} : [](F[x] = x + 1)
====";
    let report = run(module, "INIT Init NEXT Next PROPERTY Inv", LIMITS);
    assert!(report.failure.is_none());
    assert_eq!(report.distinct, 2);
}

#[test]
fn indexed_initial_and_next_relations_bind_their_selected_arguments() {
    let module = include_str!("../../../tasks/tla/divergences/IndexedAction.tla");
    let configuration = include_str!("../../../tasks/tla/divergences/IndexedAction.cfg");
    let report = run(module, configuration, LIMITS);
    assert_eq!(report.trace, ["x = 0", "x = 1"]);
    assert_eq!((report.generated, report.distinct), (3, 2));
    let other = run(
        &module.replace("Start[0]", "Start[1]"),
        configuration,
        LIMITS,
    );
    assert_eq!(other.trace, ["x = 1"]);
}

#[test]
fn local_recursion_captures_the_outer_argument_and_action() {
    let module = r"---- MODULE Recurse ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Advance(target) ==
  LET RECURSIVE Step(_)
      Step(i) == IF i = 0 THEN x' = target ELSE Step(i - 1)
  IN Step(3)
Next == Advance((x + 1) % 4)
====";
    let report = run(module, "INIT Init NEXT Next", LIMITS);
    assert_eq!(report.distinct, 4);
    let unbounded = module.replace("Step(i - 1)", "Step(i + 1)");
    let specification = read(&unbounded, &|_| None).unwrap();
    let configuration = parse_config("INIT Init NEXT Next").unwrap();
    let failure = check(&specification, &configuration, LIMITS).unwrap_err();
    assert!(failure.to_string().contains("Recursive LET"), "{failure}");
}

#[test]
fn temporal_classification_stops_at_recursive_local_calls() {
    let module = r"---- MODULE LocalProperty ----
VARIABLE x
Init == x = 0
Next == x' = 1
P == [](LET RECURSIVE F(_)
            F(n) == IF n = 0 THEN x = 0 ELSE F(0) /\ F(0)
        IN F(0))
====";
    let report = run(module, "INIT Init NEXT Next PROPERTY P", LIMITS);
    assert_eq!(report.trace, ["x = 0", "x = 1"]);
}

#[test]
fn recursive_forward_references_propagate_state_levels_to_tlc_eval() {
    let module = include_str!("../../../tasks/tla/regressions/RecursiveCache.tla");
    let configuration = include_str!("../../../tasks/tla/regressions/RecursiveCache.cfg");
    let report = run(module, configuration, LIMITS);
    assert_eq!(report.trace, ["x = FALSE", "x = TRUE"]);
}

#[test]
fn indexed_override_expansion_is_bounded() {
    let module = r"---- MODULE Cycle ----
VARIABLE x
Init == x = 0
F[i \in {0}] == x' = i
G[i \in {0}] == x' = i /\ F[i]
Next == F[0]
====";
    let configuration = parse_config("CONSTANT F <- G INIT Init NEXT Next").unwrap();
    let specification = read(module, &|_| None).unwrap();
    let failure = check(&specification, &configuration, LIMITS).unwrap_err();
    assert!(
        failure.to_string().contains("configuration override"),
        "{failure}"
    );
}

#[test]
fn constant_predicates_do_not_require_infinite_enumeration() {
    let module = include_str!("../../../tasks/tla/divergences/EmptyFilter.tla");
    let configuration = include_str!("../../../tasks/tla/divergences/EmptyFilter.cfg");
    let report = run(module, configuration, LIMITS);
    assert!(report.failure.is_none());
    assert_eq!((report.generated, report.distinct), (2, 1));
    let nonempty = module.replace("FALSE", "TRUE");
    assert!(run(&nonempty, configuration, LIMITS).failure.is_some());
}

#[test]
fn proof_axioms_are_not_runtime_assumptions() {
    let module = include_str!("../../../tasks/tla/regressions/ProofAxiom.tla");
    let configuration = include_str!("../../../tasks/tla/regressions/ProofAxiom.cfg");
    let report = run(module, configuration, LIMITS);
    assert_eq!(report.distinct, 2);
    assert!(report.failure.is_none());
    for check in ["ASSUME FALSE", "ASSUMPTION FALSE"] {
        assert!(
            run(&module.replace("ASSUME TRUE", check), configuration, LIMITS)
                .failure
                .is_some()
        );
    }
}

#[test]
fn state_limits_interrupt_generation_without_waiting_for_a_deadline() {
    let source = r"---- MODULE StateLimit ----
EXTENDS Naturals
VARIABLE x
Many == x \in 1..2147483647
One == x = 0
Next == x' \in 1..2147483647
====";
    for configuration in ["INIT Many NEXT Next", "INIT One NEXT Next"] {
        let report = run(
            source,
            configuration,
            Limits {
                max_states: 3,
                time_limit: Some(Duration::from_secs(5)),
                ..LIMITS
            },
        );
        assert_eq!(
            report.failure.as_deref(),
            Some("Incomplete: state limit reached")
        );
        assert_eq!((report.generated, report.distinct), (4, 3));
        assert!(report.violation.is_none());
    }
}

#[test]
fn an_earlier_violation_precedes_later_sibling_evaluation() {
    let module = include_str!("../../../tasks/tla/regressions/EarlyFailure.tla");
    let configuration = include_str!("../../../tasks/tla/regressions/EarlyFailure.cfg");
    let report = run(module, configuration, LIMITS);
    assert_eq!(report.trace, ["x = 0", "x = 1"]);
    assert!(report.evaluation_error.is_none());
}

#[test]
fn registers_are_shared_between_admission_and_generation() {
    let module = r"---- MODULE Shared ----
EXTENDS TLC
VARIABLE x
Init == x = 0
Next == (x' = 1) \/ (TLCGet(0) = 1 /\ x' = 2)
Inv == TLCSet(0,x)
====";
    let report = run(module, "INIT Init NEXT Next INVARIANT Inv", LIMITS);
    assert_eq!(report.distinct, 3);
    assert!(report.failure.is_none());
}

#[test]
fn exit_requests_stop_generation_before_later_siblings_or_temporal_checks() {
    let source = r#"---- MODULE Stop ----
EXTENDS TLC, Naturals
VARIABLE x
Init == x = 0
Next == x' \in 1..2147483647
Inv == TLCSet("exit",x = 1)
Live == <>(x = 2)
===="#;
    for target in [0, 1] {
        let module = source.replace("x = 1)", &format!("x = {target})"));
        let report = run(
            &module,
            "INIT Init NEXT Next INVARIANT Inv PROPERTY Live",
            LIMITS,
        );
        assert!(report.exit_requested);
        assert!(report.failure.is_none(), "{report:?}");
        assert_eq!(report.generated, 1 + target);
        assert_eq!(report.distinct, 1 + target);
    }
}

#[test]
fn successor_invariant_evaluation_errors_retain_the_failing_state() {
    let module = include_str!("../../../tasks/tla/regressions/InvariantError.tla");
    let configuration = include_str!("../../../tasks/tla/regressions/InvariantError.cfg");
    for config in [configuration, "INIT Init NEXT Next PROPERTY AlwaysInv"] {
        let specification = read(&module.replace("====", "AlwaysInv == []Inv\n===="), &|_| {
            None
        })
        .expect("valid module");
        let report = earnest_tla_evaluator::check_with_progress(
            &specification,
            &parse_config(config).expect("valid configuration"),
            earnest_tla_evaluator::InvariantPolicy::Stop,
            LIMITS,
        )
        .expect("search result");
        assert!(report.evaluation_error.is_some());
        assert_eq!(report.trace, ["x = 0", "x = 1"]);
        assert_eq!(report.depth, 2);
    }
}

#[test]
fn global_overrides_distinguish_direct_qualified_names_from_calls_inside_bodies() {
    let source = include_str!("../../../tasks/tla/regressions/QualifiedBody.tla");
    let base = include_str!("../../../tasks/tla/regressions/OriginalBody.tla");
    let specification = read(source, &|name| {
        (name == "OriginalBody").then(|| base.to_owned())
    })
    .unwrap();
    for assignment in ["Read <- Always", "Read = TRUE"] {
        let configuration = parse_config(&format!(
            "INIT Init NEXT Next INVARIANT Inv CONSTANTS {assignment} Step <- Both"
        ))
        .unwrap();
        let report = check(&specification, &configuration, LIMITS).unwrap();
        assert_eq!(report.trace, ["x = FALSE", "x = TRUE"]);
        assert_eq!(report.generated, 3);
    }
}

#[test]
fn random_element_draws_components_without_listing_the_product() {
    let module = include_str!("../../../tasks/tla/regressions/WideDraw.tla");
    let configuration = include_str!("../../../tasks/tla/regressions/WideDraw.cfg");
    let model = module.replace(
        "VARIABLE x",
        r"ASSUME RandomElement([{} -> {}]) = <<>>
ASSUME RandomElement(SUBSET (1..30)) \subseteq (1..30)
VARIABLE x",
    );
    let report = run(&model, configuration, LIMITS);
    assert!(report.failure.is_none(), "{report:?}");
    assert_eq!(report.distinct, 1);
}

#[test]
fn seeded_subsets_preserve_cardinality_when_the_first_increment_divides_the_modulus() {
    let source = include_str!("../../../tasks/tla/divergences/SubsetPeriod.tla");
    let specification = read(source, &|_| None).expect("valid module");
    let configuration = parse_config("").expect("empty configuration");
    let report = earnest_tla_evaluator::check_with_options(
        &specification,
        &configuration,
        earnest_tla_evaluator::InvariantPolicy::Stop,
        LIMITS,
        earnest_tla_evaluator::SuccessorPolicy::Evaluate,
        earnest_tla_values::FingerprintPolynomial::at(71).unwrap(),
        Some(0),
    )
    .expect("finite subset");
    assert!(report.failure.is_none(), "{report:?}");
}

#[test]
fn a_finite_temporal_action_witness_includes_the_violating_target() {
    let report = run(
        include_str!("../../../tasks/tla/divergences/EdgeTarget.tla"),
        include_str!("../../../tasks/tla/divergences/EdgeTarget.cfg"),
        LIMITS,
    );
    assert_eq!(report.trace, ["x = 0", "x = 1"]);
    assert!(report.loop_start.is_none());
}

#[test]
fn seeded_successor_remains_in_the_trace_when_the_reference_cannot_replay_it() {
    let source = include_str!("../../../tasks/tla/divergences/DrawTrace.tla");
    let specification = read(source, &|_| None).expect("valid module");
    let configuration =
        parse_config(include_str!("../../../tasks/tla/divergences/DrawTrace.cfg")).unwrap();
    let report = earnest_tla_evaluator::check_with_options(
        &specification,
        &configuration,
        earnest_tla_evaluator::InvariantPolicy::Stop,
        LIMITS,
        earnest_tla_evaluator::SuccessorPolicy::Evaluate,
        earnest_tla_values::FingerprintPolynomial::at(71).unwrap(),
        Some(8_006_642_976_694_192_746),
    )
    .expect("seeded search");
    assert_eq!(
        report.failure.as_deref(),
        Some("Invariant Inv is violated.")
    );
    assert_eq!(
        report.trace,
        ["/\\ x = 0\n/\\ y = 0", "/\\ x = 1\n/\\ y = 0"]
    );
}

#[test]
fn invalid_selector_chains_do_not_become_true_assumptions() {
    let configuration = parse_config("").expect("empty configuration");
    for operand in ["P!1!:", "P!:!1", "Q!K", "T!>>"] {
        let source = format!(
            "---- MODULE Invalid ----\nP == TRUE /\\ FALSE\nQ == LET K == TRUE IN FALSE\nT == <<FALSE,FALSE,TRUE>>\nASSUME {operand}\n===="
        );
        if let Ok(specification) = read(&source, &|_| None) {
            assert!(
                check(&specification, &configuration, LIMITS).is_err(),
                "{operand}"
            );
        }
    }
}

#[test]
fn views_keep_deferred_functions_and_filters_available_for_invariants() {
    let module = include_str!("../../../tasks/tla/regressions/DeferredView.tla");
    let configuration = include_str!("../../../tasks/tla/regressions/DeferredView.cfg");
    let report = run(module, configuration, LIMITS);
    assert!(report.failure.is_none(), "{report:?}");
    assert_eq!((report.generated, report.distinct, report.depth), (8, 8, 4));
    let failing = module.replace("f[i] = i*i", "f[i] = i");
    let report = run(&failing, configuration, LIMITS);
    assert_eq!(
        report.failure.as_deref(),
        Some("Invariant Inv is violated.")
    );
    assert_eq!(report.trace.len(), 3);
    assert!(report.trace[2].contains("i = 2"));
    assert!(
        report.trace[2].contains(r"n \in Nat |-> <expression line 7, col 33 to line 7, col 46")
    );
    assert!(report.trace[2].contains(r"n \in Int : <expression line 8, col 38 to line 8, col 47"));
    let missing = module.replace("key + 1 \\in positive", "key \\in positive");
    let report = run(&missing, configuration, LIMITS);
    assert_eq!(report.trace.len(), 1);
    let specification = read(module, &|_| None).unwrap();
    let no_view = parse_config(&configuration.replace("VIEW View", "")).unwrap();
    let failure = check(&specification, &no_view, LIMITS).unwrap_err();
    assert!(
        failure.to_string().contains("Cannot fingerprint"),
        "{failure}"
    );
}

#[test]
fn deferred_updates_preserve_other_arguments_and_original_functions() {
    let source = r"---- MODULE Updates ----
EXTENDS Naturals
VARIABLES f,i
Init == f=[n \in Nat |-> <<n, n>>] /\ i=0
Next == f'=[f EXCEPT ![0][1]=@+1] /\ i'=i+1
View == i
Inv == f[0] = <<i,0>> /\ f[1] = <<1,1>> /\ i < 2
====";
    let report = run(
        source,
        "INIT Init NEXT Next VIEW View INVARIANT Inv",
        LIMITS,
    );
    assert_eq!(report.trace.len(), 3, "{report:?}");
    assert!(
        report.trace[2].contains("EXCEPT ![0] = <<2, 0>>"),
        "{report:?}"
    );
    assert_eq!(
        report.failure.as_deref(),
        Some("Invariant Inv is violated.")
    );
}

#[test]
fn deferred_work_respects_deadlines_and_nesting_limits() {
    let source = r"---- MODULE Chain ----
EXTENDS Naturals
VARIABLES s,i
Init == s=Nat /\ i=0
Next == s'={n \in s : n # 1000001} /\ i'=i+1
View == i
Inv == 0 \in s
====";
    let config = "INIT Init NEXT Next VIEW View INVARIANT Inv";
    let failure = check(
        &read(source, &|_| None).unwrap(),
        &parse_config(config).unwrap(),
        Limits {
            max_states: 1000,
            ..LIMITS
        },
    )
    .unwrap_err();
    assert!(
        failure.to_string().contains("Deferred value nesting"),
        "{failure}"
    );
    let expensive = source
        .replace("s=Nat", r"s=[n \in Nat |-> \A k \in 1..2147483647 : k=k]")
        .replace(r"0 \in s", "s[0]");
    let report = run(
        &expensive,
        config,
        Limits {
            time_limit: Some(Duration::from_millis(10)),
            ..LIMITS
        },
    );
    assert_eq!(
        report.failure.as_deref(),
        Some("Incomplete: time limit reached"),
        "{report:?}"
    );
}

#[test]
fn imported_selectors_are_resolved_before_shared_modules_are_exported() {
    let config = parse_config("").unwrap();
    for imports in ["Inner, Wrapper", "Wrapper, Inner"] {
        for index in [1, 2] {
            let source = format!("---- MODULE Root ----\nEXTENDS {imports}\n====");
            let specification = read(&source, &|name| match name {
                "Inner" => Some("---- MODULE Inner ----\nPick == <<TRUE,FALSE>>\n====".to_owned()),
                "Wrapper" => Some(format!(
                    "---- MODULE Wrapper ----\nM == INSTANCE Inner\nASSUME M!Pick!{index}\n===="
                )),
                _ => None,
            })
            .unwrap();
            let report = check(&specification, &config, LIMITS).unwrap();
            assert_eq!(
                report.failure.is_some(),
                index == 2,
                "{imports} {index} {report:?}"
            );
        }
    }
}

#[test]
fn deferred_captures_and_shared_updates_have_bounded_expansion() {
    let source = r"---- MODULE Shared ----
EXTENDS Naturals
VARIABLES f,i
Init == f=[n \in Nat |-> n] /\ i=0
Next == (\E old \in {f} : f'=[n \in Nat |-> old[n]]) /\ i'=i+1
View == i
Inv == i < 10000 \/ f[0]=0
====";
    let config = "INIT Init NEXT Next VIEW View INVARIANT Inv";
    let failure = check(
        &read(source, &|_| None).unwrap(),
        &parse_config(config).unwrap(),
        LIMITS,
    )
    .unwrap_err();
    assert!(
        failure.to_string().contains("Deferred value nesting"),
        "{failure}"
    );
    let shared = source
        .replace(
            r"(\E old \in {f} : f'=[n \in Nat |-> old[n]])",
            "f'=[f EXCEPT ![0]=f, ![1]=f]",
        )
        .replace(r"i < 10000 \/ f[0]=0", "i < 35");
    let report = run(&shared, config, LIMITS);
    assert_eq!(report.trace.len(), 36);
    assert!(report.trace[35].contains("deferred value omitted"));
}

#[test]
fn constant_theorems_are_evaluated_through_ordinary_property_definitions() {
    let source = r"---- MODULE ConstantFact ----
VARIABLE flag
Init == flag = TRUE
Next == flag' = ~flag
Spec == Init /\ [][Next]_flag
THEOREM Truth == TRUE
THEOREM Wrong == FALSE
Good == Truth
Bad == Wrong
Prop == [](flag \/ ~flag) /\ Good
Fails == [](flag \/ ~flag) /\ Bad
Direct == [](flag \/ ~flag) /\ Truth
====";
    let specification = read(source, &|_| None).unwrap();
    for name in ["Good", "Prop"] {
        let report = run(
            source,
            &format!("SPECIFICATION Spec PROPERTY {name}"),
            LIMITS,
        );
        assert!(report.failure.is_none(), "{report:?}");
    }
    for (name, reason) in [
        ("Bad", "equal to FALSE"),
        ("Fails", "Bad is false"),
        ("Truth", "theorem"),
        ("Direct", "theorem"),
    ] {
        let config = parse_config(&format!("SPECIFICATION Spec PROPERTY {name}")).unwrap();
        let failure = check(&specification, &config, LIMITS).unwrap_err();
        assert!(failure.to_string().contains(reason), "{failure}");
    }
}

#[test]
fn higher_order_properties_check_the_supplied_operator() {
    let source = include_str!("../../../tasks/tla/regressions/HigherAction.tla");
    let configuration = include_str!("../../../tasks/tla/regressions/HigherAction.cfg");
    let failed = run(source, configuration, LIMITS);
    assert_eq!(
        failed.failure.as_deref(),
        Some("Action property operator is violated.")
    );
    assert_eq!(failed.trace, ["flag = TRUE", "flag = FALSE"]);
    let valid = source.replace(
        "Pass(condition) == condition",
        "Pass(condition) == []<>(flag \\/ ~flag)",
    );
    assert!(run(&valid, configuration, LIMITS).failure.is_none());
}

#[test]
fn theorem_aliases_preserve_runtime_dependent_invariants() {
    let module = r#"---- MODULE ObservedFact ----
EXTENDS TLC
VARIABLE x
Init == x=TRUE
Next == x'=~x
THEOREM AtStart == TLCGet("level") = 0
Inv == AtStart
Inline == TLCGet("level") = 0
===="#;
    for name in ["Inv", "Inline"] {
        let report = run(
            module,
            &format!("INIT Init NEXT Next INVARIANT {name}"),
            LIMITS,
        );
        assert_eq!(report.trace, ["x = TRUE"]);
        assert_eq!(
            report.failure,
            Some(format!("Invariant {name} is violated."))
        );
    }
}

#[test]
fn scheduled_checks_and_rewards_require_defined_nullary_operators() {
    let source = include_str!("../../../tasks/tla/regressions/RuntimeHooks.tla");
    let spec = read(source, &|_| None).unwrap();
    for directive in ["_PERIODIC", "_RL_REWARD"] {
        for (name, message) in [
            ("Absent", "not defined"),
            ("NeedsArg", "not to take any argument"),
        ] {
            let config = parse_config(&format!("INIT Init NEXT Next {directive} {name}")).unwrap();
            let error = check(&spec, &config, LIMITS).unwrap_err();
            assert!(error.to_string().contains(message), "{error}");
        }
    }
    let config = include_str!("../../../tasks/tla/regressions/RuntimeHooks.cfg");
    let report = run(source, config, LIMITS);
    assert_eq!(report.printed, Vec::<String>::new());
    assert!(report.failure.is_none());
    assert_eq!(report.distinct, 3);
}

#[test]
fn let_instances_use_the_local_body_but_follow_overrides_in_nested_calls() {
    let module = include_str!("../../../tasks/tla/regressions/LetOverride.tla");
    let original = include_str!("../../../tasks/tla/regressions/OriginalBody.tla");
    let spec = read(module, &|name| {
        (name == "OriginalBody").then(|| original.to_owned())
    })
    .unwrap();
    for assignment in [
        "Read <- [OriginalBody] Always",
        "Read = [OriginalBody] TRUE",
    ] {
        let config = format!("INIT Init NEXT Next INVARIANT Scope CONSTANTS {assignment}");
        let report = check(&spec, &parse_config(&config).unwrap(), LIMITS).unwrap();
        assert_eq!(report.distinct, 2, "{report:?}");
        assert!(report.failure.is_none(), "{report:?}");
        let config =
            parse_config(&config.replace("INVARIANT Scope", "INVARIANT Original")).unwrap();
        let report = check(&spec, &config, LIMITS).unwrap();
        assert_eq!(report.trace, ["x = FALSE"]);
    }
}

#[test]
fn initial_errors_keep_the_counts_at_the_failing_stage() {
    use earnest_tla_evaluator::{InvariantPolicy, Violation, check_with_progress};
    let specification = read(
        include_str!("../../../tasks/tla/regressions/InitialDiagnostics.tla"),
        &|_| None,
    )
    .unwrap();
    for (options, generated, distinct) in [
        ("INIT Bad NEXT Next", 0, 0),
        ("INIT Init NEXT Next INVARIANT Wrong", 1, 1),
        ("INIT Init NEXT Next INVARIANT Invalid", 2, 2),
        ("INIT Init NEXT Next CONSTRAINT Invalid", 2, 1),
    ] {
        let configuration = parse_config(options).unwrap();
        let report = check_with_progress(
            &specification,
            &configuration,
            InvariantPolicy::Stop,
            LIMITS,
        )
        .unwrap();
        assert!(matches!(
            report.violation,
            Some(Violation::InitialEvaluationError)
        ));
        assert_eq!(
            (
                report.generated,
                report.distinct,
                report.remaining,
                report.depth
            ),
            (generated, distinct, distinct, usize::from(generated > 0))
        );
        if options.contains("INVARIANT") {
            assert_eq!(report.trace, [format!("x = {generated}")]);
        }
        assert_eq!(
            report.evaluation_error,
            check(&specification, &configuration, LIMITS).err()
        );
    }
}

#[test]
fn universal_actions_resume_each_binding_in_order() {
    let report = run(
        include_str!("../../../tasks/tla/regressions/UniversalActions.tla"),
        include_str!("../../../tasks/tla/regressions/UniversalActions.cfg"),
        LIMITS,
    );
    assert_eq!(report.failure, None);
    assert_eq!((report.generated, report.distinct), (3, 2));
}

#[test]
fn universal_predicates_stream_and_short_circuit_before_binding_a_variable() {
    let report = run(
        r"---- MODULE Stream ----
EXTENDS Naturals
VARIABLE x
Init == (\A i \in 1..100000 : i > 0) /\ x = 0
Next == (\A i \in 1..100000 : i = i) /\ (\A j \in 1..1000000000 : j = 0) /\ x' = x
====",
        "INIT Init NEXT Next CHECK_DEADLOCK FALSE",
        LIMITS,
    );
    assert_eq!(report.failure, None);
    assert_eq!((report.generated, report.distinct), (1, 1));
}

#[test]
fn flat_and_nested_guards_resume_without_growing_the_stack() {
    let report = run(
        r"---- MODULE Guards ----
EXTENDS Naturals
VARIABLE x
Init == /\ \A i \in 1..100 : LET P == i>0 IN P
        /\ \A i,j \in 1..100 : IF i+j>0 THEN TRUE ELSE x=1
        /\ x=0
Next == /\ \A i \in 1..100 : i=0 \/ i>0
        /\ \A i \in 1..100 : \A j \in 1..100 : i+j > 0
        /\ \A i \in 1..100 : i>0 \/ i=0
        /\ \A i \in 1..100 : \E j \in {0,1} : j=0
        /\ \A i \in 1..100 : i=100 => x'=x
====",
        "INIT Init NEXT Next",
        LIMITS,
    );
    assert_eq!(report.failure, None);
    assert_eq!((report.generated, report.distinct), (2, 1));
}

#[test]
fn universal_actions_keep_each_alternative_and_reject_invalid_tuple_domains() {
    let specification = r"---- MODULE Choices ----
EXTENDS Naturals
VARIABLE x
Init == x=0
Next == (\A i \in 1..3 : i>0 \/ i<4) /\ x'=x
Bad == (\A <<a,b>> \in {<<1,2>>, <<1,2,3>>} : FALSE) /\ x'=x
====";
    let report = run(specification, "INIT Init NEXT Next", LIMITS);
    assert_eq!((report.generated, report.distinct), (9, 1));
    let parsed = read(specification, &|_| None).unwrap();
    let config = parse_config("INIT Init NEXT Bad CHECK_DEADLOCK FALSE").unwrap();
    assert!(
        check(&parsed, &config, LIMITS)
            .unwrap_err()
            .to_string()
            .contains("tuple of 2 names")
    );
}

#[test]
fn universal_branch_order_and_enabled_searches_are_independent() {
    let report = run(
        r"---- MODULE BranchOrder ----
EXTENDS Naturals, TLC
VARIABLE x
Init == x=0
Guard == ENABLED ((\A k \in 1..2 : k>0) /\ x'=x)
Next == (\A i \in 1..2 : \E j \in 1..2 : PrintT(<<i,j>>) /\ Guard) /\ x'=x
====",
        "INIT Init NEXT Next",
        LIMITS,
    );
    assert_eq!((report.generated, report.distinct), (5, 1));
    assert_eq!(
        report.printed,
        [
            "<<1, 1>>", "<<2, 1>>", "<<2, 2>>", "<<1, 2>>", "<<2, 1>>", "<<2, 2>>"
        ]
    );
}

#[test]
fn deferred_choices_keep_recursive_overrides_bounded_and_siblings_independent() {
    let specification = read(
        r"---- MODULE OverrideChoices ----
EXTENDS Naturals
VARIABLE x
Init == x=0
Step == x'=1
ReStep == FALSE \/ Step
Stay == x'=x
Next == \A i \in 1..100 : Step
====",
        &|_| None,
    )
    .unwrap();
    let limits = Limits {
        time_limit: Some(Duration::from_secs(1)),
        ..LIMITS
    };
    let configuration = parse_config("INIT Init NEXT Next CONSTANT Step <- ReStep").unwrap();
    let failure = check(&specification, &configuration, limits).unwrap_err();
    assert!(failure.to_string().contains("override"));
    let configuration = parse_config("INIT Init NEXT Next CONSTANT Step <- Stay").unwrap();
    let report = check(&specification, &configuration, limits).unwrap();
    assert_eq!(report.failure, None);
    assert_eq!((report.generated, report.distinct), (2, 1));
}

#[test]
fn a_safety_counterexample_must_extend_to_a_behavior_of_the_specification() {
    let source = include_str!("../../../tasks/tla/divergences/Restricted.tla");
    for specification in ["Spec", "Fair"] {
        for property in ["Start", "Safe", "Later"] {
            let configuration = format!("SPECIFICATION {specification} PROPERTY {property}");
            let report = run(source, &configuration, LIMITS);
            assert_eq!(report.failure, None, "{configuration}");
            assert_eq!(report.distinct, 2);
        }
    }
    for property in ["Start", "Safe", "Later"] {
        let configuration = format!("SPECIFICATION Base PROPERTY {property}");
        let report = run(source, &configuration, LIMITS);
        assert!(report.failure.is_some());
        assert_eq!(report.trace[0], "x = 0");
    }
}

#[test]
fn two_state_initial_invariant_and_action_properties_respect_eventuality_premises() {
    let sets = ["{}", "{0}", "{1}", "{0,1}"];
    for initial in 1..4 {
        for left in 0..4 {
            for right in 0..4 {
                let reachable = initial
                    | if initial & 1 != 0 { left } else { 0 }
                    | if initial & 2 != 0 { right } else { 0 };
                for goal in 0..4 {
                    let source = format!(
                        r"---- MODULE Future ----
VARIABLE x
Init == x \in {}
Next == x' \in IF x=0 THEN {} ELSE {}
Spec == Init /\ [][Next]_x /\ <>(x \in {})
Start == x=1
Safe == [](x=1)
Stay == [][FALSE]_x
====",
                        sets[initial], sets[left], sets[right], sets[goal]
                    );
                    let starts_bad = initial & 1 != 0 && (left | 1) & goal != 0;
                    let visits_bad =
                        starts_bad || reachable & goal != 0 && reachable & 1 != 0 && right & 1 != 0;
                    let changes = reachable & goal != 0
                        && (initial & 1 != 0 && left & 2 != 0
                            || initial & 2 != 0 && right & 1 != 0);
                    for (property, violated) in [
                        ("Start", starts_bad),
                        ("Safe", visits_bad),
                        ("Stay", changes),
                    ] {
                        let config =
                            format!("SPECIFICATION Spec PROPERTY {property} CHECK_DEADLOCK FALSE");
                        let report = run(&source, &config, LIMITS);
                        assert_eq!(report.failure.is_some(), violated, "{source} {property}");
                        if violated {
                            assert!(matches!(
                                report.violation,
                                Some(earnest_tla_evaluator::Violation::Temporal(_))
                            ));
                            let trace: Vec<usize> = report
                                .trace
                                .iter()
                                .map(|state| match state.as_str() {
                                    "x = 0" => 1,
                                    "x = 1" => 2,
                                    _ => panic!("invalid state {state}"),
                                })
                                .collect();
                            assert_ne!(initial & trace[0], 0);
                            assert!(trace.iter().any(|state| state & goal != 0));
                            for edge in trace.windows(2) {
                                let successors = if edge[0] == 1 { left } else { right };
                                assert_ne!((successors | edge[0]) & edge[1], 0);
                            }
                            match property {
                                "Start" => assert_eq!(trace[0], 1),
                                "Safe" => assert!(trace.contains(&1)),
                                _ => assert!(trace.windows(2).any(|edge| edge[0] != edge[1])),
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn temporal_assumptions_do_not_bypass_quantifier_expansion_limits() {
    let text = r"---- MODULE LargePremise ----
EXTENDS Naturals
VARIABLE x
Init == x=0
Next == x'=x
Spec == Init /\ [][Next]_x /\ <>(x=0)
Wide == \A i \in 1..1000000000 : [](x # i)
Nested == <>(\E i \in 1..100 : \A j \in 1..100 : [](x # i+j))
====";
    let specification = read(text, &|_| None).unwrap();
    for property in ["Wide", "Nested"] {
        let configuration =
            parse_config(&format!("SPECIFICATION Spec PROPERTY {property}")).unwrap();
        let error = check(&specification, &configuration, LIMITS).unwrap_err();
        assert!(error.to_string().contains("Too many"), "{error}");
    }
}

#[test]
fn temporal_conditions_only_evaluate_the_selected_state_branch() {
    let source = include_str!("../../../tasks/tla/divergences/Branches.tla");
    for property in ["Safe", "Lazy", "Guard", "Switch", "Cover"] {
        let report = run(
            source,
            &format!("SPECIFICATION Spec PROPERTY {property}"),
            LIMITS,
        );
        assert_eq!(report.failure, None, "{property}");
        assert_eq!(report.distinct, 2);
    }
    let report = run(source, "SPECIFICATION Spec PROPERTY Wrong", LIMITS);
    let start = report.loop_start.unwrap();
    assert_eq!(report.trace[0], "x = 0");
    assert!(report.trace[start..].iter().all(|state| state == "x = 1"));
    let parsed = read(source, &|_| None).unwrap();
    let config = parse_config("SPECIFICATION Spec PROPERTY Partial").unwrap();
    let failure = check(&parsed, &config, LIMITS).unwrap_err();
    assert!(failure.to_string().contains("CASE with no conditions true"));
}

#[test]
fn temporal_guards_track_the_same_behavior_as_their_result() {
    let sets = ["{}", "{0}", "{1}", "{0,1}"];
    for initial in 1..4 {
        for left in 0..4 {
            for right in 0..4 {
                let reachable = initial
                    | if initial & 1 != 0 { left } else { 0 }
                    | if initial & 2 != 0 { right } else { 0 };
                for goal in 0..4 {
                    let source = format!(
                        r"---- MODULE Branch ----
VARIABLE x
Init == x \in {}
Next == x' \in IF x=0 THEN {} ELSE {}
Spec == Init /\ [][Next]_x
Goal == x \in {}
Once == <>Goal
Eventually == IF Once THEN TRUE ELSE FALSE
Never == CASE Once -> FALSE [] OTHER -> TRUE
Agree == IF Once THEN <>Goal ELSE []~Goal
Dual == CASE Once -> []~Goal [] OTHER -> <>Goal
====",
                        sets[initial], sets[left], sets[right], sets[goal]
                    );
                    for (property, violated) in [
                        ("Eventually", initial & !goal != 0),
                        ("Never", reachable & goal != 0),
                        ("Agree", false),
                        ("Dual", true),
                    ] {
                        let configuration =
                            format!("SPECIFICATION Spec PROPERTY {property} CHECK_DEADLOCK FALSE");
                        let report = run(&source, &configuration, LIMITS);
                        assert_eq!(report.failure.is_some(), violated, "{source} {property}");
                        if violated {
                            assert!(matches!(
                                report.violation,
                                Some(earnest_tla_evaluator::Violation::Temporal(_))
                            ));
                            let visits = report.trace.iter().any(|state| {
                                if state == "x = 0" {
                                    goal & 1 != 0
                                } else {
                                    goal & 2 != 0
                                }
                            });
                            match property {
                                "Eventually" => assert!(!visits),
                                "Never" => assert!(visits),
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn boxed_state_guards_restrict_both_ends_of_every_generated_step() {
    let source = include_str!("../../../tasks/tla/divergences/StateGuard.tla");
    let configuration = include_str!("../../../tasks/tla/divergences/StateGuard.cfg");
    let report = run(source, configuration, LIMITS);
    assert_eq!(report.failure, None);
    assert_eq!((report.generated, report.distinct), (6, 2));
    let failure = run(source, "SPECIFICATION Spec PROPERTY Reaches", LIMITS);
    assert_eq!(failure.trace, ["x = 0"]);
    assert_eq!(failure.loop_start, Some(0));
    let negated = source.replace("Bound(2)", "~<>(x>=2)");
    assert_eq!(
        run(&negated, "SPECIFICATION Spec PROPERTY Stable", LIMITS).failure,
        None
    );
}

#[test]
fn a_state_guard_can_disable_a_fair_extension_of_a_finite_prefix() {
    let source = r"---- MODULE RestrictFair ----
VARIABLE x
Init == x \in {0,1}
Next == x'=2
Spec == Init /\ [][Next]_x /\ [](x # 2) /\ WF_x(Next)
Never == [](x=3)
====";
    let report = run(
        source,
        "SPECIFICATION Spec PROPERTY Never CHECK_DEADLOCK FALSE",
        LIMITS,
    );
    assert_eq!(report.failure, None);
    assert_eq!((report.generated, report.distinct), (2, 2));
}

#[test]
fn fairness_over_the_same_instantiated_action_preserves_the_first_safety_violation() {
    let inner = r"---- MODULE Moving ----
VARIABLE x
Next == x'=1
Spec == x=0 /\ [][Next]_x /\ WF_x(Next)
Safe == [](x=0)
====";
    let source = r"---- MODULE Imported ----
VARIABLE y
INSTANCE Moving WITH x <- y
====";
    let model = read(source, &|name| (name == "Moving").then(|| inner.to_owned())).unwrap();
    let configuration = parse_config("SPECIFICATION Spec PROPERTY Safe").unwrap();
    let report = check(&model, &configuration, LIMITS).unwrap();
    assert_eq!((report.generated, report.distinct), (2, 2));
    assert_eq!(report.trace, ["y = 0", "y = 1"]);
    assert!(matches!(
        report.violation,
        Some(earnest_tla_evaluator::Violation::Invariant(_))
    ));
}

#[test]
fn a_temporal_branch_error_needs_a_behavior_that_selects_it() {
    let source = r"---- MODULE GuardedFailure ----
EXTENDS Naturals
VARIABLE x
Next == x'=1
Base == x=0 /\ [][Next]_x
Fair == Base /\ WF_x(Next)
Forced == IF <>(x=1) THEN TRUE ELSE 1 \div x = 1
Selected == CASE <>(x=1) -> TRUE [] OTHER -> 1 \div x = 1
Nested == IF x=0 THEN <>(x=0) ELSE IF 1 \div 0 = 0 THEN [](x=1) ELSE [](x=0)
====";
    let model = read(source, &|_| None).unwrap();
    for property in ["Forced", "Selected", "Nested"] {
        let config = parse_config(&format!("SPECIFICATION Fair PROPERTY {property}")).unwrap();
        assert_eq!(
            check(&model, &config, LIMITS).unwrap().failure,
            None,
            "{property}"
        );
    }
    for property in ["Forced", "Selected"] {
        let config = parse_config(&format!("SPECIFICATION Base PROPERTY {property}")).unwrap();
        let error = check(&model, &config, LIMITS).unwrap_err();
        assert!(error.to_string().contains("second argument"), "{error}");
    }
}

#[test]
fn nested_temporal_identity_guards_do_not_duplicate_their_operands() {
    use std::fmt::Write;
    let mut source = String::from(
        "---- MODULE Identities ----\nVARIABLE x\nInit == x=0\nNext == x'=x\nG0 == <>(x=0)\n",
    );
    for i in 1..=24 {
        writeln!(source, "G{i} == IF G{} THEN TRUE ELSE FALSE", i - 1).unwrap();
    }
    source.push_str("====");
    assert_eq!(
        run(&source, "INIT Init NEXT Next PROPERTY G24", LIMITS).failure,
        None
    );
}

#[test]
fn a_boxed_state_guard_can_exclude_the_only_successor() {
    let report = run(
        include_str!("../../../tasks/tla/regressions/Restrict.tla"),
        include_str!("../../../tasks/tla/regressions/Restrict.cfg"),
        LIMITS,
    );
    assert!(matches!(
        report.violation,
        Some(earnest_tla_evaluator::Violation::Deadlock)
    ));
    assert_eq!((report.generated, report.distinct), (1, 1));
    assert_eq!(report.trace, ["x = 0"]);
}

#[test]
fn temporal_case_without_other_needs_an_uncovered_behavior_to_fail() {
    let source = include_str!("../../../tasks/tla/divergences/Coverage.tla");
    let model = read(source, &|_| None).unwrap();
    let result = |spec: &str, property: &str| {
        let config = parse_config(&format!("SPECIFICATION {spec} PROPERTY {property}")).unwrap();
        check(&model, &config, LIMITS)
    };
    for property in [
        "Covered", "Partial", "Late", "Invalid", "Nested", "Temporal", "Hidden",
    ] {
        assert_eq!(
            result("Fair", property).unwrap().failure,
            None,
            "{property}"
        );
    }
    assert_eq!(result("Base", "Covered").unwrap().failure, None);
    assert_eq!(result("Complete", "Safe").unwrap().failure, None);
    let uncovered = result("Premise", "Safe").unwrap_err();
    assert!(
        uncovered.to_string().contains("no conditions true"),
        "{uncovered}"
    );
    for property in ["Partial", "Late", "Masked"] {
        let problem = result("Base", property).unwrap_err();
        assert!(
            problem.to_string().contains("no conditions true"),
            "{problem}"
        );
    }
    for property in ["Invalid", "Nested", "Temporal", "Hidden"] {
        let problem = result("Base", property).unwrap_err();
        assert!(problem.to_string().contains("second argument"), "{problem}");
    }
    assert!(result("Fair", "Violated").unwrap().violation.is_some());
}

#[test]
fn a_qualified_operator_takes_instance_arguments_before_its_own() {
    let source = include_str!("../../../tasks/tla/regressions/QualifiedOperator.tla");
    let model = read(source, &|name| match name {
        "QualifiedLeaf" => {
            Some(include_str!("../../../tasks/tla/regressions/QualifiedLeaf.tla").to_owned())
        }
        "QualifiedMiddle" => {
            Some(include_str!("../../../tasks/tla/regressions/QualifiedMiddle.tla").to_owned())
        }
        _ => None,
    })
    .unwrap();
    assert_eq!(model.operator_level("Read"), Some(1));
    let cfg = parse_config(include_str!(
        "../../../tasks/tla/regressions/QualifiedOperator.cfg"
    ))
    .unwrap();
    let report = check(&model, &cfg, LIMITS).unwrap();
    assert_eq!(report.trace, ["x = 0", "x = 1"]);
    assert!(
        matches!(report.violation,Some(earnest_tla_evaluator::Violation::Invariant(ref name)) if name=="Zero")
    );
}

#[test]
fn trace_is_the_sequence_of_states_on_the_selected_path() {
    let report = run(
        include_str!("../../../tasks/tla/regressions/History.tla"),
        include_str!("../../../tasks/tla/regressions/History.cfg"),
        LIMITS,
    );
    assert!(
        matches!(report.violation,Some(earnest_tla_evaluator::Violation::Invariant(ref name)) if name=="Stop")
    );
    assert_eq!(report.trace.len(), 4);
    for (step, state) in report.trace.iter().enumerate() {
        assert_eq!(state.matches("root |-> 2").count(), step + 1);
        assert!(!state.contains("root |-> 1"));
    }
    let report = run(
        include_str!("../../../tasks/tla/divergences/Prefix.tla"),
        include_str!("../../../tasks/tla/divergences/Prefix.cfg"),
        LIMITS,
    );
    assert_eq!(report.failure, None);
    assert_eq!((report.generated, report.distinct), (4, 4));
}

#[test]
fn trace_requires_a_fully_assigned_state() {
    let model = read(
        r"---- MODULE Partial ----
EXTENDS TLCExt,Sequences
VARIABLE x
Init == Len(Trace) = 1 /\ x = 0
Next == UNCHANGED x
====",
        &|_| None,
    )
    .unwrap();
    let config = parse_config("INIT Init NEXT Next").unwrap();
    let error = check(&model, &config, LIMITS).unwrap_err();
    assert!(
        error.to_string().contains("variable x undefined"),
        "{error}"
    );
}

#[test]
fn trace_uses_the_target_level_in_guards_and_primed_expressions() {
    let source = r"---- MODULE HistoryLevel ----
EXTENDS TLCExt, Sequences, Naturals
VARIABLE x
Init == x=0
Next == x'=1 /\ Len(Trace')=2
Guarded == Init /\ [][x'=x+1]_x /\ [](Len(Trace)=x+1)
Inv == x=0
Stutter == UNCHANGED x
Live == []<>(Len(Trace)=1)
====";
    for config in ["INIT Init NEXT Next", "SPECIFICATION Guarded"] {
        let report = run(
            source,
            &format!("{config} INVARIANT Inv CHECK_DEADLOCK FALSE"),
            LIMITS,
        );
        assert_eq!(report.trace, ["x = 0", "x = 1"], "{config}");
    }
    let model = read(source, &|_| None).unwrap();
    let config = parse_config("INIT Init NEXT Stutter PROPERTY Live").unwrap();
    let error = check(&model, &config, LIMITS).unwrap_err();
    assert!(
        error.to_string().contains("Trace needs a predecessor path"),
        "{error}"
    );
}

#[test]
fn a_function_bound_can_request_trace_without_another_reference() {
    let source = r"---- MODULE HistoryBounds ----
EXTENDS TLCExt, Sequences, Naturals
VARIABLE x
Init == x=0
Next == x'=1
F[i \in 1..Len(Trace)] == i
Inv == F[x+1]=x+1
====";
    let report = run(source, "INIT Init NEXT Next INVARIANT Inv", LIMITS);
    assert_eq!(report.failure, None);
    assert_eq!(report.distinct, 2);
}

#[test]
fn simulation_runs_only_the_chosen_transition_after_the_draw() {
    let module = r#"---- MODULE OnStep ----
EXTENDS Naturals, TLC, TLCExt
VARIABLE x
Init == x = 0 /\ TLCGet("config").mode # ""
Next == /\ x' \in {1,2}
        /\ TLCDefer(PrintT("superseded"))
        /\ TLCDefer(PrintT(<<x,x',TLCGet("level")>>))
===="#;
    let configuration = "INIT Init NEXT Next";
    let exhaustive = run(module, configuration, LIMITS);
    assert!(exhaustive.failure.is_none());
    assert_eq!(exhaustive.printed, Vec::<String>::new());
    let report = run(
        module,
        configuration,
        Limits {
            strategy: Strategy::SimulateTraces {
                traces: 2,
                depth: 3,
                seed: 1,
            },
            ..LIMITS
        },
    );
    assert!(report.failure.is_none());
    assert_eq!(report.generated, 13);
    assert_eq!(
        report.printed,
        [
            "<<0, 2, 1>>",
            "<<2, 2, 2>>",
            "<<2, 1, 3>>",
            "<<0, 1, 1>>",
            "<<1, 1, 2>>",
            "<<1, 2, 3>>"
        ]
    );
}

#[test]
fn deferred_effects_keep_their_bindings_and_skip_rejected_states() {
    let module = r"---- MODULE Pick ----
EXTENDS Naturals, TLC, TLCExt
VARIABLE x
ASSUME TLCSet(42, 0)
Init == x = 0
Remember(i) == TLCDefer(TLCSet(42, i))
Next == /\ TLCGet(42) = x
        /\ \E i \in {1,2} : /\ Remember(i)
                              /\ x' = i
Allowed == x < 2
====";
    let report = run(
        module,
        "INIT Init NEXT Next CONSTRAINT Allowed",
        Limits {
            strategy: Strategy::Simulate { depth: 3, seed: 1 },
            ..LIMITS
        },
    );
    assert!(report.failure.is_none(), "{:?}", report.failure);
    assert_eq!(report.generated, 7);
    assert_eq!(report.trace, ["x = 0", "x = 1", "x = 1", "x = 1"]);
}

#[test]
fn state_constraints_defer_in_the_context_of_the_selected_child() {
    let module = r#"---- MODULE Child ----
EXTENDS Naturals, TLC, TLCExt, Sequences
VARIABLE x
Init == x = 0
Next == x' = x + 1
C == x=0 \/ TLCDefer(PrintT(<<x,TLCGet("level"),Len(Trace)>>))
===="#;
    let report = run(
        module,
        "INIT Init NEXT Next CONSTRAINT C",
        Limits {
            strategy: Strategy::Simulate { depth: 3, seed: 1 },
            ..LIMITS
        },
    );
    assert!(report.failure.is_none());
    assert_eq!(
        report.printed,
        ["<<1, 2, 2>>", "<<2, 3, 3>>", "<<3, 4, 4>>"]
    );
}

#[test]
fn a_deferred_expression_before_the_branch_follows_the_selected_successor() {
    let module = include_str!("../../../tasks/tla/divergences/Early.tla");
    let configuration = include_str!("../../../tasks/tla/divergences/Early.cfg");
    let limits = Limits {
        strategy: Strategy::Simulate { depth: 1, seed: 1 },
        ..LIMITS
    };
    let report = run(module, configuration, limits);
    assert_eq!(report.printed, ["2"]);
    assert_eq!(report.trace, ["x = 0", "x = 2"]);
}

#[test]
fn rejected_and_disabled_branches_cannot_schedule_a_deferred_error() {
    let module = r#"---- MODULE Reject ----
EXTENDS TLC, TLCExt
VARIABLE x
Init == x=0
Bad == TLCDefer(Assert(FALSE, "wrong branch"))
Next == /\ ENABLED (Bad /\ x' = 1)
        /\ ((Bad /\ FALSE) \/ (Bad /\ x'=1) \/ x'=2)
Allowed == x # 1
===="#;
    let limits = Limits {
        strategy: Strategy::Simulate { depth: 1, seed: 1 },
        ..LIMITS
    };
    let configuration = "INIT Init NEXT Next CONSTRAINT Allowed";
    let report = run(module, configuration, limits);
    assert!(report.failure.is_none());
    assert_eq!(report.trace, ["x = 0", "x = 2"]);
    let selected = module.replace("x # 1", "x # 2");
    let specification = read(&selected, &|_| None).expect("valid module");
    let config = parse_config(configuration).expect("valid configuration");
    let failure = check(&specification, &config, limits).expect_err("selected assertion must fail");
    assert!(failure.to_string().contains("wrong branch"), "{failure}");
}

#[test]
fn initial_temporal_errors_precede_successor_invariants() {
    use earnest_tla_evaluator::{InvariantPolicy, Violation, check_with_progress};
    let text = include_str!("../../../tasks/tla/regressions/InitialTemporal.tla");
    let specification = read(text, &|_| None).unwrap();
    let configuration = parse_config(include_str!(
        "../../../tasks/tla/regressions/InitialTemporal.cfg"
    ))
    .unwrap();
    let report = check_with_progress(
        &specification,
        &configuration,
        InvariantPolicy::Stop,
        LIMITS,
    )
    .unwrap();
    assert!(matches!(
        report.violation,
        Some(Violation::InitialEvaluationError)
    ));
    assert_eq!(
        (
            report.generated,
            report.distinct,
            report.remaining,
            report.depth
        ),
        (2, 2, 2, 1)
    );
    assert_eq!(report.trace, ["x = 1"]);
    assert!(report.failure.unwrap().contains("identifier x"));
    let safe = run(
        text,
        "SPECIFICATION Spec PROPERTY Guarded INVARIANT Invariant",
        LIMITS,
    );
    assert_eq!(
        safe.failure.as_deref(),
        Some("Invariant Invariant is violated.")
    );
}

#[test]
fn temporal_probes_keep_cached_strings_in_their_own_intern_table() {
    let module = include_str!("../../../tasks/tla/regressions/PrefixCache.tla");
    for limit in [0, 1025] {
        let source = module.replace("1025", &limit.to_string());
        let report = run(
            &source,
            "INIT Init NEXT Next PROPERTY P",
            Limits {
                max_states: 1100,
                ..LIMITS
            },
        );
        assert_eq!(report.failure.as_deref(), Some("Property P is violated."));
        assert!(report.loop_start.is_some());
    }
}

#[test]
fn initial_action_branches_do_not_mask_state_evaluation_errors() {
    let text = r"---- MODULE TwoArms ----
EXTENDS Naturals
VARIABLE x
Init == x=0
Next == x'=x+1
Inv == x=0
A == [](<>(1 \div x = 0) /\ [][x'=x]_x)
B == []([][x'=x]_x /\ <>(1 \div x = 0))
====";
    let specification = read(text, &|_| None).unwrap();
    for name in ["A", "B"] {
        let configuration = parse_config(&format!(
            "INIT Init NEXT Next PROPERTY {name} INVARIANT Inv"
        ))
        .unwrap();
        let error =
            check(&specification, &configuration, LIMITS).expect_err("initial division by zero");
        assert!(error.to_string().contains("second argument"), "{error}");
    }
}

#[test]
fn simulation_trace_carries_each_selected_action_and_its_arguments() {
    let text = r#"---- MODULE Show ----
EXTENDS TLC, TLCExt, Naturals, Sequences
VARIABLE x
Init == x=0
Inc(n) == /\ x'=x+n
          /\ PrintT(Trace'[Len(Trace')]._action.context.n)
Next == \/ Inc(1)
        \/ Inc(2)
C == /\ Trace[1]._action.name = "Init"
     /\ Trace[1]._action.location.beginLine = 4
     /\ \A i \in 2..Len(Trace) :
           /\ Trace[i]._action.name = "Inc"
           /\ Trace[i]._action.location.beginLine = 5
           /\ Trace[i]._action.location.endLine = 6
           /\ Trace[i]._action.parameters = <<"n">>
           /\ Trace[i].x = Trace[i-1].x + Trace[i]._action.context.n
===="#;
    let report = run(
        text,
        "INIT Init NEXT Next CONSTRAINT C",
        Limits {
            strategy: Strategy::Simulate { depth: 2, seed: 1 },
            ..LIMITS
        },
    );
    assert_eq!(report.failure, None);
    assert_eq!(report.printed, ["2", "1"]);
    assert_eq!(report.trace, ["x = 0", "x = 2", "x = 3"]);
}

#[test]
fn simulation_metadata_does_not_force_an_unused_register_write() {
    let source = r"---- MODULE Unused ----
EXTENDS TLC, TLCExt, Sequences
VARIABLE x
ASSUME TLCSet(7,0)
Init == x=0 /\ Len(Trace)=1
Step(unused)==x'=1
Next == (LET P == TLCSet(7,1) IN Step(P)) \/ FALSE
Inv == TLCGet(7)=0
====";
    let report = run(
        source,
        "INIT Init NEXT Next INVARIANT Inv",
        Limits {
            strategy: Strategy::Simulate { depth: 1, seed: 1 },
            ..LIMITS
        },
    );
    assert_eq!(report.failure, None);
    assert_eq!(report.trace, ["x = 0", "x = 1"]);
}

#[test]
fn simulation_metadata_retains_nested_branch_names_and_call_sites() {
    let source = r#"---- MODULE Branch ----
EXTENDS TLC, TLCExt, Naturals
VARIABLE x
Init == x=0
Group == x'=1 \/ x'=2
Step(a,b) == x'=1
Nested == Group \/ FALSE
Mixed == Step(x,42)
Inline == /\ x=0
          /\ [][x'=x+1]_x
Names == x=0 \/ PrintT(<<Trace[2]._action.name, Trace[2]._action.location.beginLine,
                         Trace[2]._action.location.endColumn, "context" \in DOMAIN Trace[2]._action>>)
===="#;
    for (specification, expected) in [
        ("INIT Init NEXT Nested", r#"<<"Group", 5, 13, FALSE>>"#),
        ("INIT Init NEXT Mixed", r#"<<"Step", 8, 19, FALSE>>"#),
        (
            "SPECIFICATION Inline",
            r#"<<"UnnamedAction", 10, 22, FALSE>>"#,
        ),
    ] {
        let report = run(
            source,
            &format!("{specification} CONSTRAINT Names"),
            Limits {
                strategy: Strategy::Simulate { depth: 1, seed: 1 },
                ..LIMITS
            },
        );
        assert_eq!(report.failure, None);
        assert_eq!(report.printed, [expected]);
    }
}

#[test]
fn primed_simulation_aliases_show_the_selected_successor_action() {
    let text = r"---- MODULE AliasStep ----
EXTENDS TLC, TLCExt, Naturals, Sequences
VARIABLE x
Init == x=0
Inc(n) == x'=x+n
Next == \/ Inc(1)
        \/ Inc(2)
Alias == [n |-> Trace'[Len(Trace')]._action.context.n]
====";
    let report = run(
        text,
        "INIT Init NEXT Next ALIAS Alias",
        Limits {
            strategy: Strategy::Simulate { depth: 2, seed: 1 },
            ..LIMITS
        },
    );
    assert_eq!(report.trace, ["n = 2", "n = 1", "n = 1"]);
}

#[test]
fn simulation_trace_retains_finite_stuttering_steps() {
    let report = run(
        include_str!("../../../tasks/tla/divergences/Repeated.tla"),
        include_str!("../../../tasks/tla/divergences/Repeated.cfg"),
        Limits {
            strategy: Strategy::Simulate { depth: 2, seed: 1 },
            ..LIMITS
        },
    );
    assert_eq!(report.failure, None);
    assert_eq!(report.trace, ["x = 0", "x = 0", "x = 0"]);
}

#[test]
fn captured_actions_follow_arguments_through_quantified_callers() {
    let report = run(
        include_str!("../../../tasks/tla/regressions/ActionContext.tla"),
        include_str!("../../../tasks/tla/regressions/ActionContext.cfg"),
        LIMITS,
    );
    assert_eq!(
        report.failure.as_deref(),
        Some("Invariant Inv is violated.")
    );
    assert_eq!(report.postcondition_errors, Vec::<String>::new());
}

#[test]
fn unchanged_observes_the_successor_level_in_generators_and_constraints() {
    let specification = r#"---- MODULE Same ----
EXTENDS TLC
VARIABLE x
Init == x=0
Next == x'=1
Same == UNCHANGED <<x=x,TLCGet("level")>>
Guarded == Next /\ Same
===="#;
    for config in [
        "INIT Init NEXT Next ACTION_CONSTRAINT Same",
        "INIT Init NEXT Guarded",
    ] {
        let report = run(
            specification,
            config,
            Limits {
                strategy: Strategy::Simulate { depth: 1, seed: 1 },
                ..LIMITS
            },
        );
        assert_eq!(report.failure.as_deref(), Some("Deadlock reached"));
        assert_eq!(report.trace, ["x = 0"]);
    }
}

#[test]
fn simulation_reports_selected_actions_and_completed_trace_lengths() {
    let report = run(
        include_str!("../../../tasks/tla/regressions/SimMetrics.tla"),
        "INIT Init NEXT Next INVARIANT Inv",
        Limits {
            strategy: Strategy::SimulateTraces {
                traces: 2,
                depth: 3,
                seed: 1,
            },
            ..LIMITS
        },
    );
    assert_eq!(report.failure, None);
    assert_eq!(report.generated, 7);
}

#[test]
fn simulation_counts_candidates_globally_and_selected_actions_per_trace() {
    let text = r#"---- MODULE Multi ----
EXTENDS TLC, Naturals
VARIABLE x
Init == x=0
Next == x' \in {x+1,x+2}
Stats == TLCGet("stats")
C == PrintT(<<x,Stats.generated,Stats.traces,Stats.behavior.actions,TLCGet("action").name>>)
===="#;
    let report = run(
        text,
        "INIT Init NEXT Next CONSTRAINT C",
        Limits {
            strategy: Strategy::SimulateTraces {
                traces: 2,
                depth: 2,
                seed: 1,
            },
            ..LIMITS
        },
    );
    assert_eq!(report.failure, None);
    assert_eq!(
        report.printed,
        [
            r#"<<0, 1, 0, [], "Init">>"#,
            r#"<<1, 2, 1, [Next |-> 1], "Next">>"#,
            r#"<<2, 3, 1, [Next |-> 1], "Next">>"#,
            r#"<<3, 4, 1, [Next |-> 2], "Next">>"#,
            r#"<<4, 5, 1, [Next |-> 2], "Next">>"#,
            r#"<<1, 6, 2, [Next |-> 1], "Next">>"#,
            r#"<<2, 7, 2, [Next |-> 1], "Next">>"#,
            r#"<<2, 8, 2, [Next |-> 2], "Next">>"#,
            r#"<<3, 9, 2, [Next |-> 2], "Next">>"#,
        ]
    );
}

#[test]
fn model_checking_uses_the_unknown_action_descriptor() {
    let text = r#"---- MODULE Unknown ----
EXTENDS TLC
VARIABLE x
Unknown == TLCGet("action") = [name |-> "UnnamedAction",
              location |-> [module |-> "--TLA+ BUILTINS--", beginLine |-> 0,
                            endLine |-> 0, beginColumn |-> 0, endColumn |-> 0]]
ASSUME Unknown
Init == x = 0
Next == UNCHANGED x
===="#;
    let report = run(text, "INIT Init NEXT Next INVARIANT Unknown", LIMITS);
    assert_eq!(report.failure, None);
}

#[test]
fn reading_levels_and_trace_counts_does_not_force_unused_operands() {
    let source = r#"---- MODULE Cheap ----
EXTENDS TLC, Naturals
VARIABLE x
Init == x=0
Ignore(v) == x'=1
Next == Ignore(\A i \in 1..1000000000 : i=i)
Inv == TLCGet("level")>0
===="#;
    for predicate in [r#"TLCGet("level")>0"#, r#"TLCGet("stats").generated>0"#] {
        let report = run(
            &source.replace(r#"TLCGet("level")>0"#, predicate),
            "INIT Init NEXT Next INVARIANT Inv",
            Limits {
                strategy: Strategy::Simulate { depth: 1, seed: 1 },
                time_limit: Some(Duration::from_secs(2)),
                ..LIMITS
            },
        );
        assert_eq!(report.failure, None);
        assert_eq!(report.generated, 2);
    }
}

#[test]
fn unchanged_action_names_compare_the_two_distinct_actions() {
    let source = r#"---- MODULE Names ----
EXTENDS TLC
VARIABLE x
Init == x=0
Next == x'=1
Same == UNCHANGED TLCGet("action").name
===="#;
    let report = run(
        source,
        "INIT Init NEXT Next ACTION_CONSTRAINT Same",
        Limits {
            strategy: Strategy::Simulate { depth: 1, seed: 1 },
            ..LIMITS
        },
    );
    assert_eq!(report.failure.as_deref(), Some("Deadlock reached"));
}

#[test]
fn simulation_samples_each_constant_action_branch_with_its_parameters() {
    let source = r#"---- MODULE Multiple ----
EXTENDS TLC, Naturals
VARIABLE x
Init == x=0
Pair(n) == x'=n \/ x'=n+1
Forward(n) == Pair(n)
Next == Forward(1) \/ Pair(2)
A == TLCGet("action")
C == IF x=0 THEN TRUE ELSE PrintT(<<x,A.name,A.context.n,A.location.beginColumn>>)
===="#;
    for action in [r"Forward(1) \/ Pair(2)", r"\E i \in {1,2}: Forward(i)"] {
        let report = run(
            &source.replace(r"Forward(1) \/ Pair(2)", action),
            "INIT Init NEXT Next CONSTRAINT C",
            Limits {
                strategy: Strategy::SimulateTraces {
                    traces: 2,
                    depth: 3,
                    seed: 1,
                },
                ..LIMITS
            },
        );
        assert_eq!(report.failure, None);
        assert_eq!(report.generated, 7);
        assert_eq!(
            report.printed,
            [
                r#"<<3, "Pair", 2, 20>>"#,
                r#"<<1, "Pair", 1, 12>>"#,
                r#"<<1, "Pair", 1, 12>>"#,
                r#"<<2, "Pair", 1, 20>>"#,
                r#"<<1, "Pair", 1, 12>>"#,
                r#"<<1, "Pair", 1, 12>>"#,
            ]
        );
    }
}

#[test]
fn simulation_keeps_state_dependent_calls_as_one_action() {
    let source = r#"---- MODULE Dynamic ----
EXTENDS TLC, Naturals
VARIABLE x
Init == x=0
Pair(n) == x'=n \/ x'=n+1
Next == Pair(x)
Inv == TLCGet("level")=1 \/ TLCGet("action").name="Pair"
===="#;
    for config in ["INIT Init NEXT Next", "INIT Init NEXT Next INVARIANT Inv"] {
        let report = run(
            source,
            config,
            Limits {
                strategy: Strategy::SimulateTraces {
                    traces: 1,
                    depth: 1,
                    seed: 1,
                },
                ..LIMITS
            },
        );
        assert_eq!(report.failure, None);
        assert_eq!(report.generated, 3);
    }
}

#[test]
fn simulation_leaves_unselected_lazy_domains_unevaluated() {
    let source = r"---- MODULE Lazy ----
EXTENDS TLC
VARIABLE x
Init == x=0
Pick(s) == \E i \in s : x'=i
Next == (LET S == Print(777,{1}) IN Pick(S)) \/ x'=2
====";
    let report = run(
        source,
        "INIT Init NEXT Next",
        Limits {
            strategy: Strategy::SimulateTraces {
                traces: 1,
                depth: 1,
                seed: 1,
            },
            ..LIMITS
        },
    );
    assert_eq!(report.failure, None);
    assert_eq!(report.printed, Vec::<String>::new());
    assert_eq!(report.generated, 2);
}

#[test]
fn simulation_ignores_unrelated_bindings_when_sampling_a_local_action() {
    let source = r#"---- MODULE Scope ----
EXTENDS TLC, Naturals
VARIABLE x
Init == x=0
Pair(n) == x'=n \/ x'=n+1
Next == LET k == 1 IN Pair(k)
Inv == TLCGet("level") = 1 \/ TLCGet("action").context.n \in {1,2}
===="#;
    for action in [
        "LET k == 1 IN Pair(k)",
        "LET Unused == x IN Pair(1+0)",
        r"LET Unused == x IN (\E i \in {1,2}: Pair(i))",
    ] {
        let report = run(
            &source.replace("LET k == 1 IN Pair(k)", action),
            "INIT Init NEXT Next INVARIANT Inv",
            Limits {
                strategy: Strategy::SimulateTraces {
                    traces: 1,
                    depth: 1,
                    seed: 1,
                },
                ..LIMITS
            },
        );
        assert_eq!(report.failure, None);
        assert_eq!(report.generated, 2);
    }
}

#[test]
fn specification_actions_distinguish_bound_arguments_and_state_dependent_calls() {
    let module = include_str!("../../../tasks/tla/regressions/SpecBranches.tla");
    let report = run(module, "INIT Init NEXT Next CONSTRAINT Bound", LIMITS);
    assert_eq!(report.failure, None);
    assert_eq!(report.distinct, 4);
}

#[test]
fn specification_actions_use_disjunct_spans_for_nested_groups() {
    let source = r#"---- MODULE ActionSet ----
EXTENDS TLC, Naturals
VARIABLE x
Init == x=0
Group == x'=1 \/ x'=2
Next == Group \/ FALSE
Actions == TLCGet("spec").actions
ASSUME {<<a.name,a.location.beginColumn,a.location.endColumn>> : a \in Actions}
        = {<<"Group",10,13>>,<<"Group",18,21>>,<<"FALSE",18,22>>}
===="#;
    let report = run(source, "INIT Init NEXT Next", LIMITS);
    assert_eq!(report.failure, None);
    assert_eq!(report.distinct, 3);
}

#[test]
fn parenthesized_simulation_actions_belong_to_the_declared_action_set() {
    let source = r#"---- MODULE Wrapped ----
EXTENDS TLC
VARIABLE x
Init == x=0
Step(n) == ((x'=n))
Next == Step(1)
Get(k) == TLCGet(k)
Inv == x=0 \/ TLCGet("action") \in Get("spec").actions
===="#;
    let report = run(
        source,
        "INIT Init NEXT Next INVARIANT Inv",
        Limits {
            strategy: Strategy::SimulateTraces {
                traces: 1,
                depth: 1,
                seed: 1,
            },
            ..LIMITS
        },
    );
    assert_eq!(report.failure, None);
    assert_eq!(report.generated, 2);
}

#[test]
fn incomplete_successors_are_reported_without_becoming_reachable_states() {
    use earnest_tla_evaluator::{InvariantPolicy, check_with_progress};
    let source = include_str!("../../../tasks/tla/regressions/PartialSuccessor.tla");
    let specification = read(source, &|_| None).expect("valid module");
    let configuration = parse_config("INIT Init NEXT Next").expect("valid configuration");
    let report = check_with_progress(
        &specification,
        &configuration,
        InvariantPolicy::Stop,
        LIMITS,
    )
    .expect("report");
    assert_eq!(report.generated, 4);
    assert_eq!(report.distinct, 3);
    assert_eq!(report.remaining, 1);
    assert_eq!(report.depth, 3);
    assert_eq!(
        report.trace,
        [
            "/\\ x = 0\n/\\ y = 0\n/\\ z = 0",
            "/\\ x = 1\n/\\ y = 0\n/\\ z = 0",
            "/\\ x = 3\n/\\ y = null\n/\\ z = null",
        ]
    );
    assert_eq!(
        report.failure.as_deref(),
        Some(
            "Successor state is not completely specified by action Broken of the next-state relation. The following variables are not defined: y, z."
        )
    );
    assert_eq!(
        report.evaluation_error,
        check(&specification, &configuration, LIMITS).err()
    );
}

#[test]
fn enabled_accepts_a_partial_assignment_without_emitting_a_candidate() {
    let source = r"---- MODULE EnabledPartial ----
VARIABLES x,y
Init == x=0 /\ y=0
Next == UNCHANGED <<x,y>>
Inv == ENABLED (x'=1)
====";
    let report = run(source, "INIT Init NEXT Next INVARIANT Inv", LIMITS);
    assert_eq!(report.failure, None);
    assert_eq!(report.generated, 2);
    assert_eq!(report.distinct, 1);
}

#[test]
fn incomplete_successor_names_depend_on_action_decomposition() {
    let source = r"---- MODULE Missing ----
VARIABLES x,y
Init == x=0 /\ y=0
Bad(n) == x'=n
Choice(n) == Bad(n) \/ Bad(1)
Next == Body
====";
    let config = parse_config("INIT Init NEXT Next").expect("valid configuration");
    for (body, subject) in [
        (
            r"\E i \in {1,2}: Bad(i)",
            "action Bad of the next-state relation",
        ),
        (r"\/ Bad(1)", "the next-state action"),
        ("Choice(x)", "the next-state action"),
        (
            r"Choice(x) \/ Bad(1)",
            "action Choice of the next-state relation",
        ),
    ] {
        let specification = read(&source.replace("Body", body), &|_| None).expect("valid module");
        let error = check(&specification, &config, LIMITS).expect_err("unassigned variable");
        assert_eq!(
            error.to_string(),
            format!(
                "Error: Successor state is not completely specified by {subject}. The following variable is not defined: y."
            )
        );
    }
}

#[test]
fn terminal_only_simulation_preserves_levels_across_deferred_actions() {
    let source = r#"---- MODULE Levels ----
EXTENDS Naturals,TLC,TLCExt
VARIABLE x
Init == x=0
Step == /\ x'=x+1
        /\ TLCDefer(TLCSet(4,TLCGet("level")))
Next == Step
Inv == x=0 \/ /\ x < 1000
              /\ TLCGet("level")=x+1
              /\ TLCGet("action").name="Step"
              /\ IF x=1 THEN TRUE ELSE TLCGet(4)=x-1
===="#;
    let report = run(
        source,
        "INIT Init NEXT Next INVARIANT Inv",
        Limits {
            strategy: Strategy::SimulateTraces {
                traces: 1,
                depth: 2_147_483_647,
                seed: 1,
            },
            max_states: 2000,
            ..LIMITS
        },
    );
    assert!(report.standalone_error);
    assert_eq!(report.trace, ["x = 1000"]);
    assert_eq!(report.generated, 1001);
    assert_eq!(report.distinct, 1000);
}

#[test]
fn terminal_only_simulation_keeps_history_when_the_model_reads_trace() {
    let source = r"---- MODULE History ----
EXTENDS Naturals,TLC,TLCExt,Sequences
VARIABLE x
Init == x=0
Next == x'=x+1
Inv == x<6 /\ Len(Trace)=x+1 /\ Trace[1].x=0 /\ Trace[x+1].x=x
====";
    let report = run(
        source,
        "INIT Init NEXT Next INVARIANT Inv",
        Limits {
            strategy: Strategy::SimulateTraces {
                traces: 1,
                depth: 2_147_483_647,
                seed: 1,
            },
            ..LIMITS
        },
    );
    assert_eq!(report.trace, ["x = 6"]);
    assert_eq!(report.generated, 7);
}

#[test]
fn simulation_projections_survive_path_compaction_and_trace_restarts() {
    let source = include_str!("../../../tasks/tla/regressions/ProjectedSimulation.tla");
    for (depth, generated, failure) in [
        (2_147_483_647, 6, Some("Invariant Inv is violated.")),
        (4, 9, None),
    ] {
        let report = run(
            source,
            "INIT Init NEXT Next PROPERTY P VIEW V INVARIANT Inv",
            Limits {
                strategy: Strategy::SimulateTraces {
                    traces: 2,
                    depth,
                    seed: 1,
                },
                ..LIMITS
            },
        );
        assert_eq!(report.failure.as_deref(), failure);
        assert_eq!(report.generated, generated);
        assert_eq!(report.distinct, 2);
    }
}

#[test]
fn samples_do_not_materialize_large_record_and_function_spaces() {
    let source = r"---- MODULE Draw ----
EXTENDS TLC, Randomization, Naturals, FiniteSets
VARIABLE x
Init == x=0
Next == UNCHANGED x
Records == [first:1..1000000, second:1..1000000, third:1..1000000, fourth:1..1000000]
Giant == (1..4) \X (1..1000000000)
Functions == [1..100 -> BOOLEAN]
Nested == [f:Functions, g:[1..4 -> Giant]]
Keys == [[a:1..3] -> BOOLEAN]
Wide == [a: SUBSET (1..31), b:{0}]
Check(S,Pool) == Cardinality(S)=7 /\ S \subseteq Pool
Inv == /\ Check(RandomSubset(7,Records),Records)
       /\ Check(RandomSubset(7,Functions),Functions)
       /\ Check(RandomSubset(7,Giant),Giant)
       /\ Check(RandomSubset(7,Nested),Nested)
       /\ Check(RandomSubset(7,Keys),Keys)
       /\ Check(RandomSubset(7,Wide),Wide)
       /\ RandomSubset(1,[{} -> Nat])={<<>>}
       /\ RandomElement([({} \X Nat) -> {1}]) = <<>>
       /\ RandomElement([[Nat -> {}] -> {1}]) = <<>>
       /\ RandomSubset(0,[field: SUBSET (1..64)])={}
====";
    let report = run(
        source,
        "INIT Init NEXT Next INVARIANT Inv",
        Limits {
            time_limit: Some(Duration::from_secs(2)),
            ..LIMITS
        },
    );
    assert_eq!(report.failure, None);
}

#[test]
fn large_function_draws_observe_deadlines_during_digit_generation() {
    let source = r"---- MODULE Slow ----
EXTENDS Randomization, Naturals, FiniteSets
VARIABLE x
Init == x=0
Next == UNCHANGED x
Inv == Cardinality(RandomSubset(1,[1..2147483647 -> {0}]))=1
====";
    let report = run(
        source,
        "INIT Init NEXT Next INVARIANT Inv",
        Limits {
            time_limit: Some(Duration::from_millis(10)),
            ..LIMITS
        },
    );
    assert_eq!(
        report.failure.as_deref(),
        Some("Incomplete: time limit reached")
    );
}

#[test]
fn partial_successors_preserve_the_path_and_counts_of_each_strategy() {
    use earnest_tla_evaluator::{InvariantPolicy, check_with_progress};
    let source = include_str!("../../../tasks/tla/regressions/PartialSuccessor.tla");
    let specification = read(source, &|_| None).expect("valid module");
    let configuration = parse_config("INIT Init NEXT Next").expect("valid configuration");
    let path = [
        "/\\ x = 0\n/\\ y = 0\n/\\ z = 0",
        "/\\ x = 1\n/\\ y = 0\n/\\ z = 0",
        "/\\ x = 3\n/\\ y = null\n/\\ z = null",
    ];
    for (strategy, generated, distinct, standalone) in [
        (Strategy::IterativeDeepening(4), 5, 3, false),
        (Strategy::Simulate { depth: 5, seed: 5 }, 2, 2, false),
        (
            Strategy::SimulateTraces {
                depth: 2_147_483_647,
                traces: 1,
                seed: 5,
            },
            2,
            2,
            true,
        ),
    ] {
        let report = check_with_progress(
            &specification,
            &configuration,
            InvariantPolicy::Stop,
            Limits { strategy, ..LIMITS },
        )
        .expect("report");
        assert_eq!(report.generated, generated);
        assert_eq!(report.distinct, distinct);
        assert_eq!(report.standalone_error, standalone);
        assert_eq!(
            report.trace,
            if standalone { &path[2..] } else { &path[..] }
        );
        assert_eq!(
            report.evaluation_error,
            check(
                &specification,
                &configuration,
                Limits { strategy, ..LIMITS }
            )
            .err()
        );
        assert!(
            report
                .failure
                .as_deref()
                .is_some_and(|reason| reason.contains("action Broken"))
        );
    }
}

#[test]
fn invariant_diagnostics_do_not_expand_the_frontier() {
    use earnest_tla_evaluator::{InvariantPolicy, check_with_progress};
    let source = include_str!("../../../tasks/tla/divergences/InvariantReplay.tla");
    let specification = read(source, &|_| None).expect("valid module");
    for next in ["Single", "Branching"] {
        for invariant in ["Compare", "Divide", "Check", "Membership", "FirstOnly"] {
            let config = parse_config(&format!("INIT Init NEXT {next} INVARIANT {invariant}"))
                .expect("valid configuration");
            let report =
                check_with_progress(&specification, &config, InvariantPolicy::Stop, LIMITS)
                    .expect("search result");
            assert!(report.evaluation_error.is_some());
            assert_eq!(report.trace, ["x = 0", "x = 1"]);
            assert_eq!(
                (report.generated, report.distinct, report.remaining),
                (2, 2, 0)
            );
        }
    }
}

#[test]
fn power_set_sampling_preserves_the_requested_cardinality_past_machine_size() {
    let source = r"---- MODULE PowerSample ----
EXTENDS TLC, Randomization, Naturals, FiniteSets
VARIABLE x
Init == x=0
Next == UNCHANGED x
Pool == SUBSET (1..100)
Check(S) == Cardinality(S)=33 /\ S \subseteq Pool
Inv == /\ Check(RandomSubset(33,Pool))
       /\ RandomElement(Pool) \in Pool
       /\ RandomSetOfSubsets(3,0,1..100)={{}}
       /\ RandomSetOfSubsets(3,100,1..100)={1..100}
       /\ RandomSetOfSubsets(1,0,{})={{}}
       /\ RandomSetOfSubsets(1000000,20,1..20)={1..20}
       /\ RandomSetOfSubsets(0,0,1..3)={}
====";
    let report = run(source, "INIT Init NEXT Next INVARIANT Inv", LIMITS);
    assert_eq!(report.failure, None);
}

#[test]
fn sparse_subset_draws_check_deadlines_even_when_no_element_is_chosen() {
    let source = r"---- MODULE SparseSample ----
EXTENDS Randomization, Naturals
VARIABLE x
Init == x=0
Next == UNCHANGED x
Inv == RandomSetOfSubsets(3,1,1..2147483647) # {}
====";
    let report = run(
        source,
        "INIT Init NEXT Next INVARIANT Inv",
        Limits {
            time_limit: Some(Duration::from_millis(10)),
            ..LIMITS
        },
    );
    assert_eq!(
        report.failure.as_deref(),
        Some("Incomplete: time limit reached")
    );
}

#[test]
fn specification_metadata_separates_fairness_premises_from_properties() {
    let source = include_str!("../../../tasks/tla/regressions/SpecBounds.tla");
    for (specification, predicate) in [("Spec", "One"), ("Direct", "Two"), ("Named", "AliasCheck")]
    {
        let report = run(
            source,
            &format!("SPECIFICATION {specification} POSTCONDITION {predicate}"),
            LIMITS,
        );
        assert_eq!(report.failure, None);
        assert_eq!(report.failed_postconditions, Vec::<String>::new());
        assert_eq!(report.postcondition_errors, Vec::<String>::new());
        assert_eq!((report.generated, report.distinct), (21, 5));
    }
}

#[test]
fn specification_actions_keep_correlated_tuple_bindings() {
    let source = include_str!("../../../tasks/tla/regressions/SpecBindings.tla");
    for (action, count) in [
        ("Shared", 4),
        ("Negative", 3),
        ("Tup", 3),
        ("Ranges", 4),
        ("Empty", 1),
    ] {
        let report = run(
            source,
            &format!("INIT Init NEXT {action} POSTCONDITION Check{action}"),
            LIMITS,
        );
        assert_eq!(
            report.failure.as_deref(),
            (action == "Empty").then_some("Deadlock reached")
        );
        assert_eq!(report.failed_postconditions, Vec::<String>::new());
        assert_eq!(report.postcondition_errors, Vec::<String>::new());
        assert_eq!(report.distinct, count);
    }
}

#[test]
fn specification_domains_use_the_local_infix_definition() {
    let source = include_str!("../../../tasks/tla/regressions/SpecOperators.tla");
    let config = include_str!("../../../tasks/tla/regressions/SpecOperators.cfg");
    let report = run(source, config, LIMITS);
    assert_eq!(report.failure, None);
    assert_eq!((report.generated, report.distinct), (13, 4));
}

#[test]
fn non_boolean_constraints_keep_the_candidate_out_of_the_state_graph() {
    use earnest_tla_evaluator::{EvaluationFailure, InvariantPolicy, check_with_progress};
    let source = include_str!("../../../tasks/tla/regressions/PredicateValues.tla");
    let specification = read(source, &|_| None).unwrap();
    for (directive, generated, distinct, remaining) in [
        ("CONSTRAINT AlwaysBad", 1, 0, 0),
        ("CONSTRAINT BadFunction", 1, 0, 0),
        ("INVARIANT AlwaysBad", 1, 1, 1),
        ("CONSTRAINT Later", 2, 1, 0),
        ("ACTION_CONSTRAINT Edge", 2, 1, 0),
        ("INVARIANT Later", 2, 2, 0),
    ] {
        let configuration = parse_config(&format!("INIT Init NEXT Next {directive}")).unwrap();
        let report = check_with_progress(
            &specification,
            &configuration,
            InvariantPolicy::Stop,
            LIMITS,
        )
        .unwrap();
        assert!(matches!(
            report.evaluation_error,
            Some(EvaluationFailure::ExpectedBoolean(_))
        ));
        assert_eq!(report.trace, &["x = 0", "x = 1"][..generated]);
        assert_eq!(
            (report.generated, report.distinct, report.remaining),
            (generated, distinct, remaining)
        );
        assert_eq!(
            report.evaluation_error,
            check(&specification, &configuration, LIMITS).err()
        );
    }
}

#[test]
fn simulation_keeps_diagnostics_for_non_boolean_predicates() {
    use earnest_tla_evaluator::{EvaluationFailure, InvariantPolicy, check_with_progress};
    let source = include_str!("../../../tasks/tla/regressions/PredicateValues.tla");
    let specification = read(source, &|_| None).unwrap();
    for (directive, generated, states) in [
        ("CONSTRAINT AlwaysBad", 1, 1),
        ("CONSTRAINT BadFunction", 1, 1),
        ("INVARIANT AlwaysBad", 1, 1),
        ("CONSTRAINT Later", 2, 1),
        ("ACTION_CONSTRAINT Edge", 2, 1),
        ("INVARIANT Later", 2, 2),
    ] {
        let configuration = parse_config(&format!("INIT Init NEXT Next {directive}")).unwrap();
        let limits = Limits {
            strategy: Strategy::SimulateTraces {
                depth: 5,
                seed: 1,
                traces: 1,
            },
            ..LIMITS
        };
        let report = check_with_progress(
            &specification,
            &configuration,
            InvariantPolicy::Stop,
            limits,
        )
        .unwrap();
        assert!(matches!(
            report.evaluation_error,
            Some(EvaluationFailure::ExpectedBoolean(_))
        ));
        assert_eq!(report.trace, &["x = 0", "x = 1"][..states]);
        assert_eq!(report.generated, generated);
        assert_eq!(
            report.evaluation_error,
            check(&specification, &configuration, limits).err()
        );
    }
}

#[test]
fn missing_spans_do_not_discard_a_constraint_error_or_its_candidate() {
    use earnest_tla_evaluator::{EvaluationFailure, InvariantPolicy, check_with_progress};
    let mut specification = read(
        include_str!("../../../tasks/tla/regressions/PredicateValues.tla"),
        &|_| None,
    )
    .unwrap();
    specification.root.spans.clear();
    let configuration = parse_config("INIT Init NEXT Next CONSTRAINT AlwaysBad").unwrap();
    for strategy in [
        LIMITS.strategy,
        Strategy::SimulateTraces {
            depth: 5,
            seed: 1,
            traces: 1,
        },
    ] {
        let report = check_with_progress(
            &specification,
            &configuration,
            InvariantPolicy::Stop,
            Limits { strategy, ..LIMITS },
        )
        .unwrap();
        assert!(matches!(
            report.evaluation_error,
            Some(EvaluationFailure::ExpectedBoolean(_))
        ));
        assert_eq!(report.trace, ["x = 0"]);
        assert_eq!(report.generated, 1);
    }
}

#[test]
fn composition_keeps_deferred_updates_on_their_own_transition() {
    for (next, expected) in [
        (r"(x'=1 /\ Later) \cdot (x'=2)", "<<0, 1>>"),
        (r"(x'=1) \cdot (x'=2 /\ Later)", "<<1, 2>>"),
        (r"(x'=1) \cdot (x'=2 /\ Later) \cdot (x'=3)", "<<1, 2>>"),
        (r"x'=2 /\ ((x'=1) \cdot (x'=2 /\ Later))", "<<1, 2>>"),
        (r"x'=2 /\ ((x'=1 /\ Later) \cdot (x'=2))", "<<0, 1>>"),
        (r"(x'=1 /\ (TLCDefer(PrintT(x)))') \cdot (x'=2)", "1"),
        (r"(x'=1) \cdot (x'=2 /\ (TLCDefer(PrintT(x)))')", "2"),
        (r"Later /\ ((x'=1) \cdot (x'=2))", "<<0, 2>>"),
    ] {
        let module = format!(
            r"---- MODULE Compose ----
EXTENDS TLC, TLCExt
VARIABLE x
Init == x=0
Later == TLCDefer(PrintT(<<x,x'>>))
Next == {next}
===="
        );
        let report = run(
            &module,
            "INIT Init NEXT Next",
            Limits {
                strategy: Strategy::SimulateTraces {
                    traces: 1,
                    depth: 1,
                    seed: 1,
                },
                ..LIMITS
            },
        );
        assert_eq!(report.printed, [expected], "{next}");
    }
}

#[test]
fn composition_matches_every_pair_of_boolean_relations() {
    use earnest_tla_evaluator::SpecificationEvaluator;
    use earnest_tla_values::Value;
    let sets = ["{}", "{FALSE}", "{TRUE}", "BOOLEAN"];
    let relation = |mask: usize| {
        format!(
            r"x' \in IF x THEN {} ELSE {}",
            sets[mask >> 2],
            sets[mask & 3]
        )
    };
    let edge = |mask: usize, from: usize, to: usize| mask & (1 << (2 * from + to)) != 0;
    let configuration = parse_config("INIT Init NEXT Next").unwrap();
    for left in 0..16 {
        for right in 0..16 {
            let source = format!(
                r"---- MODULE Relation ----
VARIABLE x
Init == x \in BOOLEAN
Left == {}
Right == {}
Next == Left \cdot Right
Possible == ENABLED Next
====",
                relation(left),
                relation(right)
            );
            let specification = read(&source, &|_| None).unwrap();
            let mut evaluator =
                SpecificationEvaluator::new(&specification, &configuration).unwrap();
            let states = evaluator.initial_states().unwrap();
            assert_eq!(states.len(), 2);
            for (from, current) in states.iter().enumerate() {
                assert!(matches!(current.values(), [Value::Boolean(bit)] if *bit == (from == 1)));
                let successors = evaluator.next_states(current).unwrap();
                let mut enabled = false;
                for (to, target) in states.iter().enumerate() {
                    let count = (0..2)
                        .filter(|&middle| edge(left, from, middle) && edge(right, middle, to))
                        .count();
                    enabled |= count > 0;
                    assert_eq!(
                        successors
                            .iter()
                            .filter(|state| state.values()[0].equals(&target.values()[0]).unwrap())
                            .count(),
                        count,
                        "{source} {from} to {to}"
                    );
                    assert_eq!(
                        evaluator
                            .evaluate_in_transition("Next", current, target)
                            .unwrap()
                            .equals(&Value::Boolean(true))
                            .unwrap(),
                        count > 0,
                        "{source} {from} to {to}"
                    );
                }
                assert_eq!(
                    evaluator
                        .evaluate_in_state("Possible", current)
                        .unwrap()
                        .equals(&Value::Boolean(true))
                        .unwrap(),
                    enabled,
                    "{source} {from}"
                );
            }
        }
    }
}

#[test]
fn composition_preserves_the_outer_traversal_and_endpoint() {
    let source = r"---- MODULE Compose ----
EXTENDS Naturals
VARIABLE x
Init == x=0
Next == (\A i \in 1..500 : ((x'=0) \cdot TRUE)) /\ x'=1
====";
    let report = run(source, "INIT Init NEXT Next", LIMITS);
    assert_eq!((report.generated, report.distinct), (3, 2));
    assert!(report.failure.is_none());
}

#[test]
fn composition_uses_the_instance_variable_in_the_middle_state() {
    let inner = r"---- MODULE Inner ----
VARIABLE x
Next == (x'=1) \cdot (UNCHANGED x)
====";
    let outer = r"---- MODULE Outer ----
VARIABLE z
M == INSTANCE Inner WITH x <- z
Init == z=0
Next == M!Next
Safe == z=0
====";
    let specification = read(outer, &|name| (name == "Inner").then(|| inner.to_owned())).unwrap();
    let configuration = parse_config("INIT Init NEXT Next INVARIANT Safe").unwrap();
    let report = check(&specification, &configuration, LIMITS).unwrap();
    assert_eq!(report.trace, ["z = 0", "z = 1"]);
}

#[test]
fn composition_quantifies_separate_middle_values_before_substitution() {
    let report = run(
        include_str!("../../../tasks/tla/divergences/Middle.tla"),
        include_str!("../../../tasks/tla/divergences/Middle.cfg"),
        LIMITS,
    );
    assert!(report.failure.is_none());
    assert_eq!((report.generated, report.distinct), (2, 1));

    let outer = include_str!("../../../tasks/tla/divergences/Joined.tla");
    let inner = include_str!("../../../tasks/tla/divergences/Split.tla");
    let configuration =
        parse_config(include_str!("../../../tasks/tla/divergences/Joined.cfg")).unwrap();
    let load = |name: &str| (name == "Split").then(|| inner.to_owned());
    let specification = read(outer, &load).unwrap();
    let report = check(&specification, &configuration, LIMITS).unwrap();
    assert_eq!(report.trace, ["z = 0", "z = 1"]);
    let distributed = outer.replace("M!Step", r"M!Left \cdot M!Right");
    let specification = read(&distributed, &load).unwrap();
    let report = check(&specification, &configuration, LIMITS).unwrap();
    assert_eq!(report.failure.as_deref(), Some("Deadlock reached"));
    assert_eq!(report.generated, 1);
}

#[test]
fn sequences_over_an_empty_set_have_one_element() {
    let source = include_str!("../../../tasks/tla/divergences/EmptySequenceSet.tla");
    let configuration = include_str!("../../../tasks/tla/divergences/EmptySequenceSet.cfg");
    for alphabet in [
        "{}",
        "2..1",
        r"{1} \ {1}",
        r"{1} \cap {2}",
        r"{} \X Nat",
        "[a : {}]",
        "[Nat -> {}]",
        r"{n \in Nat : FALSE}",
        "UNION {}",
        r"{} \cup {}",
        r"Nat \cap {}",
        r"({} \X Nat) \cup (Nat \X {})",
    ] {
        let module = source.replace("Empty == Seq({})", &format!("Empty == Seq({alphabet})"));
        let report = run(&module, configuration, LIMITS);
        assert!(report.failure.is_none(), "{alphabet}: {report:?}");
        assert_eq!((report.generated, report.distinct), (2, 1));
    }
    for alphabet in ["{1}", "Nat", "SUBSET {}", "[{} -> {}]"] {
        let module = source.replace("Empty == Seq({})", &format!("Empty == Seq({alphabet})"));
        let specification = read(&module, &|_| None).unwrap();
        let config = parse_config(configuration).unwrap();
        let error = check(&specification, &config, LIMITS).unwrap_err();
        assert!(error.to_string().contains("not enumerable"), "{error}");
    }
}

#[test]
fn sequence_intersections_and_inclusion_follow_the_alphabets() {
    let report = run(
        include_str!("../../../tasks/tla/divergences/SequenceRelations.tla"),
        include_str!("../../../tasks/tla/divergences/SequenceRelations.cfg"),
        LIMITS,
    );
    assert!(report.failure.is_none(), "{report:?}");
    assert_eq!((report.generated, report.distinct), (2, 1));
}
