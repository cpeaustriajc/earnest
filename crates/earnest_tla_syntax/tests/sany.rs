//! Every module that `tasks/tla/sany.py` recorded, read by earnest and compared with SANY.

use std::fmt::Write;

#[test]
#[ignore = "needs the files that tasks/tla/sany.py records"]
fn every_module_reads_as_sany_reads_it() {
    let recorded = std::env::var("EARNEST_TLA_SANY")
        .expect("EARNEST_TLA_SANY names the sany.tsv that tasks/tla/sany.py writes");
    let recorded = std::fs::read_to_string(recorded).expect("sany.tsv can be read");
    let mut differences = String::new();
    let mut compared = 0;
    for line in recorded.lines() {
        let (verdict, path) = line.split_once('\t').expect("a verdict and a path");
        if verdict == "SKIP" {
            continue;
        }
        let bytes = std::fs::read(path).expect("the recorded file can be read");
        let read = earnest_tla_syntax::parse(&String::from_utf8_lossy(&bytes));
        compared += 1;
        match (verdict, read) {
            ("OK", Ok(_)) | ("FAIL", Err(_)) | ("SEMANTIC", _) => {}
            ("OK", Err(problem)) => {
                writeln!(
                    differences,
                    "SANY reads {path}, earnest refuses it: {problem}"
                )
                .expect("text can be written");
            }
            _ => {
                writeln!(differences, "SANY refuses {path}, earnest reads it")
                    .expect("text can be written");
            }
        }
    }
    assert!(compared > 0, "sany.tsv lists files");
    assert!(differences.is_empty(), "{differences}");
}
