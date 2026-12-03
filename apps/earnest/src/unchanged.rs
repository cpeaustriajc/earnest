use crate::cache::{ENGINE, fingerprint_of, folder_in, lasts, write_whole};
use crate::plan::{Planned, Spot, Viewing};
use crate::print::{CheckedMeta, DomainReport};
use crate::reading::Declared;
use crate::run::{Bounds, Checked};
use earnest_diagnostics::Problem;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const ENTRIES: &str = "files";
const LAYOUT: &str = "1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Fingerprint {
    length: usize,
    first: u64,
    second: u64,
}

fn fingerprint(bytes: &[u8]) -> Fingerprint {
    Fingerprint {
        length: bytes.len(),
        first: fingerprint_of(&[b"first", bytes]),
        second: fingerprint_of(&[bytes, b"second"]),
    }
}

thread_local! {
    static RECORDED: RefCell<Option<Vec<ReadFile>>> = const { RefCell::new(None) };
}

pub(crate) fn read_text(path: &str) -> Option<String> {
    let bytes = fs::read(path).ok();
    RECORDED.with_borrow_mut(|recorded| {
        if let Some(reads) = recorded {
            reads.push(ReadFile::of(path, bytes.as_deref()));
        }
    });
    bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

pub(crate) fn recording<T>(work: impl FnOnce() -> T) -> (T, Vec<ReadFile>) {
    let outer = RECORDED.replace(Some(Vec::new()));
    let done = work();
    let reads = RECORDED.replace(outer).unwrap_or_default();
    (done, reads)
}

pub(crate) type LaterReads = Arc<Mutex<Vec<ReadFile>>>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ReadFile {
    path: String,
    text: Option<Fingerprint>,
}

impl ReadFile {
    pub(crate) fn of(path: &str, text: Option<&[u8]>) -> Self {
        Self {
            path: path.to_owned(),
            text: text.map(fingerprint),
        }
    }

    pub(crate) fn now(path: &Path) -> Self {
        let text = fs::read(path).ok();
        Self::of(&path.to_string_lossy(), text.as_deref())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Inputs {
    layout: String,
    engine: String,
    folder: String,
    shown: String,
    real: String,
    named: bool,
    max_states: usize,
    time_limit_seconds: Option<u64>,
    domains: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Found {
    problems: Vec<(Option<String>, Problem)>,
    seen: BTreeSet<Spot>,
    marked: Vec<(Spot, Problem)>,
    viewing: Viewing,
    module_marked: bool,
}

impl Found {
    pub(crate) fn of(planned: &Planned) -> Self {
        Self {
            problems: planned.problems.clone(),
            seen: planned.seen.clone(),
            marked: planned.marked.clone(),
            viewing: planned.viewing.clone(),
            module_marked: planned.module_marked,
        }
    }

    pub(crate) fn planned(self) -> Planned {
        Planned {
            plans: Vec::new(),
            problems: self.problems,
            seen: self.seen,
            marked: self.marked,
            viewing: self.viewing,
            module_marked: self.module_marked,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Outcome {
    Checked {
        name: String,
        declared: Vec<Declared>,
        checked: Box<Checked>,
        meta: Box<CheckedMeta>,
    },
    Unreadable {
        name: String,
        declared: Vec<Declared>,
        problems: Vec<Problem>,
    },
}

impl Outcome {
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Checked { name, .. } | Self::Unreadable { name, .. } => name,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Kept {
    pub(crate) found: Result<Found, Problem>,
    pub(crate) outcomes: Vec<Outcome>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Entry {
    inputs: Inputs,
    reads: Vec<ReadFile>,
    found: Result<Found, Problem>,
    outcomes: Vec<Outcome>,
}

#[derive(Debug)]
pub(crate) struct Fresh {
    inputs: Inputs,
    reads: Vec<ReadFile>,
    later: LaterReads,
    found: Result<Found, Problem>,
    checks: Vec<(usize, String)>,
}

impl Fresh {
    pub(crate) fn checks(&self) -> &[(usize, String)] {
        &self.checks
    }

    pub(crate) fn with_checks(self, checks: Vec<(usize, String)>) -> Self {
        Self { checks, ..self }
    }

    pub(crate) fn later(&self) -> LaterReads {
        Arc::clone(&self.later)
    }

    fn read_alike(&self) -> bool {
        self.later
            .lock()
            .is_ok_and(|later| later.iter().all(|read| self.reads.contains(read)))
            && self
                .reads
                .iter()
                .all(|read| ReadFile::now(Path::new(&read.path)) == *read)
    }

    pub(crate) fn lasts(&self, checked: &Checked) -> bool {
        lasts(self.inputs.time_limit_seconds, checked)
    }
}

#[derive(Debug)]
pub(crate) struct Unchanged {
    root: PathBuf,
    folder: String,
    bounds: Bounds,
    domains: DomainReport,
    serving: Serving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Serving {
    Given,
    Withheld,
}

pub(crate) type Candidate<'a> = (&'a str, &'a Path, bool);

impl Unchanged {
    pub(crate) fn under(
        folder: &Path,
        bounds: Bounds,
        domains: DomainReport,
        serving: Serving,
    ) -> Self {
        let real = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        Self {
            root: folder_in(folder, ENTRIES),
            folder: real.to_string_lossy().into_owned(),
            bounds,
            domains,
            serving,
        }
    }

    fn inputs(&self, (shown, real, named): Candidate<'_>) -> Inputs {
        Inputs {
            layout: LAYOUT.to_owned(),
            engine: ENGINE.to_owned(),
            folder: self.folder.clone(),
            shown: shown.to_owned(),
            real: real.to_string_lossy().into_owned(),
            named,
            max_states: self.bounds.max_states,
            time_limit_seconds: self.bounds.time_limit.map(|limit| limit.as_secs()),
            domains: self.domains == DomainReport::On,
        }
    }

    fn entry_path(&self, (shown, _, named): Candidate<'_>) -> PathBuf {
        let named: &[u8] = if named { b"named" } else { b"found" };
        self.root.join(format!(
            "{:016x}.json",
            fingerprint_of(&[shown.as_bytes(), named])
        ))
    }

    pub(crate) fn kept(
        &self,
        candidate: Candidate<'_>,
        texts: &mut HashMap<String, ReadFile>,
    ) -> Option<Kept> {
        if self.serving == Serving::Withheld {
            return None;
        }
        let text = fs::read_to_string(self.entry_path(candidate)).ok()?;
        let entry: Entry = serde_json::from_str(&text).ok()?;
        if entry.inputs != self.inputs(candidate) {
            return None;
        }
        let same = entry.reads.iter().all(|read| {
            let now = texts
                .entry(read.path.clone())
                .or_insert_with(|| ReadFile::now(Path::new(&read.path)));
            now == read
        });
        same.then_some(Kept {
            found: entry.found,
            outcomes: entry.outcomes,
        })
    }

    pub(crate) fn fresh(
        &self,
        candidate: Candidate<'_>,
        reads: Vec<ReadFile>,
        found: Result<Found, Problem>,
    ) -> Fresh {
        Fresh {
            inputs: self.inputs(candidate),
            reads,
            later: Arc::default(),
            found,
            checks: Vec::new(),
        }
    }

    pub(crate) fn keep(&self, fresh: Fresh, outcomes: Vec<Outcome>) {
        if !fresh.read_alike() {
            return;
        }
        let inputs = &fresh.inputs;
        let path = self.entry_path((&inputs.shown, Path::new(&inputs.real), inputs.named));
        let entry = Entry {
            inputs: fresh.inputs,
            reads: fresh.reads,
            found: fresh.found,
            outcomes,
        };
        let written = serde_json::to_string(&entry)
            .map_err(std::io::Error::other)
            .and_then(|text| write_whole(&path, &text));
        if let Err(error) = written {
            crate::print::to_stderr(&format!(
                "warning: the results of {} were not cached: {error}",
                entry.inputs.shown
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Found, Outcome, ReadFile, Serving, Unchanged};
    use crate::print::DomainReport;
    use crate::run::{Bounds, Checked, ModelResult, Status};
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;
    use std::time::Duration;

    const SHOWN: &str = "specs/check.qnt";

    fn bounds() -> Bounds {
        Bounds {
            max_states: 5_000_000,
            time_limit: None,
            jobs: 4,
        }
    }

    fn outcome() -> Outcome {
        Outcome::Unreadable {
            name: "Check".to_owned(),
            declared: Vec::new(),
            problems: Vec::new(),
        }
    }

    fn kept_in(store: &Path, file: &Path) -> Unchanged {
        let unchanged = Unchanged::under(store, bounds(), DomainReport::Off, Serving::Given);
        let fresh = unchanged.fresh(
            (SHOWN, file, false),
            vec![ReadFile::now(file)],
            Ok(Found::default()),
        );
        unchanged.keep(fresh, vec![outcome()]);
        unchanged
    }

    fn gives(unchanged: &Unchanged, file: &Path) -> bool {
        gives_named(unchanged, (SHOWN, file, false))
    }

    fn gives_named(unchanged: &Unchanged, candidate: super::Candidate<'_>) -> bool {
        unchanged
            .kept(candidate, &mut HashMap::new())
            .is_some_and(|kept| kept.outcomes.len() == 1)
    }

    #[test]
    fn a_change_of_an_option_that_can_change_a_result_or_its_output_misses() {
        let store = tempfile::tempdir().unwrap();
        let file = store.path().join("check.qnt");
        fs::write(&file, "module Check {}\n").unwrap();
        let unchanged = kept_in(store.path(), &file);
        assert!(gives(&unchanged, &file), "the same run is given again");
        let other = |bounds: Bounds, domains: DomainReport| {
            Unchanged::under(store.path(), bounds, domains, Serving::Given)
        };
        let misses = [
            (
                "the state limit",
                other(
                    Bounds {
                        max_states: 10,
                        ..bounds()
                    },
                    DomainReport::Off,
                ),
            ),
            (
                "the time limit",
                other(
                    Bounds {
                        time_limit: Some(Duration::from_secs(1)),
                        ..bounds()
                    },
                    DomainReport::Off,
                ),
            ),
            ("`--domains`", other(bounds(), DomainReport::On)),
        ];
        for (what, changed) in misses {
            assert!(!gives(&changed, &file), "a change of {what} misses");
        }
        assert!(
            !gives_named(&unchanged, (SHOWN, &file, true)),
            "a file named on the command line is planned again"
        );
        let workers = other(
            Bounds {
                jobs: 1,
                ..bounds()
            },
            DomainReport::Off,
        );
        assert!(
            gives(&workers, &file),
            "the number of workers changes no result"
        );
    }

    #[test]
    fn an_entry_of_another_build_or_another_folder_misses() {
        let store = tempfile::tempdir().unwrap();
        let file = store.path().join("check.qnt");
        fs::write(&file, "module Check {}\n").unwrap();
        let unchanged = kept_in(store.path(), &file);
        let entry = unchanged.entry_path((SHOWN, Path::new(""), false));
        let text = fs::read_to_string(&entry).unwrap();
        let engine = format!("\"engine\":\"{}\"", super::ENGINE);
        assert!(text.contains(&engine), "the entry names the build: {text}");
        for (what, written) in [
            (
                "another build",
                text.replace(&engine, "\"engine\":\"0.0.0+0000000000000000\""),
            ),
            (
                "another folder",
                text.replace(&unchanged.folder, "/somewhere/else"),
            ),
            ("a damaged entry", "{ not json".to_owned()),
        ] {
            fs::write(&entry, written).unwrap();
            assert!(!gives(&unchanged, &file), "{what} misses");
        }
    }

    #[test]
    fn a_file_read_that_changed_or_went_missing_misses() {
        let store = tempfile::tempdir().unwrap();
        let file = store.path().join("check.qnt");
        fs::write(&file, "module Check {}\n").unwrap();
        let unchanged = kept_in(store.path(), &file);
        fs::write(&file, "module Check { }\n").unwrap();
        assert!(!gives(&unchanged, &file), "a changed text misses");
        fs::write(&file, "module Check {}\n").unwrap();
        assert!(gives(&unchanged, &file), "the same text again is given");
        fs::remove_file(&file).unwrap();
        assert!(!gives(&unchanged, &file), "a file gone misses");
    }

    #[test]
    fn a_file_changed_while_the_run_read_it_is_not_kept() {
        let store = tempfile::tempdir().unwrap();
        let file = store.path().join("check.qnt");
        fs::write(&file, "module Check {}\n").unwrap();
        let unchanged = Unchanged::under(store.path(), bounds(), DomainReport::Off, Serving::Given);
        let fresh = unchanged.fresh(
            (SHOWN, &file, false),
            vec![ReadFile::now(&file)],
            Ok(Found::default()),
        );
        fs::write(&file, "module Check { }\n").unwrap();
        unchanged.keep(fresh, vec![outcome()]);
        assert!(
            !unchanged.entry_path((SHOWN, Path::new(""), false)).exists(),
            "nothing is written for a file that changed during the run"
        );
    }

    #[test]
    fn a_file_a_later_parse_of_the_run_read_otherwise_is_not_kept() {
        let store = tempfile::tempdir().unwrap();
        let file = store.path().join("check.qnt");
        let path = file.to_string_lossy().into_owned();
        fs::write(&file, "module Check {}\n").unwrap();
        let unchanged = Unchanged::under(store.path(), bounds(), DomainReport::Off, Serving::Given);
        let planned = ReadFile::now(&file);
        let fresh = unchanged.fresh((SHOWN, &file, false), vec![planned], Ok(Found::default()));
        fs::remove_file(&file).unwrap();
        let ((), later) = super::recording(|| {
            assert!(
                super::read_text(&path).is_none(),
                "the compile can't read it"
            );
        });
        fresh.later().lock().unwrap().extend(later);
        fs::write(&file, "module Check {}\n").unwrap();
        unchanged.keep(fresh, vec![outcome()]);
        assert!(
            !unchanged.entry_path((SHOWN, Path::new(""), false)).exists(),
            "a file that read otherwise in a later parse of the run is not kept, though it is back"
        );
    }

    fn checked(reason: Option<&str>) -> Checked {
        Checked {
            position: 0,
            result: ModelResult {
                name: "Check".to_owned(),
                setup: None,
                file: SHOWN.to_owned(),
                line: 1,
                status: Status::Unfinished,
                states: 4,
                milliseconds: 7,
                cached: false,
                reason: reason.map(str::to_owned),
                runs_not_played: Vec::new(),
                not_judged: Vec::new(),
                rules: Vec::new(),
                findings: Vec::new(),
            },
            detail: Vec::new(),
        }
    }

    #[test]
    fn a_result_stopped_by_the_time_limit_does_not_last() {
        let store = tempfile::tempdir().unwrap();
        let file = store.path().join("check.qnt");
        let timed = Unchanged::under(
            store.path(),
            Bounds {
                time_limit: Some(Duration::from_secs(1)),
                ..bounds()
            },
            DomainReport::Off,
            Serving::Given,
        );
        let fresh = timed.fresh((SHOWN, &file, false), Vec::new(), Ok(Found::default()));
        assert!(
            !fresh.lasts(&checked(Some("time limit of 1 s"))),
            "stopped by the time limit"
        );
        assert!(fresh.lasts(&checked(None)), "finished within it");
        let untimed = Unchanged::under(store.path(), bounds(), DomainReport::Off, Serving::Given);
        let fresh = untimed.fresh((SHOWN, &file, false), Vec::new(), Ok(Found::default()));
        assert!(
            fresh.lasts(&checked(Some("state limit of 3"))),
            "a state limit lasts"
        );
    }
}
