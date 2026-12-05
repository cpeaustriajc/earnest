//! Every module that `tasks/tla/sany.py` recorded, read with the modules it names and compared
//! with SANY's verdict on its names. Earnest doesn't check levels yet, so a module SANY refuses
//! for a level error, listed in `levels.txt`, may be read or refused.

use std::collections::HashSet;
use std::fmt::Write;
use std::path::{Path, PathBuf};

fn loader(folders: Vec<PathBuf>) -> impl Fn(&str) -> Option<String> {
    move |name| {
        for folder in &folders {
            let path = folder.join(format!("{name}.tla"));
            if let Ok(bytes) = std::fs::read(&path) {
                return Some(String::from_utf8_lossy(&bytes).into_owned());
            }
        }
        None
    }
}

#[test]
#[ignore = "needs the files that tasks/tla/sany.py records"]
fn every_module_resolves_as_sany_resolves_it() {
    let recorded = std::env::var("EARNEST_TLA_SANY")
        .expect("EARNEST_TLA_SANY names the sany.tsv that tasks/tla/sany.py writes");
    let work = Path::new(&recorded)
        .parent()
        .expect("sany.tsv is in the work folder")
        .to_path_buf();
    let recorded = std::fs::read_to_string(&recorded).expect("sany.tsv can be read");
    let levels = std::fs::read_to_string(work.join("levels.txt")).expect("levels.txt can be read");
    let level_errors: HashSet<&str> = levels.lines().collect();
    let mut differences = String::new();
    let mut compared = 0;
    for line in recorded.lines() {
        let (verdict, path) = line.split_once('\t').expect("a verdict and a path");
        let compared_verdict = verdict == "OK" || verdict == "SEMANTIC";
        if !compared_verdict || level_errors.contains(path) {
            continue;
        }
        let path = Path::new(path);
        let folder = path.parent().expect("a file has a folder").to_path_buf();
        let load = loader(vec![
            folder,
            work.join("tlapm").join("library"),
            work.join("community"),
        ]);
        let bytes = std::fs::read(path).expect("the recorded file can be read");
        let read = earnest_tla_syntax::read(&String::from_utf8_lossy(&bytes), &load);
        compared += 1;
        let path = path.display();
        match (verdict, read) {
            ("OK", Ok(_)) | ("SEMANTIC", Err(_)) => {}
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
