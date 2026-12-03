//! A check of runs only that reaches five instances of one spec with a large sum type, prepared
//! from the typecheck of its file in about the memory of one instance. Each peak is measured in a
//! child process that runs this test again, since `VmHWM` is per process.

use earnest_quint::{Runs, Setup, Typechecked};
use std::env;
use std::io::Write;
use std::process::Command;

const VARIANTS: usize = 100;
const SETUPS: [&str; 3] = ["SetupA", "SetupB", "SetupC"];
const LIMITS: [usize; 5] = [3, 5, 4, 6, 7];
const KEPT_PER_BYTE_OF_TEXT: usize = 1;
const PEAK_TIMES: u64 = 3;
const CHILD: &str = "EARNEST_QUINT_SYNTAX_INSTANCES_CHILD";
const PEAK: &str = "peak KiB ";
const TEST: &str = "a_check_of_five_instances_is_prepared_in_about_the_memory_of_one";

fn spec() -> String {
    let variants: Vec<String> = (0..VARIANTS).map(|at| format!("V{at}(int)")).collect();
    let weights: Vec<String> = (0..VARIANTS)
        .map(|at| format!("    | V{at}(n) => n * {} + Bias", at + 1))
        .collect();
    let shifts: Vec<String> = (0..VARIANTS)
        .map(|at| format!("    | V{at}(n) => V{}(n + Limit)", (at + 1) % VARIANTS))
        .collect();
    format!(
        "module Spec {{
  const Limit: int
  const Bias: int
  type Kind = {}
  var x: int
  var k: Kind
  pure def weight(k: Kind): int = match k {{
{}
  }}
  pure def shift(k: Kind): Kind = match k {{
{}
  }}
  action init = all {{ x' = 0, k' = V0(0) }}
  action step = all {{ x < Limit, x' = x + 1, k' = shift(k) }}
  val total = weight(k)
}}
",
        variants.join(" | "),
        weights.join("\n"),
        shifts.join("\n")
    )
}

fn run(alias: &str, name: &str, steps: usize) -> String {
    let then = format!(".then({alias}::step)").repeat(steps);
    format!("  run {name}Test = {alias}::init{then}.expect({alias}::x == {steps})\n")
}

fn setup(name: &str, at: usize) -> String {
    let limit = LIMITS[at];
    format!(
        "\nmodule {name} {{\n  import Spec(Limit = {limit}, Bias = {at}) as I\n{}}}\n",
        run("I", &name.to_lowercase(), limit)
    )
}

fn repro(instances: usize) -> String {
    let setups = instances.min(SETUPS.len());
    let modules: String = SETUPS
        .iter()
        .take(setups)
        .enumerate()
        .map(|(at, name)| setup(name, at))
        .collect();
    let imported: Vec<String> = SETUPS
        .iter()
        .take(setups)
        .map(|name| format!("  import {name}.*\n"))
        .collect();
    let direct: Vec<String> = LIMITS
        .iter()
        .enumerate()
        .take(instances)
        .skip(setups)
        .map(|(at, limit)| {
            let alias = format!("D{at}");
            format!(
                "  import Spec(Limit = {limit}, Bias = {at}) as {alias}\n{}",
                run(&alias, &alias.to_lowercase(), *limit)
            )
        })
        .collect();
    format!(
        "{}{modules}\n/// @check\nmodule Check {{\n{}{}}}\n",
        spec(),
        imported.concat(),
        direct.concat()
    )
}

fn typechecked(text: &str) -> (Typechecked, usize) {
    let parsed = earnest_quint_syntax::read("repro.qnt", |path| {
        (path == "repro.qnt").then(|| text.to_owned())
    })
    .expect("the repro is read");
    let written = parsed
        .typecheck()
        .expect("the repro typechecks")
        .to_string();
    let read = Typechecked::read(&written).expect("the typecheck output is read");
    (read, written.len())
}

fn played(typechecked: &Typechecked, main: &str) -> Vec<String> {
    let built = typechecked
        .setup(&Setup::new(
            main,
            ("init", "step"),
            (&[], &[]),
            &Runs::Tests,
        ))
        .unwrap_or_else(|| panic!("{main} is built"));
    let model = earnest_quint::read_runs(main, &built, &Runs::Tests)
        .unwrap_or_else(|_| panic!("{main} is read"));
    model.rule_ids().map(str::to_owned).collect()
}

fn peak_kib() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .unwrap_or_default()
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .and_then(|rest| rest.trim().trim_end_matches(" kB").trim().parse().ok())
        .unwrap_or(0)
}

fn peak_of_preparing(instances: usize, main: &str) -> u64 {
    let output = Command::new(env::current_exe().expect("the test binary"))
        .args(["--exact", TEST, "--nocapture", "--test-threads", "1"])
        .env(CHILD, format!("{instances} {main}"))
        .output()
        .expect("the test runs alone");
    let printed = String::from_utf8_lossy(&output.stdout);
    printed
        .lines()
        .find_map(|line| line.split_once(PEAK))
        .and_then(|(_, kib)| kib.trim().parse().ok())
        .filter(|kib| *kib > 0)
        .unwrap_or_else(|| {
            panic!(
                "{instances} {main}: no peak read from `VmHWM` in /proc/self/status\n{printed}\n{}",
                String::from_utf8_lossy(&output.stderr)
            )
        })
}

fn prepared_alone(asked: &str) {
    let (instances, main) = asked.split_once(' ').expect("instances and a module");
    let instances = instances.parse().expect("a number of instances");
    let (typechecked, _) = typechecked(&repro(instances));
    drop(played(&typechecked, main));
    writeln!(std::io::stdout(), "{PEAK}{}", peak_kib()).expect("the peak is written");
}

#[test]
fn a_check_of_five_instances_is_prepared_in_about_the_memory_of_one() {
    if let Ok(asked) = env::var(CHILD) {
        prepared_alone(&asked);
        return;
    }
    let (one, _) = typechecked(&repro(1));
    let (five, five_text) = typechecked(&repro(5));
    let kept = format!("{five:?}").len();
    assert!(
        kept <= KEPT_PER_BYTE_OF_TEXT * five_text,
        "the typecheck of 5 instances, {five_text} bytes of text, is kept as {kept} bytes"
    );
    assert_eq!(played(&one, "Check").len(), 1, "the runs of 1 instance");
    assert_eq!(played(&five, "Check").len(), 5, "the runs of 5 instances");
    if !cfg!(target_os = "linux") {
        return;
    }
    let alone = peak_of_preparing(1, "Check");
    for main in ["Check", "SetupA"] {
        let among = peak_of_preparing(5, main);
        assert!(
            among <= alone * PEAK_TIMES,
            "preparing `{main}` in the file of 5 instances peaked at {among} KiB, more than \
             {PEAK_TIMES} times the {alone} KiB of `Check` of 1 instance"
        );
    }
}
