#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::support::{Run, Sandbox, find_model, model, models, repository, without_timings};
use serde_json::Value;

const FAKE: &str = r##"#!/bin/sh
PATH=/usr/bin:/bin
here="$(dirname "$(readlink -f "$0")")"
echo "$*" >> "$here/calls"
case "$1" in
  --version)
    echo "VERSION"
    exit 0
    ;;
  compile)
    main=""
    previous=""
    for argument in "$@"; do
      if [ "$previous" = "--main" ]; then main="$argument"; fi
      previous="$argument"
    done
    if [ -f "$here/pause" ]; then
      mkdir -p "$here/running"
      touch "$here/running/$$"
      ls "$here/running" | wc -l >> "$here/peaks"
      sleep 0.3
      rm "$here/running/$$"
    fi
    if [ -f "$here/fails/$main" ]; then
      cat "$here/fails/$main" >&2
      exit 1
    fi
    cat "$here/compiled/$main.json"
    ;;
  typecheck)
    name="$(basename "$2" .qnt)"
    for argument in "$@"; do
      if [ "$previous" = "--out" ]; then out="$argument"; fi
      previous="$argument"
    done
    if [ ! -f "$here/parsed/$name.typecheck.json" ]; then
      echo "error: no typecheck of $name.qnt is recorded" >&2
      exit 1
    fi
    cp "$here/parsed/$name.typecheck.json" "$out"
    ;;
  parse)
    file="$2"
    previous=""
    for argument in "$@"; do
      if [ "$previous" = "--out" ]; then out="$argument"; fi
      if [ "$previous" = "--source-map" ]; then map="$argument"; fi
      previous="$argument"
    done
    name="$(basename "$file" .qnt)"
    folder="$(cd "$(dirname "$file")" && pwd)"
    if [ -f "$here/parsed/$name.parse.json" ]; then
      cp "$here/parsed/$name.parse.json" "$out"
      sed "s#\"0\":\"$name.qnt\"#\"0\":\"$folder/$name.qnt\"#" \
        "$here/parsed/$name.sourcemap.json" > "$map"
    else
      echo "error: no parse of $name.qnt is recorded" >&2
      exit 1
    fi
    ;;
esac
"##;

fn checks(name: &str) -> String {
    let path = repository().join("tasks/quint/checks").join(name);
    fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} can't be read: {error}", path.display()))
}

fn sample(name: &str) -> String {
    let path = repository().join("tasks/quint/models").join(name);
    fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{} can't be read: {error}", path.display()))
}

struct Quint {
    sandbox: Sandbox,
    program: PathBuf,
}

impl Quint {
    fn new() -> Self {
        let sandbox = Sandbox::empty();
        let program = sandbox.path().join("fake/quint");
        let quint = Self { sandbox, program };
        quint.with_version("0.33.1");
        let Self { sandbox, program } = quint;
        for module in ["counter", "dead", "starts", "mixed", "choose"] {
            sandbox.write(
                &format!("fake/compiled/{module}.json"),
                &sample(&format!("{module}.json")),
            );
        }
        sandbox.write("fake/calls", "");
        Self { sandbox, program }
    }

    fn with_version(&self, version: &str) {
        self.sandbox
            .write("fake/quint", &FAKE.replace("VERSION", version));
        fs::set_permissions(&self.program, fs::Permissions::from_mode(0o755))
            .expect("the fake can be made a program");
    }

    fn with_check(&self, folder: &str, variant: &str, file: &str) {
        self.sandbox.write(
            &format!("{folder}/{file}.qnt"),
            &checks(&format!("{variant}/{file}.qnt")),
        );
        for kind in ["parse", "sourcemap"] {
            self.sandbox.write(
                &format!("fake/parsed/{file}.{kind}.json"),
                &checks(&format!("fixtures/{variant}/{file}.{kind}.json")),
            );
        }
    }

    fn earnest(&self, arguments: &[&str]) -> Run {
        let empty = self.sandbox.path().join("no-programs");
        fs::create_dir_all(&empty).expect("an empty folder can be made");
        Run::of(
            self.sandbox
                .command()
                .env("EARNEST_QUINT", &self.program)
                .env("PATH", &empty)
                .args(arguments),
        )
    }

    fn without_quint(&self, arguments: &[&str]) -> Run {
        let empty = self.sandbox.path().join("no-programs");
        fs::create_dir_all(&empty).expect("an empty folder can be made");
        Run::of(
            self.sandbox
                .command()
                .env_remove("EARNEST_QUINT")
                .env("PATH", &empty)
                .args(arguments),
        )
    }

    fn calls(&self) -> Vec<String> {
        self.sandbox
            .read("fake/calls")
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

fn problems(report: &serde_json::Value) -> Vec<(String, u64, u64, String)> {
    report["unreadable"]
        .as_array()
        .unwrap_or_else(|| panic!("the report has no `unreadable` list: {report}"))
        .iter()
        .map(|problem| {
            (
                problem["file"].as_str().unwrap_or_default().to_owned(),
                problem["line"].as_u64().unwrap_or_default(),
                problem["column"].as_u64().unwrap_or_default(),
                problem["feature"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

fn message_of(report: &serde_json::Value) -> String {
    report["unreadable"][0]["message"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn a_marked_check_is_compiled_with_its_module_init_step_and_properties_and_checked() {
    let quint = Quint::new();
    quint.with_check("models", "counter", "counter");
    quint.with_check("models", "dead", "dead");
    let run = quint.earnest(&["verify"]);
    run.exits(1);
    assert_eq!(
        quint.calls(),
        Vec::<String>::new(),
        "earnest reads the files itself and starts no `quint`\n{run}"
    );
    assert_eq!(run.model_line("counter")[0], "fail", "{run}");
    assert_eq!(run.model_line("counter")[2], "12 states", "{run}");
    assert_eq!(run.model_line("dead")[0], "pass", "{run}");
    assert_eq!(
        run.summary_line(),
        "2 models: 1 pass, 1 fail, 0 unfinished",
        "{run}"
    );
    let report = quint.earnest(&["verify", "--json"]).json();
    let counter = model(&report, "counter");
    assert_eq!(
        counter["file"], "models/counter.qnt",
        "the `.qnt` file is the file"
    );
    let ids = |found: &Value| -> Vec<String> {
        found["rules"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|rule| rule["id"].as_str().map(str::to_owned))
            .collect()
    };
    assert_eq!(
        ids(counter),
        ["inRange", "tooBig"],
        "the check is compiled with its module, `init`, `step` and both invariants\n{report}"
    );
    assert_eq!(
        ids(model(&report, "dead")),
        ["ok"],
        "and with its one invariant\n{report}"
    );
    assert_eq!(report["summary"]["models"], 2, "{report}");
}

#[test]
fn a_marked_check_with_temporal_properties_judges_each_as_quint_compiles_them() {
    let quint = Quint::new();
    quint.with_check("models", "counter", "counter");
    quint.with_check("models", "temporal", "dead");
    let run = quint.earnest(&["verify"]);
    run.exits(1);
    assert_eq!(
        run.model_line("dead")[..3],
        ["fail", "dead", "4 states"],
        "{run}"
    );
    assert_eq!(run.model_line("dead")[4], "3 rules, 0 runs", "{run}");
    let broken: Vec<String> = run
        .detail("dead")
        .iter()
        .filter_map(|line| line.strip_prefix("broken  ").map(str::to_owned))
        .collect();
    assert_eq!(
        broken,
        ["later", "sooner"],
        "as the build before the switch prints with Quint 0.33.1's compile of `--invariant ok \
         --temporal later,sooner`\n{run}"
    );
    assert_eq!(
        run.summary_line(),
        "2 models: 0 pass, 2 fail, 0 unfinished",
        "{run}"
    );
}

#[test]
fn an_unchanged_check_comes_from_the_cache_and_an_edit_checks_only_its_folder_again() {
    let quint = Quint::new();
    quint.with_check("first", "counter", "counter");
    quint.with_check("second", "dead", "dead");
    let first = quint.earnest(&["verify"]);
    first.exits(1);
    let cached = |run: &Run, name: &str| run.model_line(name).contains(&"(cached)".to_owned());
    assert!(
        !cached(&first, "counter") && !cached(&first, "dead"),
        "both checks are read\n{first}"
    );
    let again = quint.earnest(&["verify"]);
    again.exits(1);
    assert!(
        cached(&again, "counter") && cached(&again, "dead"),
        "the result cache serves both unchanged checks: {again}"
    );
    let marked = quint.sandbox.read("second/dead.qnt");
    quint
        .sandbox
        .write("second/dead.qnt", &marked.replace("a <= 3", "a <= 4"));
    let edited = quint.earnest(&["verify"]);
    edited.exits(1);
    assert!(
        cached(&edited, "counter") && !cached(&edited, "dead"),
        "only the check of the edited folder is checked again\n{edited}"
    );
    assert_eq!(quint.calls(), Vec::<String>::new(), "no `quint` is started");
    assert!(
        !quint.sandbox.path().join(".earnest/quint").exists(),
        "nothing of Quint's is kept"
    );
}

#[test]
fn a_failed_compile_makes_its_check_unreadable_at_the_place_quint_gives() {
    let quint = Quint::new();
    quint.with_check("models", "counter", "counter");
    quint.with_check("models", "dead", "dead");
    let dead = quint.sandbox.read("models/dead.qnt");
    quint.sandbox.write(
        "models/dead.qnt",
        &dead.replacen(
            "var a: int\n\n  action init = a' = 0",
            "var a: int\n  action init = a' = 0 + true",
            1,
        ),
    );
    let run = quint.earnest(&["verify", "--json"]);
    run.exits(1);
    let report = run.json();
    assert_eq!(
        problems(&report),
        [(
            "models/dead.qnt".to_owned(),
            4,
            22,
            "compiling `dead` as Quint".to_owned()
        )],
        "{report}"
    );
    assert_eq!(
        message_of(&report),
        "Error [QNT000]: Couldn't unify int and bool",
        "the first line Quint 0.33.1 prints for this file"
    );
    assert!(
        find_model(&report, "counter").is_some(),
        "the other check is still checked: {report}"
    );
    let text = quint.earnest(&["verify"]);
    assert_eq!(
        text.summary_line(),
        "2 models: 0 pass, 1 fail, 0 unfinished, 1 unreadable",
        "{text}"
    );
}

#[test]
fn a_name_not_found_is_refused_by_the_parse_at_its_place_and_nothing_is_compiled() {
    let quint = Quint::new();
    quint.with_check("models", "counter", "counter");
    quint.with_check("models", "dead", "dead");
    let dead = quint.sandbox.read("models/dead.qnt");
    quint.sandbox.write(
        "models/dead.qnt",
        &dead.replacen(
            "var a: int\n\n  action init = a' = 0",
            "var a: int\n  action init = a' = y + 1",
            1,
        ),
    );
    let run = quint.earnest(&["verify", "--json"]);
    run.exits(1);
    let report = run.json();
    assert_eq!(
        problems(&report),
        [(
            "models/dead.qnt".to_owned(),
            4,
            22,
            "parsing as Quint".to_owned()
        )],
        "{report}"
    );
    assert_eq!(
        message_of(&report),
        "[QNT404] Name 'y' not found",
        "as `quint parse` explains it"
    );
    assert!(
        find_model(&report, "dead").is_none() && find_model(&report, "counter").is_some(),
        "the file is refused before its check is compiled, and the other is checked: {report}"
    );
}

#[test]
fn a_counter_marked_with_one_invariant_passes() {
    let quint = Quint::new();
    quint.with_check("models", "inrange", "counter");
    let run = quint.earnest(&["verify"]);
    run.exits(0);
    assert_eq!(
        run.model_line("counter")[..3],
        ["pass", "counter", "12 states"],
        "`inRange` alone holds, as the build before the switch prints with Quint 0.33.1\n{run}"
    );
}

#[test]
fn without_quint_each_quint_file_is_checked_all_the_same() {
    let quint = Quint::new();
    quint.with_check("models", "counter", "counter");
    quint.with_check("models", "dead", "dead");
    let run = quint.without_quint(&["verify", "--json"]);
    run.exits(1);
    let report = run.json();
    assert_eq!(
        report["unreadable"],
        serde_json::json!([]),
        "no `quint` and no Node are needed: {report}"
    );
    assert_eq!(model(&report, "counter")["status"], "fail", "{report}");
    assert_eq!(model(&report, "dead")["status"], "pass", "{report}");
    let named = Run::of(
        quint
            .sandbox
            .command()
            .env("EARNEST_QUINT", quint.sandbox.path().join("nowhere/quint"))
            .env("PATH", quint.sandbox.path().join("no-programs"))
            .args(["verify", "--json"]),
    );
    assert_eq!(
        without_timings(&named.json()),
        without_timings(&report),
        "`EARNEST_QUINT` is read by `confirm --quint` only: {named}"
    );
}

#[test]
fn quint_in_node_modules_above_the_checks_is_not_started_by_verify() {
    let quint = Quint::new();
    quint.with_check("app/specs", "counter", "counter");
    fs::create_dir_all(quint.sandbox.path().join("app/node_modules/.bin"))
        .expect("the folder can be made");
    std::os::unix::fs::symlink(
        &quint.program,
        quint.sandbox.path().join("app/node_modules/.bin/quint"),
    )
    .expect("the link can be made");
    let run = quint.without_quint(&["verify"]);
    run.exits(1);
    assert_eq!(run.model_line("counter")[0], "fail", "{run}");
    assert_eq!(
        quint.calls(),
        Vec::<String>::new(),
        "`verify` reads the file itself, so the `quint` beside it is not started\n{run}"
    );
}

#[test]
fn a_checks_file_right_or_wrong_is_unreadable_at_itself_and_judges_nothing() {
    for checks in [
        r#"{ "checks": [{ "file": "counter.qnt", "main": "counter", "invariants": ["inRange"] }] }"#,
        r#"{ "checks": [{ "file": "counter.qnt", "main": "counter", "runs": 3 }] }"#,
        r#"{ "checks": [ "#,
    ] {
        let quint = Quint::new();
        quint.with_check("models", "plain", "counter");
        quint.sandbox.write("models/earnest.quint.json", checks);
        let run = quint.earnest(&["verify", "--json"]);
        run.exits(1);
        let report = run.json();
        assert_eq!(
            problems(&report),
            [(
                "models/earnest.quint.json".to_owned(),
                1,
                1,
                "`earnest.quint.json`".to_owned()
            )],
            "{checks}: {report}"
        );
        assert!(
            message_of(&report).starts_with("earnest no longer reads `earnest.quint.json`"),
            "{checks}: {report}"
        );
    }
}

#[test]
fn a_quint_file_named_with_no_marked_module_says_how_to_mark_one() {
    let quint = Quint::new();
    quint.with_check("models", "counter", "counter");
    quint.with_check("models", "plain", "dead");
    let run = quint.earnest(&["verify", "models/dead.qnt", "--json"]);
    run.exits(1);
    let report = run.json();
    assert_eq!(
        problems(&report),
        [("models/dead.qnt".to_owned(), 1, 1, "`dead.qnt`".to_owned())],
        "{report}"
    );
    let message = message_of(&report);
    assert!(message.contains("`/// @check`"), "{message}");
    assert!(models_of(&report).is_empty(), "nothing else is checked");
    let lonely = Quint::new();
    lonely.with_check("alone", "plain", "counter");
    let alone = lonely.earnest(&["verify", "alone/counter.qnt", "--json"]);
    alone.exits(1);
    assert_eq!(
        problems(&alone.json())[0].3,
        "`counter.qnt`",
        "a file alone: {alone}"
    );
}

fn models_of(report: &serde_json::Value) -> Vec<String> {
    report["models"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|each| each["name"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn a_quint_file_named_on_the_command_line_checks_only_its_marked_modules() {
    let quint = Quint::new();
    quint.with_check("models", "inrange", "counter");
    quint.with_check("models", "dead", "dead");
    let run = quint.earnest(&["verify", "models/dead.qnt", "--json"]);
    run.exits(0);
    assert_eq!(models_of(&run.json()), ["dead"], "{run}");
}

#[test]
fn model_and_rule_select_across_checks() {
    let quint = Quint::new();
    quint.with_check("models", "counter", "counter");
    quint.with_check("models", "mixed", "mixed");
    let one = quint.earnest(&["verify", "--model", "mixed", "--json"]);
    one.exits(1);
    assert_eq!(models_of(&one.json()), ["mixed"], "{one}");
    let rule = quint.earnest(&["verify", "--rule", "inRange", "--json"]);
    rule.exits(0);
    let report = rule.json();
    assert_eq!(models_of(&report), ["counter"], "{rule}");
    assert_eq!(report["summary"]["pass"], 1, "{report}");
    let none = quint.earnest(&["verify", "--model", "nowhere"]);
    assert_ne!(none.code, Some(0), "no such model: {none}");
}

#[test]
fn a_refused_construct_is_reported_at_its_line_in_the_quint_file() {
    let quint = Quint::new();
    quint.with_check("models", "choose", "choose");
    let run = quint.earnest(&["verify", "--json"]);
    run.exits(1);
    let expected = [(
        "models/choose.qnt".to_owned(),
        7,
        22,
        "`chooseSome`".to_owned(),
    )];
    assert_eq!(
        problems(&run.json()),
        expected,
        "line 7 is `action step = x' = Set(1, 2).chooseSome()`, and the call starts at its \
         receiver, column 22\n{run}"
    );
    let again = quint.earnest(&["verify", "--json"]);
    assert_eq!(
        problems(&again.json()),
        expected,
        "a second run places it alike\n{again}"
    );
}

#[test]
fn a_compiled_json_named_on_the_command_line_needs_no_quint() {
    let quint = Quint::new();
    quint
        .sandbox
        .write("models/counter.json", &sample("counter.json"));
    let run = quint.earnest(&["verify", "models/counter.json"]);
    run.exits(1);
    assert_eq!(run.model_line("counter")[0], "fail", "{run}");
    assert_eq!(quint.calls(), Vec::<String>::new(), "no `quint` is started");
    assert!(
        !Path::new(&quint.sandbox.path().join(".earnest/quint")).exists(),
        "nothing is compiled"
    );
}

#[test]
fn two_unreadable_checks_of_one_file_are_told_apart_by_their_module() {
    let quint = Quint::new();
    quint.with_check("models", "wide", "counter");
    let source = quint.sandbox.read("models/counter.qnt");
    quint.sandbox.write(
        "models/counter.qnt",
        &source.replace("count < 4", "count < true"),
    );
    let run = quint.earnest(&["verify"]);
    run.exits(1);
    let headers: Vec<&str> = run
        .stdout
        .lines()
        .filter(|line| line.starts_with("unreadable"))
        .collect();
    assert_eq!(
        headers,
        [
            "unreadable  models/counter.qnt  counter",
            "unreadable  models/counter.qnt  wide"
        ],
        "the module after the file, as on a result line\n{run}"
    );
}

#[test]
fn editing_a_file_imported_from_a_parent_folder_reads_the_check_again() {
    let quint = Quint::new();
    quint.with_check("app/specs", "imported/specs", "counter");
    quint.sandbox.write(
        "fake/parsed/counter.typecheck.json",
        &checks("fixtures/imported/specs/counter.typecheck.json"),
    );
    quint.with_check("app/shared", "imported/shared", "lib");
    let root = quint
        .sandbox
        .path()
        .canonicalize()
        .expect("the sandbox has a real path");
    let map = quint.sandbox.read("fake/parsed/counter.sourcemap.json");
    quint.sandbox.write(
        "fake/parsed/counter.sourcemap.json",
        &map.replace("ROOT", &root.join("app").to_string_lossy()),
    );
    let first = quint.earnest(&["verify"]);
    first.exits(1);
    let again = quint.earnest(&["verify"]);
    again.exits(1);
    assert!(
        again.model_line("counter").contains(&"(cached)".to_owned()),
        "nothing changed\n{again}"
    );
    quint.sandbox.write(
        "app/shared/lib.qnt",
        "module lib {\n  pure val Limit = 6\n}\n",
    );
    let edited = quint.earnest(&["verify"]);
    edited.exits(1);
    assert!(
        !edited
            .model_line("counter")
            .contains(&"(cached)".to_owned()),
        "the file read from `../shared` changed, so the check is read again\n{edited}"
    );
    assert_ne!(
        edited.model_line("counter")[2],
        first.model_line("counter")[2],
        "with a limit of 6 the counter reaches more states\n{first}\n{edited}"
    );
}

fn with_stuck(variant: &str) -> Quint {
    let quint = Quint::new();
    quint
        .sandbox
        .write("fake/compiled/stuck.json", &sample("stuck.json"));
    quint.with_check("models", variant, "stuck");
    quint
}

fn verdicts(report: &serde_json::Value) -> Vec<(String, String)> {
    model(report, "stuck")["rules"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|rule| {
            (
                rule["id"].as_str().unwrap_or_default().to_owned(),
                rule["verdict"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter()
        .map(|(id, verdict)| ((*id).to_owned(), (*verdict).to_owned()))
        .collect()
}

#[test]
fn a_check_plays_the_runs_whose_names_end_in_test() {
    let quint = with_stuck("stuck");
    let run = quint.earnest(&["verify", "--json"]);
    run.exits(1);
    assert_eq!(
        verdicts(&run.json()),
        pairs(&[
            ("ok", "holds"),
            ("toTwoTest", "holds"),
            ("thirdTest", "broken"),
            ("withNondetTest", "holds"),
            ("assertedTest", "holds"),
            ("wrongExpectTest", "broken"),
        ]),
        "the invariant, then each run as quint test judges it\n{run}"
    );
}

#[test]
fn a_marked_run_is_played_and_one_marked_broken_is_met_when_it_breaks() {
    let quint = with_stuck("broken");
    let run = quint.earnest(&["verify", "--json"]);
    run.exits(0);
    assert_eq!(
        verdicts(&run.json()),
        pairs(&[
            ("ok", "holds"),
            ("toTwoTest", "holds"),
            ("thirdTest", "broken"),
            ("withNondetTest", "holds"),
            ("assertedTest", "holds"),
            ("wrongExpectTest", "broken"),
        ]),
        "every run is played, and the two marked broken pass by breaking\n{run}"
    );
}

#[test]
fn a_setup_prints_short_names_and_its_rule_is_selected_by_the_printed_name() {
    let quint = Quint::new();
    quint
        .sandbox
        .write("fake/compiled/SmallBits.json", &sample("smallbits.json"));
    quint.with_check("models", "smallbits", "clockbits");
    let run = quint.earnest(&["verify", "--rule", "allHeard"]);
    run.exits(1);
    let detail = run.detail("SmallBits");
    let path = crate::support::path_under(&detail, &["broken", "allHeard"]);
    assert!(path.actions().is_empty(), "the run stops at once\n{run}");
    assert!(
        detail
            .iter()
            .any(|line| line.trim() == "start  time = 0, seen = 0"),
        "the fields by their short names\n{run}"
    );
    assert!(
        !run.to_string().contains("SmallBits::"),
        "no flattened name is printed\n{run}"
    );
    let report = quint.earnest(&["verify", "--json"]).json();
    let ids: Vec<&str> = model(&report, "SmallBits")["rules"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|rule| rule["id"].as_str())
        .collect();
    assert_eq!(
        ids,
        ["allHeard", "timeAdvances", "fairHear", "leads"],
        "{report}"
    );
}

#[test]
fn a_pick_among_every_integer_is_reported_at_its_line_in_the_quint_file() {
    let quint = Quint::new();
    let fixture = |name: &str| {
        let path = repository()
            .join("crates/earnest_quint/fixtures")
            .join(name);
        fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("{} can't be read: {error}", path.display()))
    };
    let source = fixture("allnumbers.qnt");
    let (opening, rest) = source
        .split_once('\n')
        .expect("the module opens on the first line");
    let body = rest
        .trim_end()
        .strip_suffix('}')
        .expect("the module closes on the last line");
    quint.sandbox.write(
        "models/allnumbers.qnt",
        &format!("/// @check ok\n{opening}{body}  val ok = true\n}}\n"),
    );
    let run = quint.earnest(&["verify", "--json"]);
    run.exits(1);
    assert_eq!(
        problems(&run.json()),
        [(
            "models/allnumbers.qnt".to_owned(),
            4,
            30,
            "`nondet y`".to_owned(),
        )],
        "line 4 is `action step = {{ nondet y = Int.oneOf() x' = y }}`, and the pick starts at \
         `Int`, column 30\n{run}"
    );
    assert!(
        message_of(&run.json()).contains("`Int.oneOf()` picks among numbers without end"),
        "{run}"
    );
}

#[test]
fn model_and_rule_do_not_prepare_unselected_quint_siblings() {
    let sandbox = Sandbox::empty();
    sandbox.write(
        "specs/Selected.qnt",
        "/// @check selectedOk\n\
         module Selected {\n\
           var x: int\n\
           action init = x' = 0\n\
           action step = all { x < 2, x' = x + 1 }\n\
           val selectedOk = x <= 2\n\
         }\n",
    );
    sandbox.write(
        "specs/BrokenSibling.qnt",
        "/// @check brokenOk\n\
         module BrokenSibling {\n\
           var y: int\n\
           action init = y' = 0\n\
           action step = { nondet v = Int.oneOf() y' = v }\n\
           val brokenOk = y >= 0\n\
         }\n",
    );

    let by_model = sandbox.earnest(&["verify", "specs", "--model", "Selected", "--json"]);
    by_model.exits(0);
    let report = by_model.json();
    assert_eq!(models(&report).len(), 1, "{by_model}");
    assert_eq!(report["summary"]["unreadable"], 0, "{by_model}");
    assert_eq!(model(&report, "Selected")["status"], "pass", "{by_model}");

    let by_rule = sandbox.earnest(&["verify", "specs", "--rule", "selectedOk", "--json"]);
    by_rule.exits(0);
    let report = by_rule.json();
    assert_eq!(models(&report).len(), 1, "{by_rule}");
    assert_eq!(report["summary"]["unreadable"], 0, "{by_rule}");
    assert_eq!(model(&report, "Selected")["status"], "pass", "{by_rule}");
}

#[test]
fn streaming_verify_across_many_quint_setups_matches_across_jobs_and_cache() {
    let sandbox = Sandbox::empty();
    let mut source = String::from(
        "module Counter {\n\
           const LIMIT: int\n\
           var x: int\n\
           action init = x' = 0\n\
           action step = all { x < LIMIT, x' = x + 1 }\n\
           val inRange = x >= 0 and x <= LIMIT\n\
         }\n",
    );
    for limit in 1..=9 {
        use std::fmt::Write;
        let _ = write!(
            source,
            "\n/// @check inRange\n\
             module Setup{limit} {{\n\
               import Counter(LIMIT = {limit}).* from \"./Counters\"\n\
             }}\n"
        );
    }
    sandbox.write("specs/Counters.qnt", &source);

    let one_job = sandbox.earnest(&["verify", "specs", "--no-cache", "--jobs", "1", "--json"]);
    one_job.exits(0);
    let four_jobs = sandbox.earnest(&["verify", "specs", "--no-cache", "--jobs", "4", "--json"]);
    four_jobs.exits(0);
    let first = one_job.json();
    let second = four_jobs.json();
    assert_eq!(models(&first).len(), 9, "{one_job}");
    assert_eq!(
        models(&first)
            .iter()
            .map(|entry| (&entry["name"], &entry["states"], &entry["status"]))
            .collect::<Vec<_>>(),
        models(&second)
            .iter()
            .map(|entry| (&entry["name"], &entry["states"], &entry["status"]))
            .collect::<Vec<_>>(),
        "1 job and 4 jobs check the same setups in the same order"
    );

    let cached = sandbox.earnest(&["verify", "specs", "--json"]);
    cached.exits(0);
    let report = cached.json();
    assert!(
        models(&report)
            .iter()
            .all(|entry| entry["cached"] == serde_json::json!(true)),
        "every setup is served from cache on the second run\n{cached}"
    );
}

const DOMAINS_QUINT: &str = "/// @check ok\n\
module DifferCounter {\n\
  var x: int\n\
  action init = x' = 0\n\
  action step = all { x != 100, x' = x + 1 }\n\
  val ok = x <= 100\n\
}\n\n\
/// @check ok\n\
module FixedLengthFold {\n\
  var xs: List[int]\n\
  var count: int\n\
  action init = all { xs' = [0, 1, 2, 3], count' = 0 }\n\
  action step = all {\n\
    xs' = xs.foldl([], (acc, v) => acc.append(v)),\n\
    count' = xs.foldl(0, (acc, v) => acc + 1),\n\
  }\n\
  val ok = count <= 4\n\
}\n\n\
/// @check ok\n\
module UnboundedStepTwo {\n\
  var x: int\n\
  action init = x' = 0\n\
  action step = all { x != 99, x' = x + 2 }\n\
  val ok = x >= 0\n\
}\n";

#[test]
fn differ_guard_and_foldl_infer_packed_domains_and_report_with_domains_flag() {
    let sandbox = Sandbox::empty();
    sandbox.write("specs/Domains.qnt", DOMAINS_QUINT);

    let plain = sandbox.earnest(&["verify", "specs", "--model", "DifferCounter", "--json"]);
    plain.exits(0);
    assert!(
        model(&plain.json(), "DifferCounter")
            .get("domains")
            .is_none(),
        "default JSON omits domains unless --domains is passed\n{plain}"
    );

    let with_domains = sandbox.earnest(&[
        "verify",
        "specs",
        "--domains",
        "--max-states",
        "200",
        "--json",
    ]);
    with_domains.exits(1);
    let report = with_domains.json();

    let differ = model(&report, "DifferCounter");
    assert_eq!(differ["status"], "pass", "{with_domains}");
    assert_eq!(differ["states"], 101, "{with_domains}");
    assert_eq!(differ["domains"]["packedStorage"], true, "{differ}");
    assert_eq!(differ["domains"]["packedActions"], true, "{differ}");
    assert_eq!(
        differ["domains"]["fields"][0]["domain"], "int(0..=100)",
        "{differ}"
    );
    assert_eq!(
        differ["domains"]["fields"][0]["storage"], "packed-int",
        "{differ}"
    );
    assert!(
        differ["domains"]["fields"][0].get("reason").is_none(),
        "{differ}"
    );

    let fold = model(&report, "FixedLengthFold");
    assert_eq!(fold["status"], "pass", "{with_domains}");
    assert_eq!(fold["domains"]["packedStorage"], true, "{fold}");
    assert_eq!(
        fold["domains"]["fields"][0]["domain"], "list(int(0..=3), len <= 4)",
        "{fold}"
    );
    assert_eq!(
        fold["domains"]["fields"][1]["domain"], "int(0..=4)",
        "{fold}"
    );
    assert!(
        fold["domains"]["fields"][0].get("reason").is_none(),
        "{fold}"
    );

    let unbounded = model(&report, "UnboundedStepTwo");
    assert_eq!(unbounded["status"], "unfinished", "{with_domains}");
    assert_eq!(unbounded["domains"]["packedStorage"], true, "{unbounded}");
    assert_eq!(unbounded["domains"]["packedActions"], true, "{unbounded}");
    assert_eq!(
        unbounded["domains"]["fields"][0]["domain"], "guessed int(0..=65535)",
        "{unbounded}"
    );
    assert!(
        unbounded["domains"]["fields"][0]["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("`step`")),
        "{unbounded}"
    );

    let text = sandbox.earnest(&["verify", "specs", "--domains", "--max-states", "200"]);
    text.exits(1);
    assert!(
        text.stdout.contains("storage: packed")
            && text.stdout.contains("int(0..=100)")
            && text.stdout.contains("list(int(0..=3), len <= 4)")
            && text.stdout.contains("guessed int(0..=65535)"),
        "text output prints domain and packing details\n{text}"
    );
}

const UNBOUNDED_RECORD_QUINT: &str = "/// @check InTime\n\
module Lamps {\n\
  type Lamp = { lit: bool, since: int }\n\
  type Room = { now: int, door: bool, a: Lamp, b: Lamp, visits: int, mood: str }\n\
  var room: Room\n\
  pure val dark: Lamp = { lit: false, since: 0 }\n\
  def mayTick: bool = room.now < 6\n\
  def flipped(lamp: Lamp): Lamp = { lit: not(lamp.lit), since: room.now + 1 }\n\
  action init = room' = { now: 0, door: false, a: dark, b: dark, visits: 0, mood: \"calm\" }\n\
  action tick = all { mayTick, room' = { ...room, now: room.now + 1, door: not(room.door) } }\n\
  action switchA = all { mayTick, room' = { ...room, now: room.now + 1, a: flipped(room.a) } }\n\
  action switchB = all { mayTick, room' = { ...room, now: room.now + 1, b: flipped(room.b) } }\n\
  action visit = all {\n\
    mayTick,\n\
    room' = { ...room, now: room.now + 1, visits: room.visits + 1, mood: if (room.a.lit) \"glad\" else \"calm\" },\n\
  }\n\
  action step = any { tick, switchA, switchB, visit }\n\
  val InTime = room.now >= 0 and room.now <= 6\n\
}\n\n\
/// @check Fine\n\
module Kettle {\n\
  type Pot = { warm: int, on: bool }\n\
  var pot: Pot\n\
  action init = pot' = { warm: 2, on: false }\n\
  action heat = all {\n\
    not(pot.on) or 3 * pot.warm < 40,\n\
    pot' = { warm: if (pot.on) 3 * pot.warm else 2, on: true },\n\
  }\n\
  action cool = all { pot.on, pot' = { warm: 2, on: false } }\n\
  action step = any { heat, cool }\n\
  val Fine = pot.warm < 60\n\
}\n\n\
/// @check NeverBelowZero\n\
module Doubling {\n\
  type Pair = { n: int, x: int }\n\
  var pair: Pair\n\
  action init = pair' = { n: 0, x: 1 }\n\
  action double = all { pair.n < 24, pair' = { n: pair.n + 1, x: pair.x * 2 + 1 } }\n\
  action halve = all { pair.n < 24, pair' = { n: pair.n + 1, x: pair.x / 2 } }\n\
  action step = any { double, halve }\n\
  val NeverBelowZero = pair.x >= 0\n\
}\n";

#[test]
fn a_record_with_one_unbounded_count_stays_packed_and_names_the_update() {
    let sandbox = Sandbox::empty();
    sandbox.write("specs/Unbounded.qnt", UNBOUNDED_RECORD_QUINT);
    let run = sandbox.earnest(&["verify", "specs", "--domains", "--json"]);
    run.exits(0);
    let report = run.json();

    let lamps = model(&report, "Lamps");
    assert_eq!(lamps["status"], "pass", "{run}");
    assert_eq!(lamps["domains"]["packedStorage"], true, "{lamps}");
    assert_eq!(lamps["domains"]["packedActions"], true, "{lamps}");
    let room = &lamps["domains"]["fields"][0];
    assert!(
        room["domain"]
            .as_str()
            .is_some_and(|domain| domain.starts_with("guessed record")
                && domain.contains("visits: int(0..=65535)")
                && domain.contains("now: int(0..=6)")),
        "{room}"
    );
    assert!(
        room["reason"]
            .as_str()
            .is_some_and(|reason| reason.contains("`visit`")),
        "{room}"
    );

    let kettle = model(&report, "Kettle");
    assert_eq!(kettle["status"], "pass", "{run}");
    assert_eq!(kettle["domains"]["packedStorage"], true, "{kettle}");
    assert_eq!(kettle["domains"]["packedActions"], true, "{kettle}");
}

#[test]
fn values_past_a_guessed_range_give_the_same_states_and_verdicts() {
    let sandbox = Sandbox::empty();
    sandbox.write("specs/Unbounded.qnt", UNBOUNDED_RECORD_QUINT);
    for jobs in ["1", "3"] {
        let run = sandbox.earnest(&[
            "verify",
            "specs",
            "--model",
            "Doubling",
            "--domains",
            "--json",
            "--jobs",
            jobs,
        ]);
        run.exits(0);
        let report = run.json();
        let doubling = model(&report, "Doubling");
        assert_eq!(doubling["status"], "pass", "{run}");
        assert_eq!(doubling["states"], 325, "{run}");
        assert_eq!(doubling["domains"]["packedStorage"], true, "{doubling}");
    }
    sandbox.write(
        "specs/Unbounded.qnt",
        &UNBOUNDED_RECORD_QUINT.replace("pair.x >= 0", "pair.x < 100000"),
    );
    let broken = sandbox.earnest(&["verify", "specs", "--model", "Doubling", "--json"]);
    broken.exits(1);
    let report = broken.json();
    let doubling = model(&report, "Doubling");
    assert_eq!(doubling["status"], "fail", "{broken}");
    assert_eq!(doubling["rules"][0]["verdict"], "broken", "{doubling}");
}

const GUESSED_FAIRNESS_QUINT: &str = "module Porch {\n\
  const Last: int\n\
  type Lamp = { lit: bool, since: int }\n\
  type Door = { now: int, bell: bool, waiting: bool, lamp: Lamp, hall: Lamp, rings: int, answered: int, note: str }\n\
  var door: Door\n\
  def mayTick: bool = door.now < Last\n\
  def toggled(lamp: Lamp): Lamp = { lit: not(lamp.lit), since: door.now + 1 }\n\
  action init = door' = {\n\
    now: 0, bell: false, waiting: false,\n\
    lamp: { lit: false, since: 0 }, hall: { lit: false, since: 0 },\n\
    rings: 0, answered: 0, note: \"quiet\",\n\
  }\n\
  action ring = all {\n\
    mayTick,\n\
    not(door.waiting),\n\
    door' = { ...door, now: door.now + 1, bell: true, waiting: true, rings: door.rings + 9000, note: \"rung\" },\n\
  }\n\
  action answer = all {\n\
    door.waiting,\n\
    door' = { ...door, waiting: false, bell: false, answered: door.answered + 1, note: if (door.lamp.lit) \"seen\" else \"heard\" },\n\
  }\n\
  action switchLamp = all { mayTick, door' = { ...door, now: door.now + 1, lamp: toggled(door.lamp) } }\n\
  action switchHall = all { mayTick, door' = { ...door, now: door.now + 1, hall: toggled(door.hall) } }\n\
  action tick = all { mayTick, door' = { ...door, now: door.now + 1, bell: false } }\n\
  action step = any { ring, answer, switchLamp, switchHall, tick }\n\
  temporal fair = and {\n\
    answer.weakFair(Set(door)),\n\
    tick.weakFair(Set(door)),\n\
  }\n\
  val InTime = door.now >= 0 and door.now <= Last\n\
  val NoMoreAnswersThanRings = door.answered <= door.rings\n\
  temporal EveryRingIsAnswered = fair.implies(leadsTo(door.waiting, not(door.waiting)))\n\
  temporal TheBellStops = fair.implies(leadsTo(door.bell, not(door.bell)))\n\
}\n\n\
/// @check InTime, NoMoreAnswersThanRings, EveryRingIsAnswered, TheBellStops\n\
module Evening {\n\
  import Porch(Last = 13).*\n\
}\n";

fn domains_run(sandbox: &Sandbox, jobs: &str) -> Run {
    sandbox.earnest(&[
        "verify",
        "specs",
        "--no-cache",
        "--domains",
        "--json",
        "--jobs",
        jobs,
    ])
}

fn rule_verdicts(model: &Value) -> Vec<(String, String)> {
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

fn last_state(model: &Value, rule: usize) -> &Value {
    let steps = &model["rules"][rule]["path"]["steps"];
    &steps[steps.as_array().map_or(0, Vec::len).saturating_sub(1)]["state"][0]["value"]
}

#[test]
fn a_fairness_check_over_values_past_a_guessed_range_gives_the_same_states_and_verdicts() {
    let sandbox = Sandbox::empty();
    let broken_bell = GUESSED_FAIRNESS_QUINT.replace(
        "leadsTo(door.bell, not(door.bell))",
        "leadsTo(door.rings > 70000, door.answered > 99)",
    );
    for (source, status, expected) in [
        (GUESSED_FAIRNESS_QUINT, "pass", "holds"),
        (broken_bell.as_str(), "fail", "broken"),
    ] {
        sandbox.write("specs/Porch.qnt", source);
        for jobs in ["1", "3"] {
            let run = domains_run(&sandbox, jobs);
            run.exits(i32::from(status == "fail"));
            let report = run.json();
            let evening = model(&report, "Evening");
            assert_eq!(evening["status"], status, "{run}");
            assert_eq!(evening["states"], 75_576, "{run}");
            assert!(
                evening["domains"]["fields"][0]["domain"]
                    .as_str()
                    .is_some_and(|domain| domain.starts_with("guessed record")),
                "{evening}"
            );
            assert_eq!(
                rule_verdicts(evening),
                pairs(&[
                    ("InTime", "holds"),
                    ("NoMoreAnswersThanRings", "holds"),
                    ("EveryRingIsAnswered", "holds"),
                    ("TheBellStops", expected),
                ]),
                "{run}"
            );
        }
    }
    let run = sandbox.earnest(&["verify", "specs", "--json"]);
    run.exits(1);
    let report = run.json();
    let end = last_state(model(&report, "Evening"), 3);
    assert_eq!(end["rings"], 72_000, "{end}");
    assert_eq!(end["lamp"]["since"], 13, "{end}");
}

fn gauge_quint(module: &str, anchor: i64, checks: &str) -> String {
    format!(
        "/// @check {checks}\n\
module {module} {{\n\
  type Gauge = {{ n: int, up: int, down: int }}\n\
  var g: Gauge\n\
  action init = g' = {{ n: 0, up: {anchor}, down: {anchor} }}\n\
  action inc = all {{ g.n < 4, g' = {{ ...g, n: g.n + 1, up: g.up + 1 }} }}\n\
  action dec = all {{ g.n < 4, g' = {{ ...g, n: g.n + 1, down: g.down - 1 }} }}\n\
  action toTop = all {{ g.n < 4, g' = {{ ...g, n: g.n + 1, up: {anchor} + 65535 }} }}\n\
  action pastTop = all {{ g.n < 4, g' = {{ ...g, n: g.n + 1, up: {anchor} + 65536 }} }}\n\
  action toBottom = all {{ g.n < 4, g' = {{ ...g, n: g.n + 1, down: {anchor} - 65535 }} }}\n\
  action pastBottom = all {{ g.n < 4, g' = {{ ...g, n: g.n + 1, down: {anchor} - 65536 }} }}\n\
  action step = any {{ inc, dec, toTop, pastTop, toBottom, pastBottom }}\n\
  val Ordered = g.down <= g.up\n\
  val NeverPastTop = g.up != {top}\n\
  val NeverPastBottom = g.down != {bottom}\n\
}}\n",
        top = anchor + 65537,
        bottom = anchor - 65537,
    )
}

#[test]
fn values_at_and_one_past_both_ends_of_a_guessed_range_keep_states_and_verdicts() {
    let sandbox = Sandbox::empty();
    let all = "Ordered, NeverPastTop, NeverPastBottom";
    let source = [
        gauge_quint("EdgesPos", 11, "Ordered"),
        gauge_quint("EdgesNeg", -7, "Ordered"),
        gauge_quint("BrokenPos", 11, all),
        gauge_quint("BrokenNeg", -7, all),
    ]
    .join("\n");
    sandbox.write("specs/Gauges.qnt", &source);
    for jobs in ["1", "3"] {
        let run = domains_run(&sandbox, jobs);
        run.exits(1);
        let report = run.json();
        for name in ["EdgesPos", "EdgesNeg", "BrokenPos", "BrokenNeg"] {
            let gauge = model(&report, name);
            assert_eq!(gauge["states"], 100, "{name}: {run}");
            assert_eq!(gauge["domains"]["packedStorage"], true, "{name}: {gauge}");
            assert!(
                gauge["domains"]["fields"][0]["domain"]
                    .as_str()
                    .is_some_and(|domain| domain.starts_with("guessed record")),
                "{name}: {gauge}"
            );
        }
        for name in ["EdgesPos", "EdgesNeg"] {
            let gauge = model(&report, name);
            assert_eq!(gauge["status"], "pass", "{name}: {run}");
            assert_eq!(
                rule_verdicts(gauge),
                pairs(&[("Ordered", "holds")]),
                "{name}: {run}"
            );
        }
        for (name, anchor) in [("BrokenPos", 11), ("BrokenNeg", -7)] {
            let gauge = model(&report, name);
            assert_eq!(gauge["status"], "fail", "{name}: {run}");
            assert_eq!(
                rule_verdicts(gauge),
                pairs(&[
                    ("Ordered", "holds"),
                    ("NeverPastTop", "broken"),
                    ("NeverPastBottom", "broken"),
                ]),
                "{name}: {run}"
            );
            assert_eq!(last_state(gauge, 1)["up"], anchor + 65_537, "{name}");
            assert_eq!(last_state(gauge, 2)["down"], anchor - 65_537, "{name}");
        }
    }
}

const GUESSED_GROWN_QUINT: &str = "/// @check InTime, Small\n\
module Tally {\n\
  type Shop = { now: int, sales: int, shelf: int -> int }\n\
  var shop: Shop\n\
  action init = shop' = { now: 0, sales: 0, shelf: 0.to(299).mapBy(i => 0) }\n\
  action stock = all { shop.now < 6, shop' = { ...shop, now: shop.now + 1, shelf: shop.shelf.set(shop.now, 1) } }\n\
  action sell = all { shop.now < 6, shop' = { ...shop, now: shop.now + 1, sales: shop.sales * 2 + 40000 } }\n\
  action step = any { stock, sell }\n\
  val InTime = shop.now >= 0 and shop.now <= 6\n\
  val Small = shop.sales < 1000000\n\
}\n";

#[test]
fn a_guessed_field_in_grown_storage_is_not_outside_where_a_count_passes_the_guess() {
    let sandbox = Sandbox::empty();
    sandbox.write("specs/Tally.qnt", GUESSED_GROWN_QUINT);
    for jobs in ["1", "3"] {
        let run = domains_run(&sandbox, jobs);
        run.exits(1);
        let report = run.json();
        let tally = model(&report, "Tally");
        assert_eq!(tally["states"], 127, "{run}");
        assert!(
            tally["domains"]["fields"][0]["domain"]
                .as_str()
                .is_some_and(|domain| domain.starts_with("guessed record")),
            "{tally}"
        );
        assert_eq!(tally["domains"]["fields"][0]["storage"], "grown", "{tally}");
        assert_eq!(
            rule_verdicts(tally),
            pairs(&[("InTime", "holds"), ("Small", "broken")]),
            "{run}"
        );
        assert_eq!(last_state(tally, 1)["sales"], 1_240_000, "{run}");
    }
}

const LAMPS_QUINT: &str = "module Lamps {\n\
  const Last: int\n\
  type Lamp = { lit: bool, since: int, flips: int }\n\
  type Room = { now: int, door: bool, a: Lamp, b: Lamp, c: Lamp, visits: int, mood: str }\n\
  var room: Room\n\
  pure val dark: Lamp = { lit: false, since: 0, flips: 0 }\n\
  def mayTick: bool = room.now < Last\n\
  def flipped(lamp: Lamp): Lamp = { lit: not(lamp.lit), since: room.now + 1, flips: if (lamp.flips < 3) lamp.flips + 1 else lamp.flips }\n\
  action init = room' = { now: 0, door: false, a: dark, b: dark, c: dark, visits: 0, mood: \"calm\" }\n\
  action tick = all { mayTick, room' = { ...room, now: room.now + 1, door: not(room.door) } }\n\
  action switchA = all { mayTick, room' = { ...room, now: room.now + 1, a: flipped(room.a) } }\n\
  action switchB = all { mayTick, room' = { ...room, now: room.now + 1, b: flipped(room.b) } }\n\
  action switchC = all { mayTick, room' = { ...room, now: room.now + 1, c: flipped(room.c) } }\n\
  action visit = all {\n\
    mayTick,\n\
    room' = { ...room, now: room.now + 1, visits: room.visits + 1, mood: if (room.a.lit) \"glad\" else \"calm\" },\n\
  }\n\
  action step = any { tick, switchA, switchB, switchC, visit }\n\
  val InTime = room.now >= 0 and room.now <= Last\n\
}\n\n\
/// @check InTime\n\
module Evening {\n\
  import Lamps(Last = 12).*\n\
}\n";

#[test]
fn a_million_state_record_with_one_unbounded_count_runs_on_packed_rows() {
    let sandbox = Sandbox::empty();
    let guarded = LAMPS_QUINT.replace(
        "mayTick,\nroom' = { ...room, now: room.now + 1, visits",
        "mayTick,\nroom.visits < 9,\nroom' = { ...room, now: room.now + 1, visits",
    );
    for (source, states) in [(LAMPS_QUINT, 994_978), (guarded.as_str(), 994_436)] {
        sandbox.write("specs/Lamps.qnt", source);
        let run = domains_run(&sandbox, "2");
        run.exits(0);
        let report = run.json();
        let evening = model(&report, "Evening");
        assert_eq!(evening["states"], states, "{run}");
        assert_eq!(evening["domains"]["packedStorage"], true, "{evening}");
        assert_eq!(evening["domains"]["actions"]["flat"], 5, "{evening}");
        assert_eq!(evening["domains"]["actions"]["general"], 0, "{evening}");
    }
}

const BOUNDED_BEFORE_UNBOUNDED_QUINT: &str = "/// @check InTime\n\
module Order {\n\
  type R = { n: int, k: int }\n\
  var r: R\n\
  action init = r' = { n: 0, k: 0 }\n\
  action small = all { r.n < 10, r.k < 6, r' = { n: r.n + 1, k: r.k + 1 } }\n\
  action wild = all { r.k < 6, r' = { n: r.n * 3, k: r.k + 1 } }\n\
  action step = any { small, wild }\n\
  val InTime = r.k >= 0 and r.k <= 6\n\
}\n";

#[test]
fn the_report_names_the_unbounded_update_and_not_a_bounded_one_before_it() {
    let sandbox = Sandbox::empty();
    for source in [
        BOUNDED_BEFORE_UNBOUNDED_QUINT.to_owned(),
        BOUNDED_BEFORE_UNBOUNDED_QUINT.replace("any { small, wild }", "any { wild, small }"),
    ] {
        sandbox.write("specs/Order.qnt", &source);
        let run = domains_run(&sandbox, "1");
        run.exits(0);
        let report = run.json();
        let order = model(&report, "Order");
        let reason = order["domains"]["fields"][0]["reason"].as_str();
        assert!(
            reason.is_some_and(|reason| reason.contains("`wild`") && !reason.contains("`small`")),
            "{order}"
        );
    }
}
