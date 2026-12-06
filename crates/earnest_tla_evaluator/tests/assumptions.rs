//! Checks each module in `tests/assumptions` against the lines TLC 1.8.0 printed for it, which
//! `tasks/tla/assumptions.py` records in the `.out` file beside it.
//!
//! TLC names the end of each place it reports, which earnest's syntax tree doesn't keep yet, so
//! both sides write every place as `<place>`.

use std::fs;
use std::path::{Path, PathBuf};

use earnest_tla_evaluator::check_assumptions;
use earnest_tla_syntax::{parse_config, read};

fn probes() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/assumptions")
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

fn earnest_lines(module: &Path) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(module).expect("the probe module is readable");
    let directory = module.parent().expect("the probe has a folder").to_owned();
    let load = move |name: &str| fs::read_to_string(directory.join(format!("{name}.tla"))).ok();
    let specification = read(&text, &load).expect("SANY accepts every probe");
    let config_text = fs::read_to_string(module.with_extension("cfg")).unwrap_or_default();
    let config = parse_config(&config_text).expect("TLC accepts every probe configuration");
    check_assumptions(&specification, &config).map_err(|unsupported| unsupported.to_string())
}

#[test]
fn assumptions_print_what_tlc_prints() {
    let mut modules: Vec<PathBuf> = fs::read_dir(probes())
        .expect("the probe folder is readable")
        .map(|entry| entry.expect("the probe folder lists").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "tla"))
        .collect();
    modules.sort();
    assert!(!modules.is_empty());
    let mut differences = Vec::new();
    for module in &modules {
        let expected_text =
            fs::read_to_string(module.with_extension("out")).expect("TLC's output was recorded");
        let expected: Vec<String> = expected_text.lines().map(masked).collect();
        let found: Vec<String> = match earnest_lines(module) {
            Ok(lines) => lines.iter().map(|line| masked(line)).collect(),
            Err(unsupported) => vec![unsupported],
        };
        if expected != found {
            differences.push(format!(
                "{}\n  TLC:     {expected:?}\n  earnest: {found:?}",
                module.display()
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn places_are_masked() {
    let line = "Error: Assumption line 4, col 8 to line 4, col 12 of module False is false.";
    assert_eq!(masked(line), "Error: Assumption <place> is false.");
}
