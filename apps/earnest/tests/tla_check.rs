//! Checks native TLA+ verdicts, configuration selection and exit codes.

use std::fs;

use assert_cmd::Command;
use predicates::str::contains;

#[test]
fn checks_module_with_sibling_or_explicit_configuration() {
    let directory = tempfile::tempdir().expect("test folder");
    let module = directory.path().join("Switch.tla");
    fs::write(
        &module,
        r"---- MODULE Switch ----
VARIABLE on
Init == on = FALSE
Next == on' = ~on
Off == ~on
====",
    )
    .expect("write module");
    fs::write(
        module.with_extension("cfg"),
        "INIT Init NEXT Next INVARIANT Off",
    )
    .expect("write configuration");
    let alternative = directory.path().join("other.cfg");
    let check = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_earnest"));
        command.arg("check").arg(&module);
        command
    };
    check().assert().code(1).stdout(contains(
        "Invariant Off is violated.\nState 1:\non = FALSE\nState 2:\non = TRUE",
    ));
    fs::write(&alternative, "INIT Init NEXT Next").expect("write alternative");
    check()
        .arg("--config")
        .arg(&alternative)
        .assert()
        .success()
        .stdout(contains(
            "Passed\n3 states generated, 2 distinct states found",
        ));
    fs::write(&alternative, "INIT Init").expect("omit next action");
    check()
        .arg("--config")
        .arg(&alternative)
        .assert()
        .code(2)
        .stderr(contains("No next state actions"));
}

#[test]
fn loads_a_module_from_an_extra_library() {
    let directory = tempfile::tempdir().expect("test folder");
    let library = tempfile::tempdir().expect("library folder");
    fs::write(
        library.path().join("Defaults.tla"),
        "---- MODULE Defaults ----\nStart == 0\n====",
    )
    .expect("write library");
    let module = directory.path().join("Example.tla");
    fs::write(&module, "---- MODULE Example ----\nEXTENDS Defaults\nVARIABLE x\nInit == x = Start\nNext == UNCHANGED x\n====").expect("write module");
    fs::write(module.with_extension("cfg"), "INIT Init NEXT Next").expect("write configuration");
    Command::new(env!("CARGO_BIN_EXE_earnest"))
        .arg("check")
        .arg(module)
        .arg("--library")
        .arg(library.path())
        .assert()
        .success()
        .stdout(contains("Passed"));
}
