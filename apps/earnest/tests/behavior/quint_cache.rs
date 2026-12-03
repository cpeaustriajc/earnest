use std::fs;

use crate::support::{Run, Sandbox, without_timings};

const CACHED: &str = "(cached)";

const BASE: &str = "module Base {\n  pure val LIMIT = 3\n}\n";

const COUNTER: &str = "module Counter {
  import Base.* from \"./base\"
  var x: int
  action init = x' = 0
  action step = x' = if (x < LIMIT) x + 1 else 0
  val inRange = x <= LIMIT
}
";

const CHECK: &str = "/// @check inRange
module Check {
  import Counter.* from \"./counter\"
}
";

const SMALL: &str = "module Small {
  var y: int
  action init = y' = 0
  action step = y' = if (y < 2) y + 1 else y
  /// @check
  val small = y <= 2
}
";

const JUDGE: &str = "/// @check
module Judge {
  import Small.* from \"./small\"
}
";

fn specs() -> Sandbox {
    let sandbox = Sandbox::empty();
    for (name, text) in [
        ("base", BASE),
        ("counter", COUNTER),
        ("check", CHECK),
        ("small", SMALL),
        ("judge", JUDGE),
    ] {
        sandbox.write(&format!("specs/{name}.qnt"), text);
    }
    sandbox
}

fn is_cached(run: &Run, name: &str) -> bool {
    run.model_line(name)
        .last()
        .is_some_and(|field| field == CACHED)
}

fn states(run: &Run, name: &str) -> String {
    run.model_line(name).get(2).cloned().unwrap_or_default()
}

#[test]
fn an_edit_to_a_file_imported_through_another_file_checks_the_model_again() {
    let sandbox = specs();
    let first = sandbox.earnest(&["verify", "specs"]);
    first.exits(0);
    assert_eq!(states(&first, "Check"), "4 states", "{first}");
    let again = sandbox.earnest(&["verify", "specs"]);
    again.exits(0);
    assert!(is_cached(&again, "Check"), "unchanged\n{again}");
    assert!(is_cached(&again, "Judge"), "unchanged\n{again}");

    sandbox.write("specs/base.qnt", &BASE.replace("LIMIT = 3", "LIMIT = 5"));
    let changed = sandbox.earnest(&["verify", "specs"]);
    changed.exits(0);
    assert!(
        !is_cached(&changed, "Check"),
        "a file the check reads through another file changed\n{changed}"
    );
    assert_eq!(
        states(&changed, "Check"),
        "6 states",
        "the new limit\n{changed}"
    );
    assert!(
        is_cached(&changed, "Judge"),
        "a check that does not read the file stays cached\n{changed}"
    );
}

#[test]
fn a_mark_in_an_unchanged_file_is_judged_by_what_the_other_files_say_now() {
    let sandbox = specs();
    sandbox.earnest(&["verify", "specs"]).exits(0);
    sandbox.earnest(&["verify", "specs"]).exits(0);
    fs::remove_file(sandbox.path().join("specs/judge.qnt")).expect("the file can be removed");
    let alone = sandbox.earnest(&["verify", "specs"]);
    alone.exits(1);
    assert!(
        alone
            .stdout
            .contains("`small` is marked, and no check sees it"),
        "no check sees the mark in the unchanged file any more\n{alone}"
    );
    sandbox.write("specs/judge.qnt", JUDGE);
    let judged = sandbox.earnest(&["verify", "specs"]);
    judged.exits(0);
    assert!(is_cached(&judged, "Judge"), "{judged}");
    assert!(!judged.stdout.contains("no check sees it"), "{judged}");
}

#[test]
fn a_change_of_the_state_limit_or_the_time_limit_checks_the_model_again() {
    let sandbox = specs();
    sandbox
        .earnest(&["verify", "specs", "--max-states", "3"])
        .exits(1);
    let same = sandbox.earnest(&["verify", "specs", "--max-states", "3"]);
    same.exits(1);
    assert!(is_cached(&same, "Check"), "the same limit\n{same}");
    let more = sandbox.earnest(&["verify", "specs"]);
    more.exits(0);
    assert!(!is_cached(&more, "Check"), "another state limit\n{more}");
    assert_eq!(states(&more, "Check"), "4 states", "{more}");
    let timed = sandbox.earnest(&["verify", "specs", "--time-limit", "60"]);
    timed.exits(0);
    assert!(!is_cached(&timed, "Check"), "a time limit\n{timed}");
}

#[test]
fn one_model_of_a_cached_folder_is_given_alone() {
    let sandbox = specs();
    sandbox.earnest(&["verify", "specs"]).exits(0);
    let one = sandbox.earnest(&["verify", "specs", "--model", "Judge"]);
    one.exits(0);
    assert_eq!(one.model_lines().len(), 1, "{one}");
    assert!(is_cached(&one, "Judge"), "{one}");
}

#[test]
fn a_whole_cached_run_prints_what_a_run_cached_model_by_model_prints() {
    let sandbox = specs();
    sandbox.write(
        "specs/broken.qnt",
        "/// @check\nmodule Broken {\n  val x = \n}\n",
    );
    for arguments in [
        vec!["verify", "specs"],
        vec!["verify", "specs", "--json", "--domains"],
        vec!["verify", "specs", "--model", "Check"],
    ] {
        let first = sandbox.earnest(&arguments);
        let whole = sandbox.earnest(&arguments);
        fs::remove_dir_all(sandbox.path().join(".earnest/files"))
            .expect("the cache of whole files can be removed");
        let by_model = sandbox.earnest(&arguments);
        assert_eq!(whole.code, first.code, "{arguments:?}\n{whole}");
        assert_eq!(whole.code, by_model.code, "{arguments:?}\n{by_model}");
        assert_eq!(whole.stderr, by_model.stderr, "{arguments:?}");
        if arguments.contains(&"--json") {
            assert_eq!(
                without_timings(&whole.json()),
                without_timings(&by_model.json()),
                "{arguments:?}"
            );
        } else {
            assert_eq!(whole.stdout, by_model.stdout, "{arguments:?}");
        }
        assert!(
            whole.stdout.contains(CACHED) || whole.stdout.contains("\"cached\": true"),
            "{arguments:?}\n{whole}"
        );
    }
}

#[test]
fn an_old_checks_file_is_written_from_the_files_it_names_as_they_are_now() {
    let sandbox = specs();
    sandbox.write(
        "specs/earnest.quint.json",
        r#"{ "checks": [{ "file": "counter.qnt", "main": "Counter", "invariants": ["inRange"] }] }"#,
    );
    sandbox.earnest(&["verify", "specs"]).exits(1);
    let before = sandbox.earnest(&["verify", "specs"]);
    before.exits(1);
    assert!(before.stdout.contains("(`counter.qnt:1`)"), "{before}");
    sandbox.write("specs/counter.qnt", &format!("// moved down\n{COUNTER}"));
    let after = sandbox.earnest(&["verify", "specs"]);
    after.exits(1);
    assert!(
        after.stdout.contains("(`counter.qnt:2`)"),
        "the named file moved its module a line down\n{after}"
    );
}

#[test]
fn a_change_to_a_file_that_is_not_quint_leaves_every_check_cached() {
    let sandbox = specs();
    sandbox.earnest(&["verify", "specs"]).exits(0);
    sandbox.write("README.md", "# Specs\n\nChanged in this pull request.\n");
    sandbox.write("specs/notes.txt", "a note beside the checks\n");
    let again = sandbox.earnest(&["verify", "specs"]);
    again.exits(0);
    for name in ["Check", "Judge"] {
        assert!(is_cached(&again, name), "{name}\n{again}");
    }
}
