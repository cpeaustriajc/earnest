//! Every configuration file that `tasks/tla/sany.py` recorded, read by earnest and compared with
//! what TLC's own reader took from it.

use earnest_tla_syntax::{Config, ConfigValue, parse_config};
use std::collections::BTreeMap;
use std::fmt::Write;

fn value(written: &ConfigValue) -> String {
    match written {
        ConfigValue::Integer(number) => number.to_string(),
        ConfigValue::Text(text) => format!("\"{text}\""),
        ConfigValue::Bool(true) => "TRUE".to_owned(),
        ConfigValue::Bool(false) => "FALSE".to_owned(),
        ConfigValue::Set(items) => {
            format!(
                "{{{}}}",
                items.iter().map(value).collect::<Vec<_>>().join(",")
            )
        }
        ConfigValue::Model(name) => name.clone(),
        other => format!("{other:?}"),
    }
}

fn as_tlc_prints_it(config: &Config) -> String {
    let one = |name: &Option<String>| name.clone().unwrap_or_default();
    let line = |constant: &earnest_tla_syntax::Constant| {
        let arguments = if constant.arguments.is_empty() {
            String::new()
        } else {
            let arguments: Vec<String> = constant.arguments.iter().map(value).collect();
            format!("({})", arguments.join(","))
        };
        format!("{}{arguments}={}", constant.name, value(&constant.value))
    };
    let constants: Vec<String> = config
        .constants
        .iter()
        .filter(|constant| constant.module.is_none())
        .map(line)
        .collect();
    let mut by_module: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for constant in &config.constants {
        if let Some(module) = &constant.module {
            by_module
                .entry(module)
                .or_default()
                .push(format!("{module}:{}", line(constant)));
        }
    }
    let module_constants: Vec<String> = by_module.into_values().flatten().collect();
    let mut overrides = BTreeMap::new();
    let mut module_overrides = BTreeMap::new();
    for replaced in &config.overrides {
        match &replaced.module {
            None => overrides.insert(replaced.name.clone(), replaced.with.clone()),
            Some(module) => module_overrides.insert(
                (module.clone(), replaced.name.clone()),
                replaced.with.clone(),
            ),
        };
    }
    let overrides: Vec<String> = overrides
        .iter()
        .map(|(name, with)| format!("{name}<-{with}"))
        .collect();
    let module_overrides: Vec<String> = module_overrides
        .iter()
        .map(|((module, name), with)| format!("{module}:{name}<-{with}"))
        .collect();
    let names = |list: &[String]| format!("[{}]", list.join("|"));
    format!(
        "init={};next={};spec={};view={};symmetry={};alias={};periodic={};reward={};deadlock={};constants=[{}];modconstants=[{}];overrides=[{}];modoverrides=[{}];invariants={};properties={};constraints={};actionconstraints={};postconditions={};possible={}",
        one(&config.init),
        one(&config.next),
        one(&config.specification),
        one(&config.view),
        one(&config.symmetry),
        one(&config.alias),
        one(&config.periodic),
        one(&config.reward),
        config.check_deadlock.unwrap_or(true),
        constants.join("|"),
        module_constants.join("|"),
        overrides.join("|"),
        module_overrides.join("|"),
        names(&config.invariants),
        names(&config.properties),
        names(&config.constraints),
        names(&config.action_constraints),
        names(&config.postconditions),
        names(&config.possible),
    )
}

#[test]
#[ignore = "needs the files that tasks/tla/sany.py records"]
fn every_configuration_reads_as_tlc_reads_it() {
    let recorded = std::env::var("EARNEST_TLA_CONFIG")
        .expect("EARNEST_TLA_CONFIG names the tlc_config.tsv that tasks/tla/sany.py writes");
    let recorded = std::fs::read_to_string(recorded).expect("tlc_config.tsv can be read");
    let mut differences = String::new();
    let mut compared = 0;
    for line in recorded.lines() {
        let (path, tlc) = line.split_once('\t').expect("a path and what TLC read");
        let bytes = std::fs::read(path).expect("the recorded file can be read");
        let earnest = match parse_config(&String::from_utf8_lossy(&bytes)) {
            Ok(config) => as_tlc_prints_it(&config),
            Err(_) => "ERROR".to_owned(),
        };
        compared += 1;
        if earnest != tlc {
            writeln!(
                differences,
                "{path}\n  TLC:     {tlc}\n  earnest: {earnest}"
            )
            .expect("text can be written");
        }
    }
    assert!(compared > 0, "tlc_config.tsv lists files");
    assert!(differences.is_empty(), "{differences}");
}
