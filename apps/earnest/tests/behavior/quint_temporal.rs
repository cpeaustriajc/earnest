use std::fs;

use crate::support::{Run, Sandbox, actions, model, path_under, rule, steps};

const STOPS: &str =
    "the run may stop here, because no step it must take can change the state from here";

fn with_compiled(file: &str) -> Sandbox {
    let source = crate::support::repository().join("tasks/quint").join(file);
    let text = fs::read_to_string(&source)
        .unwrap_or_else(|error| panic!("{} can't be read: {error}", source.display()));
    let sandbox = Sandbox::empty();
    sandbox.write("module.json", &text);
    sandbox
}

fn verify(sandbox: &Sandbox, more: &[&str]) -> Run {
    let mut arguments = vec!["verify", "module.json"];
    arguments.extend_from_slice(more);
    sandbox.earnest(&arguments)
}

#[test]
fn each_temporal_property_of_fair2_has_the_verdict_tlc_gives() {
    let sandbox = with_compiled("probe/fair2.json");
    let run = verify(&sandbox, &["--json"]);
    run.exits(1);
    let report = run.json();
    let fair2 = model(&report, "fair2");
    assert_eq!(fair2["states"], 8, "TLC finds 8 distinct states\n{run}");
    for (id, verdict) in [
        ("hearFairOnly", "broken"),
        ("tickFairOnly", "holds"),
        ("bothFair", "holds"),
        ("bothFair#2", "holds"),
        ("stepFairH", "holds"),
    ] {
        let found = rule(fair2, id);
        assert_eq!(found["kind"], "eventually", "{id} is about runs\n{run}");
        assert_eq!(
            found["verdict"], verdict,
            "TLC says {id} is {verdict}\n{run}"
        );
    }
    let unfair = rule(fair2, "hearFairOnly");
    assert_eq!(
        unfair["reason"], STOPS,
        "after `hear` only `tick` can happen, and it need not\n{run}"
    );
    assert_eq!(unfair["repeatsFrom"], serde_json::Value::Null, "{run}");
}

#[test]
fn a_run_with_no_fairness_may_stop_in_its_start_state() {
    let sandbox = with_compiled("models/smallbits.json");
    let run = verify(&sandbox, &[]);
    run.exits(1);
    let detail = run.detail("SmallBits");
    let path = path_under(&detail, &["broken", "allHeard"]);
    assert!(path.actions().is_empty(), "the run stops at once\n{run}");
    assert!(
        detail.iter().any(|line| line.contains(STOPS)),
        "the stop is told apart from a state nothing can change\n{run}"
    );
}

#[test]
fn a_loop_fair_to_its_own_actions_is_reported_with_where_it_repeats() {
    let sandbox = with_compiled("models/swing.json");
    let run = verify(&sandbox, &["--json"]);
    run.exits(1);
    let report = run.json();
    let swing = model(&report, "swing");
    for id in ["swingFair", "stepFair"] {
        let found = rule(swing, id);
        assert_eq!(found["verdict"], "broken", "{id}\n{run}");
        assert_eq!(found["repeatsFrom"], 0, "{id} loops from the start\n{run}");
        assert_eq!(found["reason"], "steps 1 to 2 can repeat forever", "{run}");
    }
    assert_eq!(rule(swing, "outFair")["verdict"], "holds", "{run}");
    let safe = rule(swing, "safe");
    assert_eq!(safe["verdict"], "holds", "`always(n <= 2)` holds\n{run}");
    assert_ne!(
        safe["kind"], "eventually",
        "`always` of a state is a plain rule\n{run}"
    );
}

#[test]
fn the_rule_option_checks_one_temporal_property() {
    let sandbox = with_compiled("probe/fair2.json");
    let run = verify(&sandbox, &["--json", "--rule", "tickFairOnly"]);
    run.exits(0);
    let report = run.json();
    let rules = model(&report, "fair2")["rules"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(rules.len(), 1, "only the property asked for\n{run}");
    assert_eq!(rules[0]["id"], "tickFairOnly", "{run}");
}

const SHELVES: &str = "/// @check Counted, CountedWhenOnlyTheStepIsFair, EmptiedOnceBothAreIn, CountedOnceOneIsIn
module Shelves {
  type Shelf = { count: int, items: Set[int], open: bool }
  var shelf: Shelf
  pure val Most = 600

  action init = shelf' = { count: 0, items: Set(), open: false }
  action add(p: int): bool = all {
    not(shelf.items.contains(p)),
    shelf' = { ...shelf, items: shelf.items.union(Set(p)) },
  }
  action count = all { shelf.count < Most, shelf' = { ...shelf, count: shelf.count + 1 } }
  action empty = all {
    shelf.items.contains(1),
    shelf.items.contains(2),
    shelf' = { ...shelf, items: Set(), open: not(shelf.open) },
  }
  action step = any {
    { nondet p = Set(1, 2).oneOf() add(p) },
    count,
    empty,
  }

  temporal stepFair = weakFair(step, shelf)
  temporal countFair = weakFair(count, shelf)

  temporal Counted = countFair.implies(eventually(shelf.count == Most))
  temporal CountedWhenOnlyTheStepIsFair = stepFair.implies(eventually(shelf.count == Most))
  temporal EmptiedOnceBothAreIn = stepFair.implies(
    leadsTo(shelf.items.contains(1) and shelf.items.contains(2), shelf.items.size() == 0)
  )
  temporal CountedOnceOneIsIn = stepFair.implies(leadsTo(shelf.items.contains(1), shelf.count == Most))
}
";

#[test]
fn rules_about_runs_over_a_record_laid_out_field_by_field_give_their_verdicts_and_loops() {
    let sandbox = Sandbox::empty();
    sandbox.write("specs/Shelves.qnt", SHELVES);
    for jobs in ["1", "3"] {
        let run = sandbox.earnest(&[
            "verify",
            "specs",
            "--no-cache",
            "--domains",
            "--json",
            "--jobs",
            jobs,
        ]);
        run.exits(1);
        let report = run.json();
        let shelves = model(&report, "Shelves");
        assert_eq!(
            shelves["states"], 4_808,
            "601 counts, 4 sets of items, open or not\n{run}"
        );
        assert_eq!(
            shelves["domains"]["fields"][0]["storage"], "flat",
            "the record has too many values to list\n{shelves}"
        );
        assert_eq!(rule(shelves, "Counted")["verdict"], "holds", "{run}");
        assert_eq!(
            rule(shelves, "EmptiedOnceBothAreIn")["verdict"],
            "holds",
            "{run}"
        );
        for (id, repeats_from, reason, last) in [
            (
                "CountedWhenOnlyTheStepIsFair",
                0,
                "steps 1 to 6 can repeat forever",
                serde_json::json!([]),
            ),
            (
                "CountedOnceOneIsIn",
                1,
                "steps 2 to 7 can repeat forever",
                serde_json::json!([1]),
            ),
        ] {
            let found = rule(shelves, id);
            assert_eq!(found["verdict"], "broken", "{id}\n{run}");
            assert_eq!(found["repeatsFrom"], repeats_from, "{id}\n{run}");
            assert_eq!(found["reason"], reason, "{id}\n{run}");
            let path = &found["path"];
            assert_eq!(
                actions(path)[..6],
                ["add", "add", "empty", "add", "add", "empty"],
                "{id} adds both and empties twice, never counting\n{run}"
            );
            let end = &steps(path).last().expect("a step")["state"][0]["value"];
            assert_eq!(end["count"], 0, "{id}\n{run}");
            assert_eq!(end["items"], last, "{id}\n{run}");
        }
    }
}
