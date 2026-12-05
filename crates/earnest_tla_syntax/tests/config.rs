//! Reading TLC configuration files as TLC's own reader does.

use earnest_tla_syntax::{ConfigValue, parse_config};

#[test]
fn every_section_reads() {
    let config = parse_config(
        "\\* a comment\nSPECIFICATION Spec\nCONSTANTS\n  N = 3\n  Procs = {p1, p2}\n  Name = \"a\"\n  F(1, TRUE) = {}\n  M!K = [Inner] 4\n  Init <- MCInit\n  Max <- [Inner] Bound\n(* nested (* comment *) *)\nINVARIANTS TypeOK Safe\nPROPERTY Live\nCONSTRAINT Small\nACTION_CONSTRAINT Steps\nSYMMETRY Perms\nVIEW View\nALIAS Alias\nPOSTCONDITION Done\nCHECK_DEADLOCK FALSE\n",
    )
    .expect("the configuration reads");
    assert_eq!(config.specification.as_deref(), Some("Spec"));
    assert_eq!(config.check_deadlock, Some(false));
    assert_eq!(config.invariants, ["TypeOK", "Safe"]);
    assert_eq!(config.constants.len(), 5, "five values");
    assert_eq!(config.constants[0].value, ConfigValue::Integer(3));
    assert_eq!(
        config.constants[1].value,
        ConfigValue::Set(vec![
            ConfigValue::Model("p1".to_owned()),
            ConfigValue::Model("p2".to_owned())
        ])
    );
    assert_eq!(config.constants[2].value, ConfigValue::Text("a".to_owned()));
    assert_eq!(
        config.constants[3].arguments,
        [ConfigValue::Integer(1), ConfigValue::Bool(true)]
    );
    assert_eq!(config.constants[4].name, "M!K");
    assert_eq!(config.constants[4].module.as_deref(), Some("Inner"));
    assert_eq!(config.overrides.len(), 2, "two replacements");
    assert_eq!(config.overrides[1].module.as_deref(), Some("Inner"));
}

#[test]
fn a_list_takes_every_token_up_to_the_next_keyword() {
    let config = parse_config("INVARIANT A, B\nINIT Init").expect("the configuration reads");
    assert_eq!(config.invariants, ["A", ",", "B"]);
    assert_eq!(config.init.as_deref(), Some("Init"));
}

#[test]
fn what_tlc_refuses_is_refused() {
    for text in [
        "INIT A INIT B",
        "INIT",
        "CHECK_DEADLOCK maybe",
        "CHECK_DEADLOCK TRUE CHECK_DEADLOCK TRUE",
        "CONSTANT N",
        "CONSTANT N = 99999999999",
        "CONSTANT N = \"a\\nb\"",
        "CONSTANT S = {1, 2",
        "Spec",
    ] {
        assert!(parse_config(text).is_err(), "{text}");
    }
}
