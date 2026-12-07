#![cfg(unix)]

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use crate::support::{Sandbox, model};

const TIME_LIMIT_GUARD: Duration = Duration::from_secs(30);

const NO_START: &str = "/// @check
module empty {
  var x: int
  action init = all { 1 == 2, x' = 0 }
  action step = x' = x + 1
  /// @check
  val small = x < 10
}
";

const TANK: &str = "/// @check
module tank {
  var level: int
  var drained: bool

  action init = all { level' = 1, drained' = false }
  action drain = all { level > 0, level' = level - 2, drained' = true }
  action leak = all { level > -1, level' = level - 1, drained' = false }
  action step = any { drain, leak }

  /// @check broken
  /// A drain takes the level below zero.
  val drainKeepsLevel = drained implies level >= 0
}
";

const RUNS_READ: usize = 60;
const ROUNDS_IN_A_RUN: usize = 1000;
const TERMS_IN_A_CONDITION: usize = 300;

fn slow_to_read() -> String {
    let mut terms = String::new();
    for term in 0..TERMS_IN_A_CONDITION {
        let _ = writeln!(terms, "    x != i * 1000 + {},", term + 10);
    }
    let mut runs = String::new();
    for run in 0..RUNS_READ {
        let _ = writeln!(
            runs,
            "  run walk{run}Test = init.then({ROUNDS_IN_A_RUN}.reps(i => move(i).expect(far(i))))"
        );
    }
    format!(
        "/// @check
module slow {{
  var x: int
  action init = x' = 0
  action move(i: int): bool = x' = (x + i) % 7
  def far(i: int): bool = and {{
{terms}  }}
  action step = move(1)
  /// @check
  val small = x < 7
{runs}}}
"
    )
}

#[test]
fn a_check_whose_start_gives_no_state_fails_with_a_no_start_finding() {
    let sandbox = Sandbox::empty();
    sandbox.write("specs/empty.qnt", NO_START);
    let run = sandbox.earnest(&["verify", "--no-cache", "specs/empty.qnt"]);
    run.exits(1);
    assert_eq!(
        run.model_line("empty").first().map(String::as_str),
        Some("fail"),
        "every rule holds in no state, which says nothing\n{run}"
    );
    let json = sandbox.earnest(&["verify", "--no-cache", "--json", "specs/empty.qnt"]);
    let report = json.json();
    let findings = &model(&report, "empty")["findings"];
    assert_eq!(findings[0]["kind"], "no-start", "{json}");
    assert_eq!(
        findings[0]["path"]["steps"],
        serde_json::json!([]),
        "{json}"
    );
}

#[test]
fn a_rule_that_names_its_bug_state_fails_once_the_bug_is_fixed() {
    let sandbox = Sandbox::empty();
    sandbox.write("specs/tank.qnt", TANK);
    let with_the_bug = sandbox.earnest(&["verify", "--no-cache", "specs/tank.qnt"]);
    with_the_bug.exits(0);
    assert!(
        with_the_bug
            .stdout
            .contains("broken  drainKeepsLevel  (expected)"),
        "the drain takes the level to -1\n{with_the_bug}"
    );
    sandbox.write(
        "specs/tank.qnt",
        &TANK.replace("level' = level - 2", "level' = 0"),
    );
    let fixed = sandbox.earnest(&["verify", "--no-cache", "specs/tank.qnt"]);
    fixed.exits(1);
    assert!(
        fixed
            .stdout
            .contains("holds  drainKeepsLevel  a counterexample was expected"),
        "`leak` still takes the level below zero, but not in a state a drain left\n{fixed}"
    );
}

#[test]
fn a_time_limit_stops_a_check_that_is_still_reading_its_runs() {
    let sandbox = Sandbox::empty();
    sandbox.write("specs/slow.qnt", &slow_to_read());
    let began = Instant::now();
    let run = sandbox.earnest(&[
        "verify",
        "--no-cache",
        "--time-limit",
        "1",
        "specs/slow.qnt",
    ]);
    let took = began.elapsed();
    run.exits(1);
    let line = run.model_line("slow");
    assert_eq!(
        line.first().map(String::as_str),
        Some("unfinished"),
        "runs left unread can't pass\n{run}"
    );
    assert!(
        line.iter().any(|field| field == "(time limit of 1 s)"),
        "the line names the whole limit, not what was left of it for the search\n{run}"
    );
    assert!(
        took < TIME_LIMIT_GUARD,
        "the limit stops the reading: {took:?}\n{run}"
    );
}
