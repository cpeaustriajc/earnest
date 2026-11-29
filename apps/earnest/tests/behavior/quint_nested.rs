#![cfg(unix)]

use std::fs;

use serde_json::Value;

use crate::support::{Sandbox, model, repository, rule, steps, without_timings};

const SAMPLES: [&str; 24] = [
    "nested",
    "deep",
    "broken",
    "imports",
    "unplayed",
    "repeated",
    "alone",
    "early",
    "early_two",
    "other",
    "chain",
    "unnamed",
    "deeper",
    "named_export",
    "exported_as",
    "typed",
    "typed_unused",
    "typed_records",
    "typed_clash",
    "still",
    "from",
    "from_lib",
    "from_broken",
    "from_broken_lib",
];

fn sample(name: &str) -> String {
    let path = repository()
        .join("tasks/quint/nested")
        .join(format!("{name}.qnt"));
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn with_samples() -> Sandbox {
    let sandbox = Sandbox::empty();
    for name in SAMPLES {
        sandbox.write(&format!("specs/{name}.qnt"), &sample(name));
    }
    sandbox
}

fn verified(sandbox: &Sandbox, file: &str) -> Value {
    sandbox
        .earnest(&[
            "verify",
            "--no-cache",
            "--json",
            &format!("specs/{file}.qnt"),
        ])
        .json()
}

fn verdicts(model: &Value) -> Vec<(String, String)> {
    model["rules"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|rule| {
            (
                rule["id"].as_str().unwrap_or_default().to_owned(),
                rule["verdict"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(id, verdict)| ((*id).to_owned(), (*verdict).to_owned()))
        .collect()
}

fn last_values(rule: &Value) -> Value {
    steps(&rule["path"])
        .last()
        .map_or(Value::Null, |step| step["state"].clone())
}

#[test]
fn the_runs_of_an_instance_of_an_instance_are_played_with_the_constant_given_through_both() {
    let sandbox = with_samples();
    let report = verified(&sandbox, "nested");
    let top = model(&report, "Top");
    assert_eq!(top["status"], "pass", "{report}");
    assert_eq!(
        verdicts(top),
        pairs(&[
            ("upTest", "holds"),
            ("midTest", "holds"),
            ("topTest", "holds")
        ]),
        "`quint test --main Top` plays these three; its `QNT500` on `Top::Mid::upTest` is a \
         constant it loses, and `K` is 3 there: {report}"
    );
    assert!(top.get("runsNotPlayed").is_none(), "{report}");
    sandbox
        .earnest(&["verify", "--no-cache", "specs/nested.qnt"])
        .exits(0);
}

#[test]
fn properties_and_runs_three_instances_deep_are_judged_with_the_constants_passed_down() {
    let sandbox = with_samples();
    let report = verified(&sandbox, "deep");
    let deep = model(&report, "Deep");
    assert_eq!(deep["status"], "fail", "{report}");
    assert_eq!(
        deep["states"], 5,
        "`K = M = X + 2 = 5`, as TLC counts the same model written flat: {report}"
    );
    assert_eq!(
        verdicts(deep),
        pairs(&[
            ("small", "holds"),
            ("tiny", "broken"),
            ("wide", "holds"),
            ("upTest", "holds"),
            ("midTest", "holds"),
            ("outerTest", "holds"),
            ("deepTest", "holds"),
        ]),
        "{report}"
    );
    assert_eq!(
        last_values(rule(deep, "tiny")),
        serde_json::json!([{ "name": "v", "value": 2 }]),
        "{report}"
    );
}

#[test]
fn a_broken_run_deep_inside_is_broken_with_its_path() {
    let sandbox = with_samples();
    let report = verified(&sandbox, "broken");
    let wraps = model(&report, "Wraps");
    assert_eq!(wraps["status"], "fail", "{report}");
    assert_eq!(
        verdicts(wraps),
        pairs(&[("upTest", "holds"), ("wrapTest", "broken")]),
        "{report}"
    );
    let broken = rule(wraps, "wrapTest");
    assert_eq!(steps(&broken["path"]).len(), 3, "{report}");
    assert_eq!(
        last_values(broken),
        serde_json::json!([{ "name": "v", "value": 0 }]),
        "{report}"
    );
    let run = sandbox.earnest(&["verify", "--no-cache", "specs/broken.qnt"]);
    run.exits(1);
    assert!(
        run.stdout.contains("  broken  wrapTest\n"),
        "the run is named by its short name\n{run}"
    );
}

#[test]
fn a_check_that_only_imports_modules_holding_instances_judges_what_they_export() {
    let sandbox = with_samples();
    let report = verified(&sandbox, "imports");
    let all = model(&report, "All");
    assert_eq!(all["states"], 3, "{report}");
    assert_eq!(
        verdicts(all),
        pairs(&[
            ("ok", "holds"),
            ("small", "holds"),
            ("low", "broken"),
            ("upTest", "holds"),
            ("smallTest", "holds"),
            ("allTest", "holds"),
        ]),
        "{report}"
    );
    let inside = model(&report, "Inside");
    assert_eq!(inside["status"], "pass", "{report}");
    assert_eq!(inside["states"], 4, "{report}");
    assert_eq!(
        verdicts(inside),
        pairs(&[("fine", "holds"), ("hiddenTest", "holds")]),
        "an instance that `Hidden` does not export keeps its runs, as `quint test` keeps them: \
         {report}"
    );
}

#[test]
fn a_run_that_still_can_not_be_played_is_named_as_quint_test_names_it() {
    let sandbox = with_samples();
    let report = verified(&sandbox, "unplayed");
    let twice = model(&report, "Twice");
    assert_eq!(twice["status"], "unfinished", "{report}");
    assert_eq!(
        twice["runsNotPlayed"],
        serde_json::json!(["Twice::spec::upTest"]),
        "{report}"
    );
    sandbox
        .earnest(&["verify", "--no-cache", "specs/unplayed.qnt"])
        .exits(1);
}

#[test]
fn a_check_that_imports_a_test_module_with_two_instances_of_one_spec_plays_every_run() {
    let sandbox = with_samples();
    let report = verified(&sandbox, "repeated");
    let witnesses = model(&report, "CounterWitnesses");
    assert_eq!(witnesses["status"], "pass", "{report}");
    assert_eq!(
        verdicts(witnesses),
        pairs(&[
            ("reachesMaxTest", "holds"),
            ("bigReachesFourTest", "holds"),
            ("bigPassesTwoTest", "holds"),
            ("bothTest", "holds"),
        ]),
        "`quint test --main CounterWitnesses` passes these four, and `bigPassesTwoTest` holds \
         only when `Big` keeps its own `Max`: {report}"
    );
    assert!(witnesses.get("runsNotPlayed").is_none(), "{report}");
}

#[test]
fn a_check_that_imports_one_run_of_a_test_module_holding_an_instance_plays_it() {
    let sandbox = with_samples();
    assert_eq!(
        played(&sandbox, "alone", "OneRun"),
        ("pass".to_owned(), pairs(&[("reachesMaxTest", "holds")])),
        "`quint test --main OneRun` passes `reachesMaxTest`"
    );
}

fn played(sandbox: &Sandbox, file: &str, main: &str) -> (String, Vec<(String, String)>) {
    let report = verified(sandbox, file);
    let found = model(&report, main);
    assert!(found.get("runsNotPlayed").is_none(), "{report}");
    (
        found["status"].as_str().unwrap_or_default().to_owned(),
        verdicts(found),
    )
}

#[test]
fn a_check_that_imports_a_test_module_that_imports_another_holding_an_instance_plays_its_runs() {
    let sandbox = with_samples();
    assert_eq!(
        played(&sandbox, "early", "CounterWitnesses"),
        ("pass".to_owned(), pairs(&[("reachesMaxTest", "holds")])),
        "`quint test --main CounterWitnesses` passes `T::reachesMaxTest` alone"
    );
    assert_eq!(
        played(&sandbox, "early_two", "CounterWitnesses"),
        (
            "pass".to_owned(),
            pairs(&[("reachesMaxTest", "holds"), ("bigTest", "holds")])
        ),
        "`bigTest` holds only when `Big` keeps its own `Max`"
    );
    assert_eq!(
        played(&sandbox, "other", "CounterWitnesses"),
        (
            "pass".to_owned(),
            pairs(&[("reachesMaxTest", "holds"), ("otherTest", "holds")])
        )
    );
}

#[test]
fn an_instance_imported_whole_beside_such_an_import_keeps_its_own_constant() {
    let sandbox = with_samples();
    assert_eq!(
        played(&sandbox, "unnamed", "W"),
        ("pass".to_owned(), pairs(&[("tTest", "holds")])),
        "`tTest` reaches 2 only with `Max = 2`, not the `Max = 1` of `Early`"
    );
}

#[test]
fn the_same_shape_imported_from_another_file_is_played_and_a_false_expect_is_broken() {
    let sandbox = with_samples();
    assert_eq!(
        played(&sandbox, "from", "W"),
        ("pass".to_owned(), pairs(&[("tTest", "holds")]))
    );
    assert_eq!(
        played(&sandbox, "from_broken", "W"),
        ("fail".to_owned(), pairs(&[("tTest", "broken")]))
    );
}

#[test]
fn a_run_that_a_played_run_calls_from_deeper_down_is_not_played_itself() {
    let sandbox = with_samples();
    assert_eq!(
        played(&sandbox, "chain", "CounterWitnesses"),
        ("pass".to_owned(), pairs(&[("suiteTest", "holds")])),
        "`quint test --main CounterWitnesses` plays `S::suiteTest` and not `S::T::reachesMaxTest`"
    );
}

#[test]
fn a_check_whose_runs_sit_two_imports_down_plays_none_and_passes_as_quint_does() {
    let sandbox = with_samples();
    let report = verified(&sandbox, "deeper");
    let w = model(&report, "W");
    assert_eq!(
        (w["status"].as_str(), verdicts(w)),
        (Some("pass"), Vec::new()),
        "`quint test --main W` plays no run and exits 0: {report}"
    );
    let reason = w["reason"].as_str().unwrap_or_default();
    assert!(
        reason.starts_with("it plays no run, as `quint test --main W` plays none")
            && reason
                .contains("`W` imports `L2`, which sees `One::aTest` through an import of its own")
            && reason.contains("put the `/// @check` mark on `L2` to play `One::aTest`"),
        "{reason}"
    );
    sandbox
        .earnest(&["verify", "--no-cache", "specs/deeper.qnt"])
        .exits(0);
}

#[test]
fn a_test_module_that_exports_one_name_or_a_module_under_a_name_is_played() {
    let sandbox = with_samples();
    assert_eq!(
        played(&sandbox, "named_export", "CounterWitnesses"),
        (
            "pass".to_owned(),
            pairs(&[("reachesMaxTest", "holds"), ("otherTest", "holds")])
        ),
        "`export Lib.double`: `quint test` passes these two"
    );
    assert_eq!(
        played(&sandbox, "exported_as", "CounterWitnesses"),
        (
            "pass".to_owned(),
            pairs(&[
                ("libTest", "holds"),
                ("reachesMaxTest", "holds"),
                ("otherTest", "holds")
            ])
        ),
        "`export Lib as L` shows `Lib`'s run, which `quint test` plays as `T::L::libTest`"
    );
}

#[test]
fn a_second_run_comes_from_the_cache_with_the_same_answers() {
    let sandbox = with_samples();
    let first = sandbox.earnest(&["verify", "--json", "specs"]);
    first.exits(1);
    let again = sandbox.earnest(&["verify", "--json", "specs"]);
    again.exits(1);
    let (first, again) = (first.json(), again.json());
    assert!(
        again["models"]
            .as_array()
            .into_iter()
            .flatten()
            .all(|each| each["cached"] == true),
        "{again}"
    );
    assert_eq!(without_timings(&first), without_timings(&again));
}

#[test]
fn one_job_and_four_give_the_same_answers() {
    let sandbox = with_samples();
    let answers = |jobs: &str| {
        let run = sandbox.earnest(&["verify", "--no-cache", "--json", "--jobs", jobs, "specs"]);
        run.exits(1);
        without_timings(&run.json())
    };
    let one = answers("1");
    assert_eq!(one["summary"]["models"], 22, "{one}");
    assert_eq!(one, answers("4"));
}

#[test]
fn each_run_carries_the_name_quint_test_prints_beside_its_short_name() {
    let sandbox = with_samples();
    let quint_names = |file: &str, main: &str| -> Vec<(String, String)> {
        let report = verified(&sandbox, file);
        model(&report, main)["rules"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|rule| {
                (
                    rule["id"].as_str().unwrap_or_default().to_owned(),
                    rule["quintName"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    };
    assert_eq!(
        quint_names("other", "CounterWitnesses"),
        pairs(&[
            ("reachesMaxTest", "T::reachesMaxTest"),
            ("otherTest", "O::otherTest")
        ]),
        "`quint test --main CounterWitnesses` prints `O::otherTest` and `T::reachesMaxTest`"
    );
    assert_eq!(
        quint_names("nested", "Top"),
        pairs(&[
            ("upTest", "Top::Mid::upTest"),
            ("midTest", "Top::Mid::midTest"),
            ("topTest", "topTest")
        ]),
        "an instance's runs are named after the check's module, as Quint names them"
    );
}

#[test]
fn a_report_of_a_check_with_runs_not_played_says_unfinished_and_fails_as_verify_does() {
    let sandbox = with_samples();
    let verify = sandbox.earnest(&["verify", "--model", "Twice", "specs/unplayed.qnt"]);
    verify.exits(1);
    assert!(
        verify.stdout.starts_with("unfinished  Twice  4 states"),
        "{verify}"
    );
    let report = sandbox.earnest(&["report", "--model", "Twice", "specs/unplayed.qnt"]);
    report.exits(1);
    let line = report
        .stdout
        .lines()
        .find(|line| line.starts_with("**"))
        .unwrap_or_default()
        .to_owned();
    assert!(
        line.starts_with("**unfinished** · Twice · 4 states · runs not played"),
        "the search passed, but a run was not played\n{report}"
    );
    assert!(
        !line.contains("so far"),
        "the search itself ended\n{report}"
    );
}

#[test]
fn a_spec_s_types_do_not_keep_two_of_its_instances_in_an_imported_test_module_from_being_played() {
    let sandbox = with_samples();
    let both = pairs(&[("cTest", "holds"), ("bTest", "holds")]);
    for file in ["typed", "typed_unused", "typed_records"] {
        assert_eq!(
            played(&sandbox, file, "CounterWitnesses"),
            ("pass".to_owned(), both.clone()),
            "`quint test --main CounterWitnesses` passes `T::cTest` and `T::bTest` in `{file}`"
        );
    }
    assert_eq!(
        played(&sandbox, "typed_clash", "W"),
        (
            "pass".to_owned(),
            pairs(&[("pTest", "holds"), ("qTest", "holds"), ("rTest", "holds")])
        ),
        "two specs that both define `type T`, one an `int` and one a `str`"
    );
}

#[test]
fn a_check_of_runs_that_still_cannot_be_built_names_the_cause_before_the_advice() {
    let sandbox = with_samples();
    let report = verified(&sandbox, "still");
    let message = report["unreadable"][0]["message"]
        .as_str()
        .unwrap_or_default();
    assert!(
        message.contains(
            "the checker does not build `import helper as H` at `specs/still.qnt:25` from the file \
             typechecked as Quint, so it was compiled as Quint"
        ) && message.contains("put the `/// @check` mark on `CounterTest` instead"),
        "{report}"
    );
}
