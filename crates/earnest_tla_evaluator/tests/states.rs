//! Checks all 58 probes in `tests/states` against TLC 1.8.0's `.out` files, plus evaluator
//! methods.
//!
//! Places compare as `<place>`: the syntax tree doesn't keep where an expression ends, matching
//! `tests/assumptions.rs`.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use earnest_tla_evaluator::{EvaluationFailure, SpecificationEvaluator, State};
use earnest_tla_syntax::{Config, ConfigValue, Specification, parse_config, read};
use earnest_tla_values::{Value, ValueError};

#[derive(Clone, Copy, PartialEq, Eq)]
enum LabelMode {
    Fingerprint,
    Model,
}

fn probes() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/states")
}

fn masked(line: &str) -> String {
    let mut output = String::new();
    let mut rest = line;
    while let Some(start) = rest.find("line ") {
        let Some(end) = rest[start..].find(" of module ") else {
            break;
        };
        let after_module = start + end + " of module ".len();
        let name_length = rest[after_module..]
            .find(|character: char| !(character.is_alphanumeric() || character == '_'))
            .unwrap_or(rest.len() - after_module);
        output.push_str(&rest[..start]);
        output.push_str("<place>");
        rest = &rest[after_module + name_length..];
    }
    output.push_str(rest);
    output
}

fn config_value_has_model(value: &ConfigValue) -> bool {
    match value {
        ConfigValue::Model(_) => true,
        ConfigValue::Set(elements) => elements.iter().any(config_value_has_model),
        _ => false,
    }
}

fn configuration_label_mode(configuration: &Config) -> LabelMode {
    if configuration
        .constants
        .iter()
        .any(|constant| config_value_has_model(&constant.value))
    {
        LabelMode::Model
    } else {
        LabelMode::Fingerprint
    }
}

fn load_probe(module: &Path) -> (Specification, Config) {
    let text = fs::read_to_string(module).expect("the probe module is readable");
    let directory = module.parent().expect("the probe has a folder").to_owned();
    let load = move |name: &str| fs::read_to_string(directory.join(format!("{name}.tla"))).ok();
    let specification = read(&text, &load).expect("SANY accepts every probe");
    let configuration_text =
        fs::read_to_string(module.with_extension("cfg")).expect("the probe config is readable");
    let configuration =
        parse_config(&configuration_text).expect("TLC accepts every probe configuration");
    (specification, configuration)
}

fn failure_lines(failure: &EvaluationFailure) -> Vec<String> {
    match failure {
        EvaluationFailure::Tlc(lines) => {
            let mut output = vec!["error".to_owned()];
            output.extend(lines.iter().cloned());
            output
        }
        EvaluationFailure::Unsupported(unsupported) => {
            vec![format!("unsupported: {unsupported}")]
        }
        other => vec![format!("unexpected failure: {other}")],
    }
}

fn value_error_lines(error: &ValueError) -> Vec<String> {
    vec!["error".to_owned(), format!("Error: {}", error.message())]
}

fn explore_probe(module: &Path, expected_text: &str) -> Vec<String> {
    let (specification, configuration) = load_probe(module);
    let label_mode = configuration_label_mode(&configuration);
    if !expected_text.starts_with("error\n") {
        let expects_model = expected_text.lines().any(|line| line == "state <model>");
        assert_eq!(
            label_mode == LabelMode::Model,
            expects_model,
            "model-value label mode matches recorded .out for {}",
            module.display()
        );
    }

    let mut evaluator = match SpecificationEvaluator::new(&specification, &configuration) {
        Ok(created) => created,
        Err(failure) => return failure_lines(&failure),
    };
    let initial = match evaluator.initial_states() {
        Ok(states) => states,
        Err(failure) => return failure_lines(&failure),
    };
    run_breadth_first_search(module, &mut evaluator, initial, label_mode)
}

fn run_breadth_first_search(
    module: &Path,
    evaluator: &mut SpecificationEvaluator,
    initial: Vec<State>,
    label_mode: LabelMode,
) -> Vec<String> {
    let mut generated = initial.len();
    let mut depth = 0usize;
    let mut seen: HashSet<u64> = HashSet::new();
    let mut distinct: Vec<(u64, State)> = Vec::new();
    let mut queue: VecDeque<(State, usize)> = VecDeque::new();

    for state in initial {
        let fingerprint = match state.fingerprint() {
            Ok(value) => value.raw(),
            Err(error) => return value_error_lines(&error),
        };
        if seen.insert(fingerprint) {
            depth = depth.max(1);
            queue.push_back((state.clone(), 1));
            distinct.push((fingerprint, state));
        }
    }

    while let Some((current, level)) = queue.pop_front() {
        let successors = match evaluator.next_states(&current) {
            Ok(states) => states,
            Err(failure) => return failure_lines(&failure),
        };
        generated += successors.len();
        for next in successors {
            let fingerprint = match next.fingerprint() {
                Ok(value) => value.raw(),
                Err(error) => return value_error_lines(&error),
            };
            if seen.insert(fingerprint) {
                let next_level = level + 1;
                depth = depth.max(next_level);
                queue.push_back((next.clone(), next_level));
                distinct.push((fingerprint, next));
            }
        }
    }

    if label_mode == LabelMode::Model {
        assert_eq!(
            seen.len(),
            distinct.len(),
            "expected every model-value state to have a distinct fingerprint in {}",
            module.display()
        );
    }

    format_probe_output(
        evaluator.variables(),
        &distinct,
        generated,
        depth,
        label_mode,
    )
}

fn format_probe_output(
    variables: &[String],
    distinct: &[(u64, State)],
    generated: usize,
    depth: usize,
    label_mode: LabelMode,
) -> Vec<String> {
    let mut entries: Vec<(u64, String)> = Vec::with_capacity(distinct.len());
    for (fingerprint, state) in distinct {
        let text = match state.print(variables) {
            Ok(formatted) => formatted,
            Err(error) => return value_error_lines(&error),
        };
        entries.push((*fingerprint, text));
    }
    entries.sort_by(|left, right| {
        let left_signed = i64::from_ne_bytes(left.0.to_ne_bytes());
        let right_signed = i64::from_ne_bytes(right.0.to_ne_bytes());
        left.1
            .cmp(&right.1)
            .then_with(|| left_signed.cmp(&right_signed))
    });

    let mut lines = vec![format!(
        "generated={generated} distinct={} depth={depth}",
        entries.len()
    )];
    for (fingerprint, text) in entries {
        let label = match label_mode {
            LabelMode::Fingerprint => format!("{fingerprint:016x}"),
            LabelMode::Model => "<model>".to_owned(),
        };
        lines.push(format!("state {label}"));
        if !text.is_empty() {
            lines.extend(text.lines().map(str::to_owned));
        }
    }
    lines
}

#[test]
fn state_probes_match_tlc() {
    let mut modules: Vec<PathBuf> = fs::read_dir(probes())
        .expect("the probe folder is readable")
        .map(|entry| entry.expect("the probe folder lists").path())
        .filter(|path| {
            path.extension().is_some_and(|extension| extension == "tla")
                && path.with_extension("cfg").exists()
        })
        .collect();
    modules.sort();
    assert_eq!(modules.len(), 58, "expected all 58 state probes");

    let mut differences = Vec::new();
    for module in &modules {
        let expected_text = fs::read_to_string(module.with_extension("out"))
            .expect("TLC output was recorded for the probe");
        let expected: Vec<String> = expected_text.lines().map(masked).collect();
        let found: Vec<String> = explore_probe(module, &expected_text)
            .into_iter()
            .map(|line| masked(&line))
            .collect();
        if expected != found {
            differences.push(format!(
                "{}\n  TLC:     {expected:?}\n  earnest: {found:?}",
                module.display()
            ));
        }
    }
    assert!(
        differences.is_empty(),
        "probe mismatches:\n{}",
        differences.join("\n")
    );
}

#[test]
fn places_are_masked() {
    let line = "Error: In evaluation, the identifier x is either undefined or not an operator.\nline 3, col 13 to line 3, col 13 of module InitReversedEq";
    assert_eq!(
        masked(line),
        "Error: In evaluation, the identifier x is either undefined or not an operator.\n<place>",
        "line and module place is masked to <place>"
    );
}

#[test]
fn evaluates_operators_in_state_and_transition() {
    let module = probes().join("DieHard.tla");
    let (specification, configuration) = load_probe(&module);
    let mut evaluator = SpecificationEvaluator::new(&specification, &configuration)
        .expect("DieHard initializes evaluator");
    let initial = evaluator
        .initial_states()
        .expect("DieHard computes initial states");
    assert_eq!(initial.len(), 1, "DieHard has one initial state");
    let start = &initial[0];

    let init_holds = evaluator
        .evaluate_in_state("Init", start)
        .expect("Init evaluates in initial state");
    assert!(
        matches!(init_holds, Value::Boolean(true)),
        "Init holds on the initial state"
    );

    let big_value = evaluator
        .evaluate_in_state("big", start)
        .expect("big variable reads in state");
    assert!(matches!(big_value, Value::Integer(0)), "big starts at 0");

    let successors = evaluator
        .next_states(start)
        .expect("DieHard computes successor states");
    let filled_small = successors
        .iter()
        .find(|state| matches!(state.get(1), Some(Value::Integer(3))))
        .expect("FillSmall produces small = 3");

    let init_after = evaluator
        .evaluate_in_state("Init", filled_small)
        .expect("Init evaluates on successor");
    assert!(
        matches!(init_after, Value::Boolean(false)),
        "Init is false once small = 3"
    );

    let fill_small_holds = evaluator
        .evaluate_in_transition("FillSmall", start, filled_small)
        .expect("FillSmall evaluates on transition");
    assert!(
        matches!(fill_small_holds, Value::Boolean(true)),
        "FillSmall holds for (0, 0) -> (0, 3)"
    );

    let fill_big_holds = evaluator
        .evaluate_in_transition("FillBig", start, filled_small)
        .expect("FillBig evaluates on transition");
    assert!(
        matches!(fill_big_holds, Value::Boolean(false)),
        "FillBig does not hold for (0, 0) -> (0, 3)"
    );
}

#[test]
fn collects_prints_across_states_in_tlc_order() {
    let module = probes().join("PrintInStates.tla");
    let (specification, configuration) = load_probe(&module);
    let mut evaluator = SpecificationEvaluator::new(&specification, &configuration)
        .expect("PrintInStates initializes evaluator");

    let initial = evaluator
        .initial_states()
        .expect("PrintInStates computes initial states");
    let mut seen: HashSet<u64> = HashSet::new();
    let mut queue: VecDeque<State> = VecDeque::new();
    for state in initial {
        let fingerprint = state
            .fingerprint()
            .expect("PrintInStates initial state fingerprints")
            .raw();
        if seen.insert(fingerprint) {
            queue.push_back(state);
        }
    }
    while let Some(current) = queue.pop_front() {
        for next in evaluator
            .next_states(&current)
            .expect("PrintInStates computes successors")
        {
            let fingerprint = next
                .fingerprint()
                .expect("PrintInStates successor fingerprints")
                .raw();
            if seen.insert(fingerprint) {
                queue.push_back(next);
            }
        }
    }

    assert_eq!(
        evaluator.take_printed(),
        vec!["\"init\"".to_owned(), "1".to_owned(), "2".to_owned()],
        "PrintT output matches TLC's evaluation order across Init and Next"
    );
    assert!(
        evaluator.take_printed().is_empty(),
        "take_printed clears previously collected lines"
    );
}

#[test]
fn orders_variables_lexicographically_and_reports_has_next() {
    let (variable_order_specification, variable_order_configuration) =
        load_probe(&probes().join("VarOrder.tla"));
    let variable_order =
        SpecificationEvaluator::new(&variable_order_specification, &variable_order_configuration)
            .expect("VarOrder initializes evaluator");
    assert_eq!(
        variable_order.variables(),
        &["a".to_owned(), "b".to_owned(), "z".to_owned()],
        "variables across EXTENDS are ordered lexicographically"
    );
    assert!(
        variable_order.has_next(),
        "VarOrder specifies NEXT so has_next is true"
    );

    let (formula_specification, formula_configuration) =
        load_probe(&probes().join("SpecBasic.tla"));
    let formula_evaluator =
        SpecificationEvaluator::new(&formula_specification, &formula_configuration)
            .expect("SpecBasic initializes evaluator");
    assert!(
        formula_evaluator.has_next(),
        "SpecBasic SPECIFICATION extracts a next-state action so has_next is true"
    );

    let (no_next_specification, no_next_configuration) = load_probe(&probes().join("NoNext.tla"));
    let no_next = SpecificationEvaluator::new(&no_next_specification, &no_next_configuration)
        .expect("NoNext initializes evaluator");
    assert!(
        !no_next.has_next(),
        "NoNext omits NEXT so has_next is false"
    );
}

fn bag_fingerprint_tag(
    table: &mut earnest_tla_values::InternTable,
    first_count: i32,
    second_count: i32,
) -> i32 {
    use earnest_tla_values::FunctionValue;
    use std::rc::Rc;

    let bag = Value::Function(Rc::new(FunctionValue::over_listed(
        vec![
            Value::String(table.intern("a")),
            Value::String(table.intern("b")),
        ],
        vec![Value::Integer(first_count), Value::Integer(second_count)],
    )));
    let bytes = bag
        .deep_normalized()
        .expect("bag normalizes cleanly")
        .fingerprint()
        .expect("bag fingerprints with FP64.Polys[0]")
        .raw()
        .to_le_bytes();
    i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

#[test]
fn standard_module_registers_bags_and_tlcfp_persist_across_states() {
    let specification_text = "\
---- MODULE StateBagsAndRegisters ----
EXTENDS Integers, Bags, TLC, TLCExt
VARIABLE bag
Init == TLCSet(1, 0) /\\ bag = SetToBag({\"a\", \"b\"})
Next == /\\ BagCardinality(bag) < 3
        /\\ bag' = bag (+) SetToBag({\"a\"})
        /\\ TLCSet(1, TLCGet(1) + 1)
Tag == TLCFP(bag)
Copies == CopiesIn(\"a\", bag)
Seen == TLCGet(1)
====
";
    let specification = read(specification_text, &|_| None)
        .expect("standard module test specification parses cleanly");
    let configuration = parse_config("INIT Init\nNEXT Next\n")
        .expect("standard module test configuration parses cleanly");
    let mut evaluator = SpecificationEvaluator::new(&specification, &configuration)
        .expect("SpecificationEvaluator accepts Bags, TLC, and TLCExt");

    let initial_states = evaluator
        .initial_states()
        .expect("initial states evaluate Bags and TLCSet");
    assert_eq!(initial_states.len(), 1, "Init produces one initial state");

    let mut table = earnest_tla_values::InternTable::new();
    let initial_tag = bag_fingerprint_tag(&mut table, 1, 1);

    let seen_initial = evaluator
        .evaluate_in_state("Seen", &initial_states[0])
        .expect("TLCGet(1) evaluates in initial state");
    assert!(
        seen_initial
            .equals(&Value::Integer(0))
            .expect("integer equality succeeds"),
        "TLCSet(1, 0) in Init persists to TLCGet(1) in state evaluation"
    );
    let copies_initial = evaluator
        .evaluate_in_state("Copies", &initial_states[0])
        .expect("CopiesIn evaluates in initial state");
    assert!(
        copies_initial
            .equals(&Value::Integer(1))
            .expect("integer equality succeeds"),
        "CopiesIn finds 1 copy of \"a\" in SetToBag({{\"a\", \"b\"}})"
    );
    let tag_initial = evaluator
        .evaluate_in_state("Tag", &initial_states[0])
        .expect("TLCFP evaluates in initial state");
    assert!(
        tag_initial
            .equals(&Value::Integer(initial_tag))
            .expect("integer equality succeeds"),
        "TLCFP matches the signed lower 32 bits of FP64.Polys[0]"
    );

    let successor_states = evaluator
        .next_states(&initial_states[0])
        .expect("Next evaluates bag union (+) and increments TLCGet(1)");
    assert_eq!(
        successor_states.len(),
        1,
        "Next produces one successor state"
    );

    let successor_tag = bag_fingerprint_tag(&mut table, 2, 1);
    let seen_successor = evaluator
        .evaluate_in_state("Seen", &successor_states[0])
        .expect("TLCGet(1) evaluates in successor state");
    assert!(
        seen_successor
            .equals(&Value::Integer(1))
            .expect("integer equality succeeds"),
        "TLCSet in Next persists updated register value across states"
    );
    let copies_successor = evaluator
        .evaluate_in_state("Copies", &successor_states[0])
        .expect("CopiesIn evaluates in successor state");
    assert!(
        copies_successor
            .equals(&Value::Integer(2))
            .expect("integer equality succeeds"),
        "CopiesIn finds 2 copies of \"a\" after bag (+)"
    );
    let tag_successor = evaluator
        .evaluate_in_state("Tag", &successor_states[0])
        .expect("TLCFP evaluates in successor state");
    assert!(
        tag_successor
            .equals(&Value::Integer(successor_tag))
            .expect("integer equality succeeds"),
        "TLCFP reflects updated bag fingerprint in successor state"
    );
    assert_ne!(
        successor_tag, initial_tag,
        "bag (+) produces a distinct TLCFP fingerprint from the initial bag"
    );
}
