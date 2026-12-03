use serde_json::Value;

use crate::support::{Sandbox, model, rule};

const DOOR: &str = "module Door {
  var count: int
  action init = count' = 0
  action step = count' = if (count < 3) count + 1 else count
  action badInit = count' = 5
  action badStep = count' = if (count < 9) count + 2 else count
  action jump(n: int): bool = count' = n
  val small = count <= 3
  val bug = count > 3
  val guarded = bug implies count <= 9
  run badTest = badInit.then(badStep).expect(count == 7)
}

/// @check init = badInit, step = badStep, guarded
/// @check broken small
module Bad {
  import Door.*
}

/// @check init = D::badInit,
///   step = D::badStep, D::guarded
module Named {
  import Door as D
}

/// @check small
module Good {
  import Door.*
}
";

const WRONG: &str = "module Door {
  var count: int
  action init = count' = 0
  action step = count' = if (count < 3) count + 1 else count
  action badInit = count' = 5
  action jump(n: int): bool = count' = n
  val small = count <= 3
  /// @check init = badInit
  val onDefinition = count >= 0
}

/// @check init = nowhere, small
module Unseen {
  import Door.*
}

/// @check init = small, step = jump, small
module NotActions {
  import Door.*
}

/// @check init = badInit, init = init, small
/// @check broken small
module Twice {
  import Door.*
}

/// @check init =, small
module Empty {
  import Door.*
}

/// @check step = count + 1, small
module Expression {
  import Door.*
}

/// @check init = badInit, small
module NoStep {
  var n: int
  action badInit = n' = 0
  val small = n < 3
}
";

fn verdicts(report: &Value, name: &str) -> Vec<(String, String)> {
    model(report, name)["rules"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|each| {
            (
                each["id"].as_str().unwrap_or_default().to_owned(),
                each["verdict"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter()
        .map(|(id, verdict)| ((*id).to_owned(), (*verdict).to_owned()))
        .collect()
}

fn problems(report: &Value) -> Vec<(u64, String, String)> {
    report["unreadable"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|problem| {
            (
                problem["line"].as_u64().unwrap_or_default(),
                problem["feature"].as_str().unwrap_or_default().to_owned(),
                problem["message"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

#[test]
fn a_check_that_names_its_init_and_step_searches_from_them_as_quint_verify_does() {
    let sandbox = Sandbox::empty();
    sandbox.write("specs/door.qnt", DOOR);
    let report = sandbox
        .earnest(&["verify", "--json", "--no-cache", "specs"])
        .exits(0)
        .json();
    for (main, states) in [("Bad", 3), ("Named", 3), ("Good", 4)] {
        assert_eq!(
            model(&report, main)["states"],
            states,
            "`quint verify --backend tlc --main {main}` finds {states} distinct states\n{report}"
        );
    }
    assert_eq!(
        verdicts(&report, "Bad"),
        pairs(&[
            ("guarded", "holds"),
            ("small", "broken"),
            ("badTest", "holds")
        ]),
        "`--init badInit --step badStep`: `guarded` holds and `small` breaks in the start state"
    );
    assert_eq!(rule(model(&report, "Bad"), "small")["expected"], "broken");
    assert_eq!(
        verdicts(&report, "Named"),
        pairs(&[("guarded", "holds"), ("badTest", "holds")]),
        "`--init D::badInit --step D::badStep`"
    );
    assert_eq!(
        verdicts(&report, "Good"),
        pairs(&[("small", "holds"), ("badTest", "holds")]),
        "the module's own `init` and `step`"
    );
}

#[test]
fn a_changed_choice_of_init_is_searched_again_and_not_read_from_the_cache() {
    let sandbox = Sandbox::empty();
    sandbox.write("specs/door.qnt", DOOR);
    let first = sandbox.earnest(&["verify", "--json", "specs"]).json();
    assert_eq!(model(&first, "Bad")["states"], 3, "{first}");
    sandbox.write(
        "specs/door.qnt",
        &DOOR.replace("init = badInit, step = badStep", "step = badStep"),
    );
    let again = sandbox.earnest(&["verify", "--json", "specs"]).json();
    assert_eq!(
        model(&again, "Bad")["states"],
        6,
        "from `init`, `badStep` reaches 0, 2, 4, 6, 8 and 10, as `quint verify --step badStep` \
         does\n{again}"
    );
}

#[test]
fn each_mistake_in_a_chosen_init_or_step_is_unreadable_at_the_mark_and_says_what_to_write() {
    let sandbox = Sandbox::empty();
    sandbox.write("specs/wrong.qnt", WRONG);
    let run = sandbox.earnest(&["verify", "--json", "--no-cache", "specs"]);
    run.exits(1);
    let report = run.json();
    let found = problems(&report);
    let expected: [(u64, &str, &str); 9] = [
        (
            8,
            "`onDefinition`",
            "only the mark of a check's module does: move `init = ...` and `step = ...`",
        ),
        (12, "`module Unseen`", "`Unseen` does not see `nowhere`"),
        (
            17,
            "`module NotActions`",
            "`small` is a `val`: `init =` names an `action` with no parameters",
        ),
        (
            17,
            "`module NotActions`",
            "`jump` is an `action` with parameters: `step =` names an `action`",
        ),
        (
            22,
            "`module Twice`",
            "the doc comment chooses `init =` twice",
        ),
        (23, "`module Twice`", "names `small` under two marks"),
        (
            28,
            "`module Empty`",
            "the mark holds `init =` with no name after it: write the action the check starts \
             with, as `/// @check init = name`",
        ),
        (
            33,
            "`module Expression`",
            "`count + 1` is not a name: a mark names an action and holds no expression",
        ),
        (
            38,
            "`module NoStep`",
            "it sees no `step`: name the action to search with in the module's mark, `/// @check \
             step = ...`",
        ),
    ];
    for (line, feature, says) in expected {
        assert!(
            found.iter().any(|(at, named, message)| *at == line
                && named == feature
                && message.contains(says)),
            "{feature} at line {line} says {says:?}: {found:#?}"
        );
    }
    assert_eq!(found.len(), expected.len(), "{found:#?}");
    assert!(
        report["models"].as_array().is_none_or(Vec::is_empty),
        "nothing is judged: {report}"
    );
}

const LEFT_OVER: &str = r#"{ "checks": [
  { "file": "door.qnt", "main": "Door", "init": "badInit", "step": "badStep", "invariants": ["guarded"] },
  { "file": "door.qnt", "main": "Door", "step": "count' = count", "invariants": ["small"] },
  { "file": "door.qnt", "main": "Own", "name": "OwnBad", "init": "badInit", "step": "badStep", "invariants": ["extra"] }
] }"#;

const OWN: &str = "
module Own {
  import Door.*
  val extra = count >= 0
}
";

#[test]
fn a_left_over_entry_with_another_init_or_step_is_told_to_name_them_in_the_mark() {
    let sandbox = Sandbox::empty();
    let door = DOOR.split("/// @check init").next().unwrap_or_default();
    sandbox.write("old/door.qnt", &format!("{door}{OWN}"));
    sandbox.write("old/earnest.quint.json", LEFT_OVER);
    let run = sandbox.earnest(&["verify", "--json", "old"]);
    run.exits(1);
    let found = problems(&run.json());
    let [(_, _, message)] = found.as_slice() else {
        panic!("one problem: {run}");
    };
    for written in [
        "1. `door.qnt`, the check of `Door`: write these lines above `module Door` \
         (`door.qnt:1`):\n      /// @check init = badInit, step = badStep, guarded\n",
        "then write this line in the copy in place of its own `action step`:\n      action \
         step = count' = count\n",
        "import Door as V\n      and write these lines above `module OwnBad`:\n      /// @check \
         init = V::badInit, step = V::badStep, extra",
    ] {
        assert!(
            message.contains(written),
            "a name goes in the mark, and an expression stays an action: {written}\nin\n{message}"
        );
    }
    assert!(
        !message.contains("action init"),
        "no `action init` is written for a name\n{message}"
    );
}

const TANK: &str = "/// @check
/// @check bounded
/// @check broken init = bugInit, overflows
/// @check bounded
module Tank {
  var level: int
  action init = level' = 0
  action bugInit = level' = 4
  action step = level' = if (level < 5) level + 1 else level

  /// @check
  val small = level <= 5
  val bounded = level <= 5
  val overflows = level <= 4
  run fillTest = init.then(step).expect(level == 1)
}
";

#[test]
fn a_mark_that_chooses_its_own_start_on_a_module_with_marks_is_a_check_of_its_own() {
    let sandbox = Sandbox::empty();
    sandbox.write("specs/tank.qnt", TANK);
    let run = sandbox.earnest(&["verify", "--json", "--no-cache", "specs"]);
    let report = run.exits(0).json();
    assert_eq!(
        verdicts(&report, "Tank"),
        pairs(&[
            ("small", "holds"),
            ("bounded", "holds"),
            ("fillTest", "holds")
        ]),
        "the module's own `init` and `step`, with its runs: {report}"
    );
    let bug = model(&report, "Tank (init = bugInit)");
    assert_eq!(
        verdicts(&report, "Tank (init = bugInit)"),
        pairs(&[("overflows", "broken"), ("bounded", "holds")]),
        "only the names of its own lines, searched from `bugInit`, and no runs: {report}"
    );
    assert_eq!(rule(bug, "overflows")["expected"], "broken", "{report}");
    assert_eq!(
        bug["states"], 2,
        "as `quint verify --init bugInit --invariants bounded` finds: {report}"
    );
    sandbox
        .earnest(&[
            "verify",
            "--no-cache",
            "specs",
            "--model",
            "Tank (init = bugInit)",
        ])
        .exits(0);
}

const BOTH_BROKEN: &str = "/// @check first
/// @check broken init = alternate, first
/// @check broken init = alternate, second
module BothBroken {
  var x: int
  action init = x' = 0
  action alternate = x' = 1
  action step = x' = x
  val first = x < 1
  val second = x == 0
}
";

#[test]
fn two_alternate_start_broken_marks_both_keep_expected_broken_in_json() {
    let sandbox = Sandbox::empty();
    sandbox.write("specs/BothBroken.qnt", BOTH_BROKEN);
    for flags in [
        &["verify", "specs/BothBroken.qnt", "--no-cache", "--json"][..],
        &["verify", "specs/BothBroken.qnt", "--json"][..],
        &["verify", "specs/BothBroken.qnt", "--json"][..],
    ] {
        let run = sandbox.earnest(flags);
        run.exits(0);
        let report = run.json();
        let listed = report["models"]
            .as_array()
            .unwrap_or_else(|| panic!("models array: {report}"));
        assert_eq!(listed.len(), 3, "{report}");
        assert_eq!(listed[0]["name"], "BothBroken", "{report}");
        assert_eq!(rule(&listed[0], "first")["verdict"], "holds", "{report}");
        assert!(
            rule(&listed[0], "first").get("expected").is_none(),
            "{report}"
        );
        assert_eq!(
            listed[1]["name"], "BothBroken (init = alternate)",
            "{report}"
        );
        assert_eq!(rule(&listed[1], "first")["verdict"], "broken", "{report}");
        assert_eq!(rule(&listed[1], "first")["expected"], "broken", "{report}");
        assert_eq!(
            listed[2]["name"], "BothBroken (init = alternate)",
            "{report}"
        );
        assert_eq!(rule(&listed[2], "second")["verdict"], "broken", "{report}");
        assert_eq!(rule(&listed[2], "second")["expected"], "broken", "{report}");
    }
    sandbox.write(
        "specs/BothBroken.qnt",
        &BOTH_BROKEN.replace("val second = x == 0", "val second = x <= 1"),
    );
    let unmet = sandbox.earnest(&["verify", "specs/BothBroken.qnt", "--no-cache", "--json"]);
    unmet.exits(1);
    let report = unmet.json();
    let listed = report["models"]
        .as_array()
        .unwrap_or_else(|| panic!("models array: {report}"));
    assert_eq!(rule(&listed[2], "second")["verdict"], "holds", "{report}");
    assert_eq!(rule(&listed[2], "second")["expected"], "broken", "{report}");
}
