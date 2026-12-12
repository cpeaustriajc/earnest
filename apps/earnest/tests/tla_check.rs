//! Checks native TLA+ verdicts, configuration selection and exit codes.

use std::fs;

use assert_cmd::Command;
use predicates::str::contains;

#[test]
fn checks_module_with_sibling_or_explicit_configuration() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("Switch.tla");
    fs::write(
        &module,
        r"---- MODULE Switch ----
VARIABLE on
Init == on = FALSE
Next == on' = ~on
Off == ~on
====",
    )
    .expect("write module");
    fs::write(
        module.with_extension("cfg"),
        "INIT Init NEXT Next INVARIANT Off",
    )
    .expect("write configuration");
    let alternative = directory.path().join("other.cfg");
    let check = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_earnest"));
        command.arg("check").arg(&module);
        command
    };
    check().assert().code(1).stdout(contains(
        "Invariant Off is violated.\nState 1:\non = FALSE\nState 2:\non = TRUE",
    ));
    fs::write(&alternative, "INIT Init NEXT Next").expect("write alternative");
    check()
        .arg("--config")
        .arg(&alternative)
        .assert()
        .success()
        .stdout(contains(
            "Passed\n3 states generated, 2 distinct states found",
        ));
    fs::write(&alternative, "INIT Init").expect("omit next action");
    check()
        .arg("--config")
        .arg(&alternative)
        .assert()
        .code(2)
        .stderr(contains("No next state actions"));
}

#[test]
fn loads_a_module_from_an_extra_library() {
    let directory = tempfile::tempdir().expect("test folder");
    let library = tempfile::tempdir().expect("library folder");
    fs::write(
        library.path().join("Defaults.tla"),
        "---- MODULE Defaults ----\nStart == 0\n====",
    )
    .expect("write library");
    let module = directory.path().join("Example.tla");
    fs::write(&module, "---- MODULE Example ----\nEXTENDS Defaults\nVARIABLE x\nInit == x = Start\nNext == UNCHANGED x\n====").expect("write module");
    fs::write(module.with_extension("cfg"), "INIT Init NEXT Next").expect("write configuration");
    Command::new(env!("CARGO_BIN_EXE_earnest"))
        .arg("check")
        .arg(module)
        .arg("--library")
        .arg(library.path())
        .assert()
        .success()
        .stdout(contains("Passed"));
}

#[test]
fn native_tlc_checks_witnesses_before_deduplication() {
    let directory = tempfile::tempdir().expect("test folder");
    fs::write(
        directory.path().join("Cycle.tla"),
        r#"---- MODULE Cycle ----
EXTENDS TLC, _Possible
VARIABLE flag
Init == flag = FALSE
Next == flag' = ~flag
Off == ~flag
Reset == flag /\ ~flag'
Counts == _Counts["Off"] = 2 /\ _Counts["Reset"] = 1 /\ TLCGet("diameter") = 2
===="#,
    )
    .expect("write module");
    let configuration = directory.path().join("sample.cfg");
    fs::write(
        &configuration,
        "INIT Init NEXT Next _POSSIBLE Off Reset POSTCONDITION Counts",
    )
    .expect("write configuration");
    let mut command = Command::new(env!("CARGO_BIN_EXE_tlc"));
    command
        .current_dir(directory.path())
        .args(["-workers", "1", "-config", "sample", "Cycle"]);
    command.assert().success().stdout(contains(
        "3 states generated, 2 distinct states found, 0 states left on queue.",
    ));
    fs::write(&configuration, "INIT Init NEXT Next PROPERTY Reset").expect("invalid property");
    command
        .assert()
        .code(151)
        .stdout(contains("action-level formula"));
    fs::write(&configuration, "INIT Init NEXT Next INVARIANT Off").expect("violated invariant");
    Command::new(env!("CARGO_BIN_EXE_earnest"))
        .current_dir(directory.path())
        .args(["tlc", "-tool", "-config", "sample.cfg", "Cycle.tla"])
        .assert()
        .code(12)
        .stdout(contains(
            "@!@!@STARTMSG 2110:1 @!@!@\nInvariant Off is violated.",
        ));
}

#[test]
fn native_tlc_applies_updated_functions_over_infinite_domains() {
    let directory = tempfile::tempdir().expect("test folder");
    fs::write(
        directory.path().join("Updated.tla"),
        r"---- MODULE Updated ----
EXTENDS Naturals
VARIABLE flag
Init == flag = TRUE
Next == UNCHANGED flag
Mapping == [[index \in Nat |-> index] EXCEPT ![2] = @ + 1]
Correct == Mapping[2] = 3 /\ Mapping[4] = 4
====",
    )
    .expect("write module");
    fs::write(
        directory.path().join("Updated.cfg"),
        "INIT Init NEXT Next INVARIANT Correct",
    )
    .expect("write configuration");
    Command::new(env!("CARGO_BIN_EXE_tlc"))
        .current_dir(directory.path())
        .arg("Updated")
        .assert()
        .success();
}

#[test]
fn native_tlc_counts_products_without_materializing_them() {
    let directory = tempfile::tempdir().expect("test folder");
    fs::write(
        directory.path().join("Products.tla"),
        r"---- MODULE Products ----
EXTENDS Naturals, FiniteSets
ASSUME Cardinality((1..50000) \X (1..50000) \X {}) = 0
ASSUME Cardinality([1..50000 -> {1}]) = 1
ASSUME [Nat -> {}] = {}
ASSUME {<<>>} = [[first : Nat, second : {}] -> {1}]
====",
    )
    .expect("write module");
    fs::write(directory.path().join("Products.cfg"), "").expect("write configuration");
    Command::new(env!("CARGO_BIN_EXE_tlc"))
        .current_dir(directory.path())
        .arg("Products")
        .assert()
        .success()
        .stdout(contains("0 states generated"));
}

#[test]
fn counterexample_postconditions_preserve_the_primary_violation() {
    let directory = tempfile::tempdir().expect("test folder");
    fs::write(
        directory.path().join("TraceCheck.tla"),
        r"---- MODULE TraceCheck ----
EXTENDS TLCExt
VARIABLE flag
Init == flag = FALSE
Next == flag' = ~flag
Off == ~flag
TraceMatches == ToTrace(CounterExample) = <<[flag |-> FALSE], [flag |-> TRUE]>>
Wrong == ~TraceMatches
====",
    )
    .expect("write module");
    fs::write(
        directory.path().join("TraceCheck.cfg"),
        "INIT Init NEXT Next INVARIANT Off POSTCONDITION TraceMatches Wrong",
    )
    .expect("write configuration");
    Command::new(env!("CARGO_BIN_EXE_tlc"))
        .current_dir(directory.path())
        .arg("TraceCheck")
        .assert()
        .code(12)
        .stdout(contains("Invariant Off is violated."))
        .stdout(contains("Postcondition Wrong is false."))
        .stdout(contains("Postcondition ").count(1));
}

#[test]
fn checked_ranges_short_circuit_before_an_invalid_value() {
    let directory = tempfile::tempdir().expect("test folder");
    fs::write(
        directory.path().join("Bounds.tla"),
        r#"---- MODULE Bounds ----
EXTENDS Naturals
VARIABLES first, second
Init == first = 2 /\ second = "invalid"
Next == UNCHANGED <<first, second>>
Inside ==
    /\ first \in 0..1
    /\ second \in 0..1
Outside == ~Inside
===="#,
    )
    .expect("write module");
    fs::write(
        directory.path().join("Bounds.cfg"),
        "INIT Init NEXT Next INVARIANT Outside",
    )
    .expect("write configuration");
    let mut command = Command::new(env!("CARGO_BIN_EXE_tlc"));
    command.current_dir(directory.path()).arg("Bounds");
    command.assert().success();
    let module = directory.path().join("Bounds.tla");
    let source = fs::read_to_string(&module).expect("read module");
    fs::write(&module, source.replace("first = 2", "first = 1")).expect("enable second check");
    command
        .assert()
        .code(75)
        .stdout(contains("is in the integer interval 0..1"));
}

#[test]
fn transition_error_preserves_the_path() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("Broken.tla");
    fs::write(
        &module,
        r"---- MODULE Broken ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == x' = IF x = 0 THEN 1 ELSE 1 \div 0
====",
    )
    .expect("write module");
    fs::write(module.with_extension("cfg"), "INIT Init NEXT Next").expect("write configuration");
    Command::new(env!("CARGO_BIN_EXE_earnest"))
        .arg("check")
        .arg(module)
        .assert()
        .code(2)
        .stdout(contains("State 1:\nx = 0\nState 2:\nx = 1"))
        .stdout(contains("2 states generated, 2 distinct states found"));
}

#[test]
fn check_distinguishes_postcondition_errors_and_secondary_failures() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("Postconditions.tla");
    fs::write(
        &module,
        r"---- MODULE Postconditions ----
EXTENDS Naturals
VARIABLE x
Init == x = 0
Next == x' = 1
Zero == x = 0
Wrong == FALSE
Broken == (1 \div 0) = 0
====",
    )
    .expect("write module");
    let check = |options: &str| {
        fs::write(
            module.with_extension("cfg"),
            format!("INIT Init NEXT Next {options}"),
        )
        .expect("write configuration");
        Command::new(env!("CARGO_BIN_EXE_earnest"))
            .arg("check")
            .arg(&module)
            .assert()
    };
    check("POSTCONDITION Broken")
        .code(2)
        .stdout(contains("Evaluating postcondition Broken failed."));
    check("POSTCONDITION Wrong")
        .code(1)
        .stdout(contains("Postcondition Wrong is false.").count(1));
    check("INVARIANT Zero POSTCONDITION Wrong Broken")
        .code(1)
        .stdout(contains("Invariant Zero is violated."))
        .stdout(contains("Postcondition Wrong is false."))
        .stdout(contains("Evaluating postcondition Broken failed."));
}

#[test]
fn mismatched_module_name_precedes_configuration_loading() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("Requested.tla");
    fs::write(&module, "---- MODULE Actual ----\n====").expect("write module");
    Command::new(env!("CARGO_BIN_EXE_tlc"))
        .arg(&module)
        .assert()
        .code(150)
        .stdout(contains(
            "File name 'Requested' does not match the name 'Actual'",
        ));
    Command::new(env!("CARGO_BIN_EXE_earnest"))
        .arg("check")
        .arg(&module)
        .assert()
        .code(2)
        .stderr(contains(
            "File name 'Requested' does not match the name 'Actual'",
        ));
}

#[test]
fn simulation_counts_initial_candidates_once_across_traces() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("Samples.tla");
    fs::write(
        &module,
        r#"---- MODULE Samples ----
EXTENDS TLC, Naturals
VARIABLE x
ASSUME TLCGet("config").mode = "simulate"
ASSUME TLCGet("config").traces = 3
ASSUME TLCGet("config").depth = 2
ASSUME TLCGet("config").seed = "42"
Init == x \in {0,1}
Next == x' = x + 1
===="#,
    )
    .expect("write model");
    fs::write(module.with_extension("cfg"), "INIT Init NEXT Next").expect("write config");
    Command::new(env!("CARGO_BIN_EXE_tlc"))
        .args(["-simulate", "num=3", "-depth", "2", "-seed", "42"])
        .arg(&module)
        .assert()
        .success()
        .stdout(contains("The number of states generated: 8"));
    for count in ["num=0", "num=-1", "num=lots"] {
        Command::new(env!("CARGO_BIN_EXE_tlc"))
            .args(["-simulate", count])
            .arg(&module)
            .assert()
            .code(1);
    }
}

#[test]
fn simulation_seed_matches_the_signed_configuration_value() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("Seed.tla");
    fs::write(
        &module,
        r#"---- MODULE Seed ----
EXTENDS TLC
VARIABLE x
ASSUME TLCGet("config").seed = "-9223372036854775808"
Init == x = 0
Next == UNCHANGED x
===="#,
    )
    .expect("write model");
    fs::write(module.with_extension("cfg"), "INIT Init NEXT Next").expect("write config");
    let run = |seed: &str| {
        Command::new(env!("CARGO_BIN_EXE_tlc"))
            .args(["-simulate", "num=1", "-depth", "1", "-seed", seed])
            .arg(&module)
            .assert()
    };
    run("-9223372036854775808").success().stdout(contains(
        "Simulation using seed -9223372036854775808 and aril 0",
    ));
    run("9223372036854775808").code(1);
}

#[test]
fn tlc_assert_exit_code_depends_on_the_evaluation_phase() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("AssertWhere.tla");
    fs::write(
        &module,
        include_str!("../../../tasks/tla/regressions/AssertWhere.tla"),
    )
    .expect("write module");
    for (configuration, code, message) in [
        ("INIT Initial NEXT Next", 75, "initial"),
        ("INIT Init NEXT Bad", 14, "next"),
        ("INIT Init NEXT Next INVARIANT Inv", 76, "invariant"),
    ] {
        fs::write(module.with_extension("cfg"), configuration).expect("write configuration");
        Command::new(env!("CARGO_BIN_EXE_tlc"))
            .arg(&module)
            .assert()
            .code(code)
            .stdout(contains(format!("\"{message}\"")));
    }
}

#[test]
fn polynomial_selection_preserves_collision_resolution() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("Polynomial.tla");
    fs::write(
        &module,
        r#"---- MODULE Polynomial ----
EXTENDS TLC, TLCExt
ASSUME PrintT(<<TLCGet("config").fingerprint, TLCFP(42), TLCFP(<<1,"a",TRUE>>)>>)
VARIABLE x
Init == x = "A"
Next == x' = "Ł"
Inv == x = "A"
===="#,
    )
    .expect("write module");
    fs::write(
        module.with_extension("cfg"),
        "INIT Init NEXT Next INVARIANT Inv",
    )
    .expect("write configuration");
    for (index, expected) in [
        ("0", r#"<<"-7992595565342442794", 451678074, -758270057>>"#),
        (
            "1",
            r#"<<"-2699332217222594175", -899104743, -1038806991>>"#,
        ),
        (
            "71",
            r#"<<"-7564694082789388165", 1761102701, -185183037>>"#,
        ),
        (
            "130",
            r#"<<"-7929249073132661339", 1351682690, 2042521779>>"#,
        ),
    ] {
        Command::new(env!("CARGO_BIN_EXE_tlc"))
            .args(["-fp", index])
            .arg(&module)
            .assert()
            .code(12)
            .stdout(contains(expected))
            .stdout(contains("2 distinct states"));
    }
    for index in ["131", "-1", "invalid"] {
        Command::new(env!("CARGO_BIN_EXE_tlc"))
            .args(["-fp", index])
            .arg(&module)
            .assert()
            .code(1);
    }
}

#[test]
fn iterative_deepening_counts_the_initial_state_as_level_one() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("Count.tla");
    fs::write(&module, include_str!("../../../tasks/tla/models/Count.tla")).expect("write module");
    fs::write(
        module.with_extension("cfg"),
        include_str!("../../../tasks/tla/models/Count.cfg"),
    )
    .expect("write configuration");
    let run = |depth: &str| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tlc"));
        command.args(["-dfid", depth]).arg(&module);
        command
    };
    run("4")
        .assert()
        .code(12)
        .stdout(contains("x = 3"))
        .stdout(contains("7 states generated, 3 distinct states found."));
    run("3")
        .assert()
        .code(75)
        .stdout(contains("Incomplete: depth limit reached"));
    run("-1").assert().code(1);
    run("2147483648").assert().code(1);
    fs::write(
        module.with_extension("cfg"),
        "INIT Init NEXT Next CONSTRAINT Limit",
    )
    .expect("bounded configuration");
    run("4")
        .assert()
        .success()
        .stdout(contains("Model checking completed"));
}

#[test]
fn distinguishes_false_assumptions_from_evaluation_failures() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("AssumptionError.tla");
    fs::write(module.with_extension("cfg"), "").expect("write configuration");
    let source = include_str!("../../../tasks/tla/regressions/AssumptionError.tla");
    for (expression, code, detail) in [
        (r"1 \div 0 = 0", 2105, r"The second argument of \div is 0"),
        ("FALSE", 2104, "is false."),
    ] {
        fs::write(&module, source.replace(r"1 \div 0 = 0", expression)).expect("write module");
        Command::new(env!("CARGO_BIN_EXE_tlc"))
            .arg("-tool")
            .arg(&module)
            .assert()
            .code(10)
            .stdout(contains(format!("STARTMSG {code}:1")))
            .stdout(contains(detail));
    }
}

#[test]
fn difftrace_keeps_the_first_and_last_safety_states_and_compares_alias_values() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("Changes.tla");
    fs::write(
        &module,
        r"---- MODULE Changes ----
EXTENDS Naturals
VARIABLE x
Init == x=0
Next == x'=x+1
Inv == x<2
Alias == [count |-> x, fixed |-> TRUE]
====",
    )
    .unwrap();
    fs::write(
        module.with_extension("cfg"),
        "INIT Init NEXT Next INVARIANT Inv ALIAS Alias",
    )
    .unwrap();
    for (options, repetitions) in [(vec!["-difftrace"], 2), (Vec::new(), 3)] {
        Command::new(env!("CARGO_BIN_EXE_tlc"))
            .args(options)
            .arg(&module)
            .assert()
            .code(12)
            .stdout(contains("fixed = TRUE").count(repetitions))
            .stdout(contains("count = 1"))
            .stdout(contains("count = 2"));
    }
}

#[test]
fn initial_temporal_errors_include_the_state_and_preserve_their_status() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("InitialTemporal.tla");
    fs::write(
        &module,
        include_str!("../../../tasks/tla/regressions/InitialTemporal.tla"),
    )
    .unwrap();
    fs::write(
        module.with_extension("cfg"),
        include_str!("../../../tasks/tla/regressions/InitialTemporal.cfg"),
    )
    .unwrap();
    Command::new(env!("CARGO_BIN_EXE_tlc"))
        .arg("-tool")
        .arg(&module)
        .assert()
        .code(151)
        .stdout(contains(
            "@!@!@STARTMSG 2102:1 @!@!@\n@!@!@STARTMSG 2280:0 @!@!@",
        ))
        .stdout(contains("While working on the initial state:\nx = 1"))
        .stdout(contains(
            "2 states generated, 2 distinct states found, 2 states left on queue.",
        ));
    fs::write(
        module.with_extension("cfg"),
        "INIT Init NEXT Next INVARIANT NoAssignment",
    )
    .unwrap();
    Command::new(env!("CARGO_BIN_EXE_tlc"))
        .arg(&module)
        .assert()
        .code(75)
        .stdout(contains("While working on the initial state:\nx = 0"));
}

#[test]
fn simulation_without_a_trace_count_stops_at_the_model_exit_request() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("Unbounded.tla");
    fs::write(
        &module,
        include_str!("../../../tasks/tla/regressions/Unbounded.tla"),
    )
    .unwrap();
    fs::write(
        module.with_extension("cfg"),
        "INIT Init NEXT Next INVARIANT Inv",
    )
    .unwrap();
    Command::new(env!("CARGO_BIN_EXE_tlc"))
        .args(["-simulate", "-depth", "3", "-seed", "1"])
        .arg(&module)
        .timeout(std::time::Duration::from_secs(10))
        .assert()
        .success()
        .stdout(contains("The number of states generated: 5"));
    for invalid in ["num=0", "num=-2", "num=other"] {
        Command::new(env!("CARGO_BIN_EXE_tlc"))
            .args(["-simulate", invalid])
            .arg(&module)
            .timeout(std::time::Duration::from_secs(10))
            .assert()
            .code(1);
    }
}

#[test]
fn incomplete_successors_have_a_tool_diagnostic_and_partial_trace() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("PartialSuccessor.tla");
    fs::write(
        &module,
        include_str!("../../../tasks/tla/regressions/PartialSuccessor.tla"),
    )
    .expect("write module");
    fs::write(module.with_extension("cfg"), "INIT Init NEXT Next").expect("write configuration");
    Command::new(env!("CARGO_BIN_EXE_tlc"))
        .arg("-tool")
        .arg(module)
        .assert()
        .code(75)
        .stdout(contains("@!@!@STARTMSG 2109:1 @!@!@"))
        .stdout(contains("action Broken of the next-state relation"))
        .stdout(contains("/\\ x = 3\n/\\ y = null\n/\\ z = null"))
        .stdout(contains("4 states generated, 3 distinct states found"));
}

#[test]
fn simulation_offsets_skip_draws_before_selecting_the_worker_seed() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("OffsetTrace.tla");
    fs::write(
        &module,
        include_str!("../../../tasks/tla/regressions/OffsetTrace.tla"),
    )
    .expect("write module");
    fs::write(
        module.with_extension("cfg"),
        "INIT Init NEXT Next INVARIANT Inv",
    )
    .expect("write configuration");
    let run = |offset: &str| {
        Command::new(env!("CARGO_BIN_EXE_tlc"))
            .args([
                "-simulate",
                "num=1",
                "-seed",
                "1",
                "-depth",
                "5",
                "-aril",
                offset,
            ])
            .arg(&module)
            .assert()
    };
    for offset in ["5", "140737488355333"] {
        run(offset)
            .code(12)
            .stdout(contains("/\\ t = 0\n/\\ x = 4"))
            .stdout(contains("/\\ t = 2\n/\\ x = 8"))
            .stdout(contains(format!(
                "Simulation using seed 1 and aril {offset}"
            )));
    }
    run("-1")
        .code(12)
        .stdout(contains("Simulation using seed 1 and aril 0"));
    run("9223372036854775808").code(1);
}

#[test]
fn negative_one_depth_reports_the_standalone_simulation_error_state() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("OffsetTrace.tla");
    fs::write(
        &module,
        include_str!("../../../tasks/tla/regressions/OffsetTrace.tla"),
    )
    .expect("write module");
    fs::write(
        module.with_extension("cfg"),
        "INIT Init NEXT Next INVARIANT Inv",
    )
    .expect("write configuration");
    let run = |depth: &str| {
        Command::new(env!("CARGO_BIN_EXE_tlc"))
            .args(["-tool", "-simulate", "num=1", "-seed", "1", "-depth", depth])
            .arg(&module)
            .assert()
    };
    for depth in ["-1", "2147483647"] {
        run(depth)
            .code(12)
            .stdout(contains("@!@!@STARTMSG 2120:0 @!@!@"))
            .stdout(contains(
                "@!@!@STARTMSG 2216:4 @!@!@\n:\n/\\ t = 4\n/\\ x = 0",
            ));
    }
    run("2147483648").code(1);
    run("-2").code(1);
}

#[test]
fn predicate_type_errors_include_nested_tool_messages_and_the_candidate() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("PredicateValues.tla");
    fs::write(
        &module,
        include_str!("../../../tasks/tla/regressions/PredicateValues.tla"),
    )
    .unwrap();
    for (directive, code, location, state, status) in [
        (
            "CONSTRAINT AlwaysBad",
            2102,
            "line 6, col 14 to line 6, col 37",
            "While working on the initial state:\nx = 0",
            75,
        ),
        (
            "INVARIANT Later",
            2111,
            "line 7, col 10 to line 7, col 33",
            "x = 1",
            76,
        ),
        (
            "ACTION_CONSTRAINT Edge",
            1000,
            "line 8, col 9 to line 8, col 32",
            "x = 1",
            75,
        ),
    ] {
        fs::write(
            module.with_extension("cfg"),
            format!("INIT Init NEXT Next {directive}"),
        )
        .unwrap();
        Command::new(env!("CARGO_BIN_EXE_tlc"))
            .arg("-tool")
            .arg(&module)
            .assert()
            .code(status)
            .stdout(contains(format!("@!@!@STARTMSG {code}:1 @!@!@")))
            .stdout(contains(format!(
                "@!@!@STARTMSG 2215:0 @!@!@\nTLC expected a boolean value, but did not find one. {location} of module PredicateValues\n@!@!@ENDMSG 2215 @!@!@"
            )))
            .stdout(contains(state));
    }
}
