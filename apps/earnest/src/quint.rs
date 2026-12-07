use crate::cache::{fingerprint_of, folder_in};
use crate::checks::{CHECKS_FILE, Check};
use crate::discovery::Listed;
use crate::marks::{how_to_mark, may_hold_a_mark, plays_no_run};
use crate::migrate::{files_named, migration};
use crate::places::{Meanings, Places, place_all};
use crate::plan::{Labels, Plan, Planned, Spot, Viewing, planned};
use crate::reading::{Content, Declared, ModelFile, Readable};
use crate::run::whole_of;
use crate::typecheck::typechecked;
use crate::unchanged::{
    Found, Fresh, Kept, LaterReads, Outcome, ReadFile, Unchanged, read_text, recording,
};
use crate::workers::{run_each, stack_of_this_worker};
use earnest_check::Helpers;
use earnest_diagnostics::{Place, Problem};
use earnest_ir::{Code, Expression, Operator};
use earnest_quint::{Located, Runs, Setup, Typechecked};
use earnest_quint_syntax::{Parsed, Target, on_a_stack_of, on_large_stack, read};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::env;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod labels;

use labels::{at_marks, blamed, blamed_one, label_names, label_unbuilt, labelled, without_labels};

const CACHE: &str = "quint";
const HERE: &str = ".";
const TOP_OF_FILE: Place = Place { line: 1, column: 1 };
const QUALIFIED: &str = "::";
const PARSE: &str = "parsing as Quint";
const NOT_PARSED: &str = "the Quint file can't be parsed";
const NOT_READ: &str = "unreadable";
/// The feature of a problem the reading of a compiled module meets outside the reader itself,
/// such as a thread the system refuses. `reading.rs` names it so for a `compiled.json`.
pub(crate) const READER: &str = "the reader";
const MISSING_MODULE: &str = "QNT405";
const FLATTENER_STOPPED: &str = "Internal error while flattening";

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Selection<'a> {
    pub(crate) model: Option<&'a str>,
    pub(crate) rule: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceText {
    Compact,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    Kept,
    Always,
    WhenMarked,
}

#[derive(Debug)]
struct Candidate {
    shown: PathBuf,
    real: PathBuf,
    named: bool,
}

#[derive(Debug)]
pub(crate) struct Job {
    name: Option<String>,
    shown: String,
    real: PathBuf,
    position: usize,
    check: Check,
    expected: Vec<String>,
    reachable: Vec<String>,
    said: Vec<(String, String)>,
    labels: Labels,
}

impl Job {
    fn model_name(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.check.main)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct QuintProperty {
    pub(crate) id: String,
    pub(crate) text: String,
}

#[derive(Clone, Debug)]
pub(crate) struct QuintCheck {
    pub(crate) file: PathBuf,
    pub(crate) main: String,
    pub(crate) init: String,
    pub(crate) step: String,
    pub(crate) invariants: Vec<QuintProperty>,
    pub(crate) temporal: Vec<QuintProperty>,
    pub(crate) runs: Runs,
    pub(crate) searches: bool,
}

fn as_asked(job: &Job) -> QuintCheck {
    let check = &job.check;
    let named = |name: &String| QuintProperty {
        id: name.clone(),
        text: if job.reachable.contains(name) {
            format!("not({name})")
        } else {
            name.clone()
        },
    };
    QuintCheck {
        file: job.real.clone(),
        main: check.main.clone(),
        init: check.init.clone(),
        step: check.step.clone(),
        invariants: check.invariants.iter().map(named).collect(),
        temporal: check.temporal.iter().map(named).collect(),
        runs: check.runs.clone(),
        searches: !runs_only(check),
    }
}

fn real(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub(crate) fn shown_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn problem_file(path: &str, feature: &str, message: &str) -> ModelFile {
    unreadable(
        path,
        Vec::new(),
        vec![Problem::new(path, TOP_OF_FILE, feature, message)],
    )
}

fn unreadable(path: &str, declared: Vec<Declared>, problems: Vec<Problem>) -> ModelFile {
    ModelFile {
        path: path.to_owned(),
        source: String::new(),
        declared,
        content: Content::Unreadable(problems),
    }
}

fn not_a_model(qnt: &Path) -> ModelFile {
    let name = qnt.file_name().map_or_else(
        || shown_string(qnt),
        |name| name.to_string_lossy().into_owned(),
    );
    problem_file(
        &shown_string(qnt),
        &format!("`{name}`"),
        &format!("no module of the Quint file is checked: {}", how_to_mark()),
    )
}

fn found(listed: &[Listed]) -> (Vec<PathBuf>, Vec<Candidate>) {
    let mut old: Vec<PathBuf> = Vec::new();
    let mut seen_old: BTreeSet<PathBuf> = BTreeSet::new();
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut at: HashMap<PathBuf, usize> = HashMap::new();
    for each in listed {
        if (each.only.is_none() || each.checks.is_file()) && seen_old.insert(real(&each.checks)) {
            old.push(each.checks.clone());
        }
        let Some(qnt) = &each.only else {
            continue;
        };
        let real_file = real(qnt);
        if let Some(kept) = at
            .get(&real_file)
            .and_then(|index| candidates.get_mut(*index))
        {
            kept.named |= each.named;
            continue;
        }
        at.insert(real_file.clone(), candidates.len());
        candidates.push(Candidate {
            shown: qnt.clone(),
            real: real_file,
            named: each.named,
        });
    }
    candidates.sort_by(|first, second| first.shown.cmp(&second.shown));
    (old, candidates)
}

pub(crate) fn cache_path(name: &str) -> PathBuf {
    folder_in(Path::new(HERE), CACHE).join(name)
}

fn compiled_as(check: &Check) -> [String; 5] {
    [
        check.main.clone(),
        check.init.clone(),
        check.step.clone(),
        check.invariants.join(","),
        check.temporal.join(","),
    ]
}

pub(crate) fn shown_in_folder(file: &Path, check: &Path, shown: &str) -> String {
    if real(file) == real(check) {
        return shown.to_owned();
    }
    let here = env::current_dir().ok().map(|folder| real(&folder));
    let resolved = real(file);
    here.and_then(|folder| resolved.strip_prefix(folder).ok().map(shown_string))
        .unwrap_or_else(|| shown_string(file))
}

fn shown_in(file: &Path, job: &Job) -> String {
    shown_in_folder(file, &job.real, &job.shown)
}

fn normalized(path: &Path) -> String {
    let whole = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut parts: Vec<Component<'_>> = Vec::new();
    for part in whole.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(parts.last(), Some(Component::Normal(_))) {
                    parts.pop();
                }
            }
            other => parts.push(other),
        }
    }
    shown_string(&parts.iter().collect::<PathBuf>()).replace('\\', "/")
}

pub(crate) fn quint_text(path: impl AsRef<Path>) -> io::Result<String> {
    fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

const _: () = assert!(
    earnest_check::WORKER_STACK >= earnest_quint_syntax::STACK_NEEDED,
    "a worker's stack must hold the front end, which runs on it with no thread of its own"
);

pub(crate) fn with_front_end<T>(work: impl FnOnce() -> T) -> T {
    on_a_stack_of(stack_of_this_worker().unwrap_or(0), work)
}

pub(crate) fn front_end(shown: &str) -> Result<Parsed, earnest_quint_syntax::Problem> {
    #[cfg(test)]
    tests::record_front_end(shown);
    read(&normalized(Path::new(shown)), read_text)
}

fn front_end_reading(
    shown: &str,
    reads: &mut Vec<ReadFile>,
) -> Result<Parsed, earnest_quint_syntax::Problem> {
    #[cfg(test)]
    tests::record_front_end(shown);
    read(&normalized(Path::new(shown)), |path| {
        let bytes = fs::read(path).ok();
        reads.push(ReadFile::of(path, bytes.as_deref()));
        bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    })
}

fn placed(
    problem: &earnest_quint_syntax::Problem,
    real_file: &Path,
    shown: &str,
) -> (String, Place) {
    let at = Place {
        line: u32::try_from(problem.line).unwrap_or(u32::MAX).max(1),
        column: u32::try_from(problem.column).unwrap_or(u32::MAX).max(1),
    };
    if problem.source.is_empty() {
        return (shown.to_owned(), TOP_OF_FILE);
    }
    (
        shown_in_folder(Path::new(&problem.source), real_file, shown),
        at,
    )
}

fn parse_failed(shown: &str, real_file: &Path, problem: &earnest_quint_syntax::Problem) -> Problem {
    let (file, place) = placed(problem, real_file, shown);
    let message = if problem.code == NOT_READ {
        problem.message.clone()
    } else {
        format!("[{}] {}", problem.code, problem.message)
    };
    Problem::new(&file, place, PARSE, &message)
}

fn compile_said(problem: &earnest_quint_syntax::Problem) -> (String, bool) {
    let first = problem.message.lines().next().unwrap_or_default();
    if problem.code == NOT_READ {
        (first.to_owned(), !problem.source.is_empty())
    } else if problem.message.starts_with(FLATTENER_STOPPED) {
        (format!("Error: {first}"), false)
    } else if problem.source.is_empty() && problem.code == MISSING_MODULE {
        (format!("error: {first}"), false)
    } else if problem.source.is_empty() {
        (format!("error: [{}] {first}", problem.code), false)
    } else {
        (format!("Error [{}]: {first}", problem.code), true)
    }
}

fn compile_failed(job: &Job, problem: &earnest_quint_syntax::Problem) -> Problem {
    let (said, at_its_place) = compile_said(problem);
    let (file, place) = if at_its_place {
        placed(problem, &job.real, &job.shown)
    } else {
        (job.shown.clone(), TOP_OF_FILE)
    };
    Problem::new(
        &file,
        place,
        &format!("compiling `{}` as Quint", job.check.main),
        &said,
    )
}

fn target_of(check: &Check) -> Target {
    let joined = |names: &[String]| (!names.is_empty()).then(|| names.join(","));
    Target {
        main: check.main.clone(),
        init: check.init.clone(),
        step: check.step.clone(),
        invariant: joined(&check.invariants),
        temporal: joined(&check.temporal),
    }
}

fn compile(job: &Job) -> Result<String, Problem> {
    let target = target_of(&labelled(job));
    #[cfg(test)]
    tests::record(&target, &job.shown);
    with_front_end(|| {
        let parsed = front_end(&job.shown).map_err(|problem| compile_failed(job, &problem))?;
        let compiled = parsed
            .compile(&target)
            .map_err(|problem| compile_failed(job, &problem))?;
        Ok(compiled.output().to_string())
    })
}

fn runs_only(check: &Check) -> bool {
    check.invariants.is_empty() && check.temporal.is_empty() && check.runs != Runs::None
}

fn lacks_a_search(check: &Check, places: Option<&Places>) -> bool {
    runs_only(check)
        && places.is_some_and(|found| {
            !found.declares(&check.main, &check.init) || !found.declares(&check.main, &check.step)
        })
}

fn unbuilt(job: &Job, seen: &Seen<'_>, problem: Problem) -> Problem {
    let main = &job.check.main;
    let places = seen.places;
    let imported = places.and_then(|found| found.imported_with_init_and_step(main, seen.blocking));
    let advice = match imported {
        Some((module, init, step)) => {
            let cause = seen.cause.clone().unwrap_or_else(|| {
                format!("the checker could not build `{main}` from the file typechecked as Quint")
            });
            format!(
                "{cause}, so it was compiled as Quint, where `{main}` sees nothing that reaches \
                 `{init}` and `{step}` of `{module}`, as an import does not show what an instance \
                 holds: put the `/// @check` mark on `{module}` instead"
            )
        }
        None => format!(
            "no module that `{main}` imports has them: write `action init` and `action step` in \
             `{main}`, or import a module that has them, as `import Spec as A`, and name them in \
             the mark, as `/// @check init = A::init, step = A::step`"
        ),
    };
    let place = places
        .and_then(|found| found.module_spot(main))
        .map(|(file, line, column)| (shown_in(Path::new(file), job), Place { line, column }));
    let (file, place) = place.unwrap_or_else(|| (problem.file.clone(), problem.place()));
    Problem {
        file,
        line: place.line,
        column: place.column,
        message: format!(
            "the check lists only runs, and compiling `{main}` as Quint needs an `init` and a \
             `step` that `{main}` sees, and none it sees compiles: {advice}. Quint's message: {}",
            problem.message
        ),
        ..problem
    }
}

struct Seen<'a> {
    places: Option<&'a Places>,
    blocking: Option<&'a str>,
    cause: Option<String>,
}

fn compiled_for_runs(job: &Job, seen: &Seen<'_>) -> Result<String, Problem> {
    let check = &job.check;
    let places = seen.places;
    let entry = (check.init.clone(), check.step.clone());
    let mut tried: Vec<(String, String)> = Vec::new();
    if places
        .is_none_or(|found| found.sees(&check.main, &entry.0) && found.sees(&check.main, &entry.1))
    {
        tried.push(entry.clone());
    }
    let found_pairs = places.map_or_else(Vec::new, |found| {
        let mut pairs = found.imported_init_and_step(&check.main);
        pairs.extend(found.seen_init_and_step(&check.main));
        pairs
    });
    for each in found_pairs {
        if !tried.contains(&each) {
            tried.push(each);
        }
    }
    if tried.is_empty() {
        tried.push(entry);
    }
    let mut first = None;
    for (init, step) in tried {
        let attempt = Job {
            name: job.name.clone(),
            shown: job.shown.clone(),
            real: job.real.clone(),
            position: job.position,
            check: Check {
                init,
                step,
                ..check.clone()
            },
            expected: job.expected.clone(),
            reachable: job.reachable.clone(),
            said: job.said.clone(),
            labels: job.labels.clone(),
        };
        match compile(&attempt) {
            Ok(json) => return Ok(json),
            Err(problem) => {
                first.get_or_insert(problem);
            }
        }
    }
    Err(unbuilt(
        job,
        seen,
        first.unwrap_or_else(|| {
            Problem::new(
                &job.shown,
                TOP_OF_FILE,
                &format!("compiling `{}` as Quint", check.main),
                "nothing was compiled",
            )
        }),
    ))
}

fn compiled_runs(found: &Places, job: &Job, json: &str, unplayed: &mut Vec<String>) -> Runs {
    let main = &job.check.main;
    let held = found.runs_held(main, json);
    let (kept, missing): (Vec<String>, Vec<String>) =
        job.check.runs.listed().iter().cloned().partition(|name| {
            held.iter()
                .any(|each| each == name || each.ends_with(&format!("::{name}")))
        });
    for name in missing {
        if !unplayed.contains(&name) {
            unplayed.push(name);
        }
    }
    match &job.check.runs {
        Runs::Tests | Runs::TestsAnd(_) => match found.runs_played(main, json) {
            Some(mut tests) => {
                tests.extend(kept);
                Runs::Named(tests)
            }
            None if kept.is_empty() => Runs::Tests,
            None => Runs::TestsAnd(kept),
        },
        Runs::Named(_) => Runs::Named(kept),
        other => other.clone(),
    }
}

fn not_built(
    job: &Job,
    typechecked: Option<&Typechecked>,
    found: Option<&Places>,
) -> Option<String> {
    let Some(typechecked) = typechecked else {
        return Some("typechecking as Quint gave nothing to build the check from".to_owned());
    };
    let (id, written) = typechecked.not_built(&job.check.main)?;
    let at =
        found
            .and_then(|found| found.spot_of(id))
            .map_or_else(String::new, |(file, line, _)| {
                format!(
                    " at `{}:{}`",
                    shown_in(Path::new(file), job),
                    line.saturating_add(1)
                )
            });
    Some(format!(
        "the checker does not build `{written}`{at} from the file typechecked as Quint"
    ))
}

fn builds(found: &Places, job: &Job) -> bool {
    let main = &job.check.main;
    found.may_be_a_setup(main)
        || lacks_a_search(&job.check, Some(found))
        || (job.check.invariants.is_empty() && job.check.temporal.is_empty())
        || found.plays_an_imported_run(main, &job.check.runs)
        || found.imports_whole(main)
}

fn filled(
    job: &Job,
    typechecked: Option<&Typechecked>,
) -> Option<Result<(String, Option<Runs>), Problem>> {
    let check = &job.check;
    let built = |labels: &[String]| {
        typechecked?.built(
            &Setup::new(
                &check.main,
                (&check.init, &check.step),
                (&check.invariants, &check.temporal),
                &check.runs,
            )
            .with_labels(labels),
        )
    };
    let labels = label_names(job);
    match built(&labels) {
        Some(built) => Some(Ok(built)),
        None if !labels.is_empty() => built(&[]).map(|_| Err(label_unbuilt(job))),
        None => None,
    }
}

pub(crate) fn parsed(real_file: &Path, shown: &str) -> Result<Places, Problem> {
    places_of(real_file, shown, Meanings::Kept, &mut Vec::new())
}

fn places_of(
    real_file: &Path,
    shown: &str,
    meanings: Meanings,
    reads: &mut Vec<ReadFile>,
) -> Result<Places, Problem> {
    if let Err(error) = fs::read(real_file) {
        return Err(Problem::new(
            shown,
            TOP_OF_FILE,
            PARSE,
            &format!("the Quint file can't be read: {error}"),
        ));
    }
    let not_parsed = || Problem::new(shown, TOP_OF_FILE, PARSE, NOT_PARSED);
    if !Path::new(shown).is_file() {
        return Err(not_parsed());
    }
    #[cfg(test)]
    tests::record_parse(shown);
    on_large_stack(stack_of_this_worker().unwrap_or(0), || {
        let parsed = front_end_reading(shown, reads)
            .map_err(|problem| parse_failed(shown, real_file, &problem))?;
        Ok(Places::from_parsed(&parsed, meanings))
    })
    .unwrap_or_else(|problem| Err(parse_failed(shown, real_file, &problem)))
}

struct Read {
    planned: Planned,
    places: Option<Places>,
}

type ReadWith = (Result<Read, Problem>, Vec<ReadFile>);

fn read_to_plan(real_file: &Path, shown: &str, reading: Reading) -> Option<ReadWith> {
    if reading == Reading::WhenMarked
        && fs::read(real_file).is_ok_and(|bytes| !may_hold_a_mark(&String::from_utf8_lossy(&bytes)))
    {
        return None;
    }
    let mut reads = vec![
        ReadFile::now(real_file),
        ReadFile::now(Path::new(&normalized(Path::new(shown)))),
    ];
    let read = places_of(real_file, shown, Meanings::Skipped, &mut reads).map(|places| {
        let planned = planned(&places, real_file, shown);
        let kept = !planned.plans.is_empty() || reading == Reading::Kept;
        Read {
            planned,
            places: kept.then_some(places),
        }
    });
    Some((read, reads))
}

pub(crate) fn segments_end_alike(first: &str, second: &str) -> bool {
    let first: Vec<&str> = first.split(QUALIFIED).collect();
    let second: Vec<&str> = second.split(QUALIFIED).collect();
    first.ends_with(&second) || second.ends_with(&first)
}

fn whole_ids(model: &earnest_ir::Model) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for id in model.rule_ids().map(whole_of) {
        if !ids.iter().any(|kept| kept == id) {
            ids.push(id.to_owned());
        }
    }
    ids
}

fn id_of<'a>(ids: &'a [String], name: &str) -> Option<&'a String> {
    let exact = ids.iter().find(|id| *id == name);
    let mut alike = ids.iter().filter(|id| segments_end_alike(id, name));
    exact.or_else(|| {
        let first = alike.next()?;
        alike.next().is_none().then_some(first)
    })
}

fn expected_ids(
    job: &Job,
    model: &earnest_ir::Model,
    unplayed: &[String],
) -> Result<Vec<String>, Problem> {
    let ids = whole_ids(model);
    let mut expected: Vec<String> = Vec::with_capacity(job.expected.len());
    for name in &job.expected {
        let Some(found) = id_of(&ids, name) else {
            if id_of(unplayed, name).is_some() {
                continue;
            }
            return Err(Problem::new(
                &job.shown,
                TOP_OF_FILE,
                &format!("`{name}`"),
                &format!(
                    "the module `{}` has no property `{name}` to judge",
                    job.check.main
                ),
            ));
        };
        if !expected.contains(found) {
            expected.push(found.clone());
        }
    }
    Ok(expected)
}

fn declared(job: &Job) -> Declared {
    let check = &job.check;
    Declared {
        name: job.model_name().to_owned(),
        rules: check
            .invariants
            .iter()
            .chain(&check.temporal)
            .cloned()
            .collect(),
    }
}

fn job_of(candidate: &Candidate, plan: Plan) -> Job {
    Job {
        name: plan.name,
        shown: shown_string(&candidate.shown),
        real: candidate.real.clone(),
        position: 0,
        check: Check {
            file: candidate
                .shown
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
            main: plan.main,
            init: plan.init,
            step: plan.step,
            invariants: plan.invariants,
            temporal: plan.temporal,
            runs: plan.runs,
        },
        expected: plan.expected,
        reachable: plan.reachable,
        said: plan.said,
        labels: plan.labels,
    }
}

fn unreadable_of(shown: &str, module: Option<String>, problems: Vec<Problem>) -> ModelFile {
    let declared = module.map_or_else(Vec::new, |name| {
        vec![Declared {
            name,
            rules: Vec::new(),
        }]
    });
    unreadable(shown, declared, problems)
}

type PlannedFiles = HashMap<PathBuf, Result<Planned, Problem>>;

fn marked_checks(
    candidates: &[Candidate],
    (mut read, kept): (PlannedFiles, &HashMap<PathBuf, usize>),
    files: &mut Vec<ModelFile>,
) -> Vec<Job> {
    let mut jobs = Vec::new();
    let mut seen: BTreeSet<Spot> = BTreeSet::new();
    let mut marked: Vec<(String, Spot, Problem)> = Vec::new();
    let mut viewing = Viewing::default();
    for candidate in candidates {
        let shown = shown_string(&candidate.shown);
        let mut found = match read.remove(&candidate.real) {
            Some(Ok(found)) => found,
            Some(Err(problem)) => {
                files.push(unreadable(&shown, Vec::new(), vec![problem]));
                continue;
            }
            None => continue,
        };
        viewing.add(&shown, std::mem::take(&mut found.viewing));
        seen.extend(found.seen);
        marked.extend(
            found
                .marked
                .into_iter()
                .map(|(spot, problem)| (shown.clone(), spot, problem)),
        );
        let mut by_module: Vec<(Option<String>, Vec<Problem>)> = Vec::new();
        for (module, problem) in found.problems {
            match by_module.iter_mut().find(|(each, _)| *each == module) {
                Some((_, problems)) => problems.push(problem),
                None => by_module.push((module, vec![problem])),
            }
        }
        let checks = found
            .plans
            .len()
            .saturating_add(kept.get(&candidate.real).copied().unwrap_or(0));
        let refused = by_module
            .iter()
            .filter(|(module, _)| module.is_some())
            .count();
        for (module, mut problems) in by_module {
            problems.sort_by_key(Problem::place);
            files.push(unreadable_of(&shown, module, problems));
        }
        jobs.extend(found.plans.into_iter().map(|plan| job_of(candidate, plan)));
        if checks == 0 && refused == 0 && !found.module_marked && candidate.named {
            files.push(not_a_model(&candidate.shown));
        }
    }
    let unseen: Vec<(String, Problem)> = marked
        .into_iter()
        .filter(|(_, spot, _)| !seen.contains(spot))
        .map(|(shown, _, problem)| (shown, problem))
        .chain(viewing.unseen())
        .collect();
    for (shown, problem) in unseen {
        files.push(unreadable(&shown, Vec::new(), vec![problem]));
    }
    jobs
}

struct Compiled {
    json: String,
    model: earnest_ir::Model,
    expected: Vec<String>,
    reachable: Vec<String>,
    not_judged: Vec<String>,
    unread: Vec<Located>,
    ran_out_of_time: bool,
}

fn compiled_once(
    checks: &[Job],
    built: Vec<Option<Result<String, Problem>>>,
    jobs: usize,
) -> Vec<Result<String, Problem>> {
    let mut alike: Vec<usize> = Vec::with_capacity(checks.len());
    let mut to_compile: Vec<&Job> = Vec::new();
    for (job, built) in checks.iter().zip(&built) {
        let same = |other: &&Job| {
            other.real == job.real && compiled_as(&labelled(other)) == compiled_as(&labelled(job))
        };
        let at = match to_compile.iter().position(same) {
            Some(at) => at,
            None if built.is_none() => {
                to_compile.push(job);
                to_compile.len().saturating_sub(1)
            }
            None => usize::MAX,
        };
        alike.push(at);
    }
    let once = run_each(&to_compile, jobs, |job, _| compile(job));
    built
        .into_iter()
        .zip(alike)
        .map(|(built, at)| match built {
            Some(done) => done,
            None => once.get(at).cloned().unwrap_or_else(|| {
                Err(Problem::new(
                    "",
                    TOP_OF_FILE,
                    "compiling as Quint",
                    "no compile ran",
                ))
            }),
        })
        .collect()
}

type ReadCheck = (Result<Compiled, Vec<Located>>, Vec<String>);

enum Built {
    ByQuint,
    FromTypecheck(Option<Runs>),
}

fn read_compiled(
    checks: &[Job],
    compiled: Vec<Result<(String, Built), Problem>>,
    places: &HashMap<PathBuf, Places>,
) -> Vec<ReadCheck> {
    let read = move || {
        checks
            .iter()
            .zip(compiled)
            .map(|(job, compiled)| read_one(job, compiled, places.get(&job.real), None))
            .collect()
    };
    on_large_stack(stack_of_this_worker().unwrap_or(0), read).unwrap_or_else(|problem| {
        checks
            .iter()
            .map(|job| {
                let refused = Problem::new(&job.shown, TOP_OF_FILE, READER, &problem.message);
                (Err(vec![Located::new(refused, None, None)]), Vec::new())
            })
            .collect()
    })
}

fn read_one(
    job: &Job,
    compiled: Result<(String, Built), Problem>,
    found: Option<&Places>,
    deadline: Option<Instant>,
) -> ReadCheck {
    let mut unplayed = match (&compiled, found) {
        (Ok((json, Built::ByQuint)), Some(found))
            if matches!(job.check.runs, Runs::Tests | Runs::TestsAnd(_)) =>
        {
            found.runs_not_played(&job.check.main, json)
        }
        _ => Vec::new(),
    };
    let runs = match (&compiled, found) {
        (Ok((json, Built::ByQuint)), Some(found)) => compiled_runs(found, job, json, &mut unplayed),
        (Ok((_, Built::FromTypecheck(Some(runs)))), _) => runs.clone(),
        _ => job.check.runs.clone(),
    };
    let read = read_check(
        job,
        compiled.map(|(json, _)| json),
        (&runs, &unplayed),
        deadline,
    );
    (read, unplayed)
}

fn read_check(
    job: &Job,
    compiled: Result<String, Problem>,
    (runs, unplayed): (&Runs, &[String]),
    deadline: Option<Instant>,
) -> Result<Compiled, Vec<Located>> {
    let json = compiled.map_err(|problem| vec![Located::new(problem, None, None)])?;
    let (json, views) = without_labels(job, &json)?;
    let read = if runs_only(&job.check) {
        earnest_quint::read_runs_until(&job.shown, &json, runs, deadline)
    } else {
        earnest_quint::read_viewed_until(&job.shown, &json, runs, (&views, deadline))
    };
    let read = read.map_err(|found| at_marks(job, &views, found))?;
    let mut model = read.model;
    job.model_name().clone_into(&mut model.name);
    let left_out: Vec<String> = unplayed.iter().chain(&read.not_judged).cloned().collect();
    let expected = expected_ids(job, &model, &left_out)
        .map_err(|problem| vec![Located::new(problem, None, None)])?;
    let reachable = as_marked(job, &mut model);
    Ok(Compiled {
        json,
        model,
        expected,
        reachable,
        not_judged: read.not_judged,
        unread: at_marks(job, &views, read.unread),
        ran_out_of_time: read.out_of_time,
    })
}

fn as_marked(job: &Job, model: &mut earnest_ir::Model) -> Vec<String> {
    let ids = whole_ids(model);
    let reachable: Vec<String> = job
        .reachable
        .iter()
        .filter_map(|name| id_of(&ids, name).cloned())
        .collect();
    let said: Vec<(&String, &String)> = job
        .said
        .iter()
        .filter_map(|(name, says)| Some((id_of(&ids, name)?, says)))
        .collect();
    for rule in &mut model.rules {
        let id = whole_of(&rule.id);
        if reachable.iter().any(|each| each == id) {
            rule.holds = Code::new(Expression::Apply(
                Operator::Not,
                vec![rule.holds.expression().clone()],
            ));
        }
        if let Some((_, says)) = said.iter().find(|(each, _)| *each == id) {
            rule.says.clone_from(says);
        }
    }
    for rule in &mut model.runs.eventually {
        if let Some((_, says)) = said.iter().find(|(each, _)| *each == whole_of(&rule.id)) {
            rule.says.clone_from(says);
        }
    }
    reachable
}

fn compiled_all(
    checks: &[Job],
    refusals: &[Option<Problem>],
    (typechecked, places): (&HashMap<PathBuf, Typechecked>, &HashMap<PathBuf, Places>),
    jobs: usize,
) -> Vec<Result<(String, Built), Problem>> {
    let paired: Vec<(&Job, Option<&Problem>)> = checks
        .iter()
        .zip(refusals.iter().map(Option::as_ref))
        .collect();
    let built = run_each(&paired, jobs, |(job, refusal), _| match refusal {
        Some(problem) => (Some(Err((*problem).clone())), Built::ByQuint),
        None => match filled(
            job,
            typechecked.get(&job.real).filter(|_| {
                places
                    .get(&job.real)
                    .is_some_and(|found| builds(found, job))
            }),
        ) {
            Some(Ok((json, runs))) => (Some(Ok(json)), Built::FromTypecheck(runs)),
            Some(Err(problem)) => (Some(Err(problem)), Built::FromTypecheck(None)),
            None => (
                lacks_a_search(&job.check, places.get(&job.real)).then(|| {
                    let found = typechecked.get(&job.real);
                    let seen = Seen {
                        places: places.get(&job.real),
                        blocking: found.and_then(|found| found.blocking_import(&job.check.main)),
                        cause: not_built(job, found, places.get(&job.real)),
                    };
                    compiled_for_runs(job, &seen)
                }),
                Built::ByQuint,
            ),
        },
    });
    let (built, from_typecheck): (Vec<_>, Vec<Built>) = built.into_iter().unzip();
    blamed(checks, compiled_once(checks, built, jobs))
        .into_iter()
        .zip(from_typecheck)
        .map(|(compiled, from)| compiled.map(|json| (json, from)))
        .collect()
}

fn parsed_all(
    candidates: &[&Candidate],
    jobs: usize,
    needed: &BTreeSet<PathBuf>,
) -> HashMap<PathBuf, ReadWith> {
    let to_parse: Vec<(PathBuf, String, Reading)> = candidates
        .iter()
        .map(|each| {
            let reading = if needed.contains(&each.real) {
                Reading::Kept
            } else if each.named {
                Reading::Always
            } else {
                Reading::WhenMarked
            };
            (each.real.clone(), shown_string(&each.shown), reading)
        })
        .collect();
    let read = run_each(&to_parse, jobs, |(file, shown, reading), _| {
        read_to_plan(file, shown, *reading)
    });
    to_parse
        .into_iter()
        .zip(read)
        .filter_map(|((file, ..), read)| Some((file, read?)))
        .collect()
}

struct FoundChecks {
    checks: Vec<Job>,
    places: HashMap<PathBuf, Places>,
    kept: Vec<(String, Outcome)>,
    fresh: Vec<(PathBuf, Fresh)>,
}

fn kept_all(candidates: &[Candidate], unchanged: Option<&Unchanged>) -> HashMap<PathBuf, Kept> {
    let Some(unchanged) = unchanged else {
        return HashMap::new();
    };
    let mut texts = HashMap::new();
    candidates
        .iter()
        .filter_map(|each| {
            let shown = shown_string(&each.shown);
            let kept = unchanged.kept((&shown, &each.real, each.named), &mut texts)?;
            Some((each.real.clone(), kept))
        })
        .collect()
}

fn found_checks(
    candidates: &[Candidate],
    jobs: usize,
    (needed, unchanged): (&BTreeSet<PathBuf>, Option<&Unchanged>),
    files: &mut Vec<ModelFile>,
) -> FoundChecks {
    let mut kept = kept_all(candidates, unchanged);
    let to_parse: Vec<&Candidate> = candidates
        .iter()
        .filter(|each| !kept.contains_key(&each.real))
        .collect();
    let mut places: HashMap<PathBuf, Places> = HashMap::new();
    let mut planned: HashMap<PathBuf, Result<Planned, Problem>> = HashMap::new();
    let mut fresh: Vec<(PathBuf, Fresh)> = Vec::new();
    let by_file: HashMap<&PathBuf, &Candidate> =
        to_parse.iter().map(|each| (&each.real, *each)).collect();
    for (file, (read, reads)) in parsed_all(&to_parse, jobs, needed) {
        if let Some(unchanged) = unchanged
            && let Some(candidate) = by_file.get(&file)
        {
            let found = read
                .as_ref()
                .map(|read| Found::of(&read.planned))
                .map_err(Clone::clone);
            let shown = shown_string(&candidate.shown);
            fresh.push((
                file.clone(),
                unchanged.fresh((&shown, &file, candidate.named), reads, found),
            ));
        }
        let found = read.map(|read| {
            if let Some(kept) = read.places {
                places.insert(file.clone(), kept);
            }
            read.planned
        });
        planned.insert(file, found);
    }
    let mut counts: HashMap<PathBuf, usize> = HashMap::new();
    let mut served: Vec<(String, Outcome)> = Vec::new();
    for candidate in candidates {
        let Some(Kept { found, outcomes }) = kept.remove(&candidate.real) else {
            continue;
        };
        counts.insert(candidate.real.clone(), outcomes.len());
        planned.insert(candidate.real.clone(), found.map(Found::planned));
        let shown = shown_string(&candidate.shown);
        served.extend(outcomes.into_iter().map(|outcome| (shown.clone(), outcome)));
    }
    fresh.sort_by(|(first, _), (second, _)| first.cmp(second));
    FoundChecks {
        checks: marked_checks(candidates, (planned, &counts), files),
        places,
        kept: served,
        fresh,
    }
}

fn assign_positions(checks: &mut [Job]) {
    let mut positions: HashMap<String, usize> = HashMap::new();
    for job in checks {
        let next = positions.entry(job.shown.clone()).or_insert(0);
        job.position = *next;
        *next = next.saturating_add(1);
    }
}

fn job_may_have_rule(job: &Job, places: Option<&Places>, id: &str) -> bool {
    let base = whole_of(id);
    let matches_name = |name: &str| segments_end_alike(name, base);
    if job.check.invariants.iter().any(|name| matches_name(name))
        || job.check.temporal.iter().any(|name| matches_name(name))
        || job
            .check
            .runs
            .listed()
            .iter()
            .any(|name| matches_name(name))
    {
        return true;
    }
    if matches!(job.check.runs, Runs::Tests | Runs::TestsAnd(_)) {
        return match places {
            Some(found) => {
                found
                    .test_runs(&job.check.main)
                    .iter()
                    .any(|name| matches_name(name))
                    || found
                        .runs_quint_tests(&job.check.main)
                        .iter()
                        .any(|name| matches_name(name))
            }
            None => true,
        };
    }
    false
}

fn filter_checks(
    checks: Vec<Job>,
    places: &HashMap<PathBuf, Places>,
    selection: Selection<'_>,
) -> Vec<Job> {
    if let Some(name) = selection.model {
        return checks
            .into_iter()
            .filter(|job| job.model_name() == name)
            .collect();
    }
    if let Some(id) = selection.rule {
        return checks
            .into_iter()
            .filter(|job| job_may_have_rule(job, places.get(&job.real), id))
            .collect();
    }
    checks
}

fn source_text_of(
    job: &Job,
    json: &str,
    not_judged: &[String],
    unread: &[Problem],
    mode: SourceText,
) -> String {
    let meta = format!(
        "{:?}\n{:?}\n{:?}\n{:?}\n{not_judged:?}\n{unread:?}",
        job.check,
        job.reachable,
        job.said,
        job.labels.names().collect::<Vec<_>>()
    );
    match mode {
        SourceText::Full => format!("{json}\n{meta}"),
        SourceText::Compact => {
            let first = fingerprint_of(&[b"v1", json.as_bytes(), meta.as_bytes()]);
            let second = fingerprint_of(&[b"v2", meta.as_bytes(), json.as_bytes()]);
            format!("quint:{}:{first:016x}{second:016x}", json.len())
        }
    }
}

fn build_model_file(
    job: &Job,
    (read, read_until): (Result<Compiled, Vec<Located>>, Option<Instant>),
    runs_not_played: Vec<String>,
    typechecked: Option<&Typechecked>,
    places: Option<&Places>,
    source_text: SourceText,
) -> ModelFile {
    match read {
        Ok(Compiled {
            json,
            model,
            expected,
            reachable,
            not_judged,
            unread,
            ran_out_of_time,
        }) => {
            let unread = placed_all(unread, places, job);
            let quint_names = places.map_or_else(Vec::new, |found| {
                quint_names(&model, &found.runs_quint_tests(&job.check.main))
            });
            let source = source_text_of(job, &json, &not_judged, &unread, source_text);
            drop(json);
            ModelFile {
                path: job.shown.clone(),
                source,
                declared: vec![Declared {
                    name: model.name.clone(),
                    rules: model
                        .rule_ids()
                        .map(str::to_owned)
                        .chain(not_judged.iter().cloned())
                        .collect(),
                }],
                content: Content::Models(vec![Readable {
                    draft: None,
                    model,
                    position: job.position,
                    expected,
                    reachable,
                    counted: true,
                    not_built: (!runs_not_played.is_empty())
                        .then(|| not_built(job, typechecked, places))
                        .flatten(),
                    runs_not_played,
                    quint_names,
                    plays_none: plays_none(job, places),
                    not_judged,
                    unread,
                    quint: Some(as_asked(job)),
                    read_until,
                    ran_out_of_time,
                }]),
            }
        }
        Err(located) => unreadable(
            &job.shown,
            vec![declared(job)],
            placed_all(located, places, job),
        ),
    }
}

fn compile_single(
    job: &Job,
    typechecked: Option<&Typechecked>,
    places: Option<&Places>,
) -> Result<(String, Built), Problem> {
    let from_typecheck = filled(
        job,
        typechecked.filter(|_| places.is_some_and(|found| builds(found, job))),
    );
    match from_typecheck {
        Some(Ok((json, runs))) => Ok((json, Built::FromTypecheck(runs))),
        Some(Err(problem)) => Err(problem),
        None => {
            let compiled = if lacks_a_search(&job.check, places) {
                let seen = Seen {
                    places,
                    blocking: typechecked.and_then(|found| found.blocking_import(&job.check.main)),
                    cause: not_built(job, typechecked, places),
                };
                compiled_for_runs(job, &seen)
            } else {
                compile(job)
            };
            blamed_one(job, compiled).map(|json| (json, Built::ByQuint))
        }
    }
}

fn prepare_single(
    job: &Job,
    typechecked: Option<&Typechecked>,
    places: Option<&Places>,
    (source_text, read_until): (SourceText, Option<Instant>),
) -> ModelFile {
    let compiled = compile_single(job, typechecked, places);
    let (read, runs_not_played) = on_large_stack(stack_of_this_worker().unwrap_or(0), || {
        read_one(job, compiled, places, read_until)
    })
    .unwrap_or_else(|problem| {
        let refused = Problem::new(&job.shown, TOP_OF_FILE, READER, &problem.message);
        (Err(vec![Located::new(refused, None, None)]), Vec::new())
    });
    build_model_file(
        job,
        (read, read_until),
        runs_not_played,
        typechecked,
        places,
        source_text,
    )
}

enum TypecheckState {
    Pending,
    Ready(Arc<Option<Typechecked>>),
    Dropped,
}

struct FileTypecheck {
    shown: String,
    remaining: AtomicUsize,
    slot: Mutex<TypecheckState>,
}

impl FileTypecheck {
    fn acquire(&self) -> Arc<Option<Typechecked>> {
        let Ok(mut guard) = self.slot.lock() else {
            return Arc::new(None);
        };
        match &*guard {
            TypecheckState::Ready(found) => Arc::clone(found),
            TypecheckState::Dropped => Arc::new(None),
            TypecheckState::Pending => {
                let loaded = Arc::new(typechecked(&self.shown));
                *guard = TypecheckState::Ready(Arc::clone(&loaded));
                loaded
            }
        }
    }

    fn release(&self) {
        if self.remaining.fetch_sub(1, Ordering::AcqRel) == 1
            && let Ok(mut guard) = self.slot.lock()
        {
            *guard = TypecheckState::Dropped;
        }
    }
}

pub(crate) struct QuintPlan {
    checks: Vec<Job>,
    places: HashMap<PathBuf, Places>,
    problems: Vec<ModelFile>,
    kept: Vec<(String, Outcome)>,
    fresh: Vec<Fresh>,
    later: HashMap<PathBuf, LaterReads>,
}

impl QuintPlan {
    pub(crate) fn plan(listed: &[Listed], jobs: usize, selection: Selection<'_>) -> Self {
        Self::plan_keeping(listed, jobs, selection, None)
    }

    pub(crate) fn plan_keeping(
        listed: &[Listed],
        jobs: usize,
        selection: Selection<'_>,
        unchanged: Option<&Unchanged>,
    ) -> Self {
        let mut problems = Vec::new();
        let (old, candidates) = found(listed);
        let needed: BTreeSet<PathBuf> = old.iter().flat_map(|each| files_named(each)).collect();
        let unchanged = unchanged.filter(|_| old.is_empty());
        let FoundChecks {
            mut checks,
            mut places,
            kept,
            fresh,
        } = found_checks(&candidates, jobs, (&needed, unchanged), &mut problems);
        problems.extend(old.iter().map(|checks_file| {
            problem_file(
                &shown_string(checks_file),
                &format!("`{CHECKS_FILE}`"),
                &migration(checks_file, &places),
            )
        }));
        assign_positions(&mut checks);
        let checks = filter_checks(checks, &places, selection);
        let checked: HashSet<&PathBuf> = checks.iter().map(|job| &job.real).collect();
        places.retain(|file, _| checked.contains(file));
        let whole = selection.model.is_none() && selection.rule.is_none();
        let mut of_file: HashMap<&PathBuf, Vec<(usize, String)>> = HashMap::new();
        for (at, job) in checks.iter().enumerate() {
            of_file
                .entry(&job.real)
                .or_default()
                .push((at, job.model_name().to_owned()));
        }
        let fresh: Vec<(PathBuf, Fresh)> = fresh
            .into_iter()
            .filter(|_| whole)
            .map(|(file, fresh)| {
                let checks = of_file.remove(&file).unwrap_or_default();
                (file, fresh.with_checks(checks))
            })
            .collect();
        let later = fresh
            .iter()
            .map(|(file, fresh)| (file.clone(), fresh.later()))
            .collect();
        let fresh = fresh.into_iter().map(|(_, fresh)| fresh).collect();
        let kept = kept
            .into_iter()
            .filter(|(_, outcome)| selection.model.is_none_or(|name| outcome.name() == name))
            .collect();
        Self {
            checks,
            places,
            problems: one_per_file(problems),
            kept,
            fresh,
            later,
        }
    }

    pub(crate) fn take_kept(&mut self) -> (Vec<(String, Outcome)>, Vec<Fresh>) {
        (
            std::mem::take(&mut self.kept),
            std::mem::take(&mut self.fresh),
        )
    }

    pub(crate) fn finish_all(self, jobs: usize, source_text: SourceText) -> Vec<ModelFile> {
        let mut files = self.problems;
        if self.checks.is_empty() {
            return files;
        }
        let refusals: Vec<Option<Problem>> = vec![None; self.checks.len()];
        let mut to_typecheck: Vec<(PathBuf, String)> = Vec::new();
        for job in &self.checks {
            if self
                .places
                .get(&job.real)
                .is_some_and(|found| builds(found, job))
                && !to_typecheck.iter().any(|(file, _)| *file == job.real)
            {
                to_typecheck.push((job.real.clone(), job.shown.clone()));
            }
        }
        let typechecks = run_each(&to_typecheck, jobs, |(_, shown), _| typechecked(shown));
        let typechecked: HashMap<PathBuf, Typechecked> = to_typecheck
            .into_iter()
            .zip(typechecks)
            .filter_map(|((file, ..), read)| Some((file, read?)))
            .collect();
        let compiled = compiled_all(&self.checks, &refusals, (&typechecked, &self.places), jobs);
        let (read, not_played): (Vec<_>, Vec<_>) =
            read_compiled(&self.checks, compiled, &self.places)
                .into_iter()
                .unzip();
        for ((job, read), runs_not_played) in self.checks.iter().zip(read).zip(not_played) {
            files.push(build_model_file(
                job,
                (read, None),
                runs_not_played,
                typechecked.get(&job.real),
                self.places.get(&job.real),
                source_text,
            ));
        }
        one_per_file(files)
    }

    pub(crate) fn run_streaming<R, F>(
        self,
        (jobs, time_limit): (usize, Option<Duration>),
        work: F,
    ) -> (Vec<ModelFile>, Vec<R>)
    where
        R: Send,
        F: Fn(ModelFile, &Helpers) -> R + Sync,
    {
        if self.checks.is_empty() {
            return (self.problems, Vec::new());
        }
        let mut counts: HashMap<PathBuf, (String, usize)> = HashMap::new();
        for job in &self.checks {
            if self
                .places
                .get(&job.real)
                .is_some_and(|found| builds(found, job))
            {
                let entry = counts
                    .entry(job.real.clone())
                    .or_insert_with(|| (job.shown.clone(), 0));
                entry.1 = entry.1.saturating_add(1);
            }
        }
        let typechecks: HashMap<PathBuf, FileTypecheck> = counts
            .into_iter()
            .map(|(file, (shown, count))| {
                (
                    file,
                    FileTypecheck {
                        shown,
                        remaining: AtomicUsize::new(count),
                        slot: Mutex::new(TypecheckState::Pending),
                    },
                )
            })
            .collect();
        let results = run_each(&self.checks, jobs, |job, helpers| {
            let places = self.places.get(&job.real);
            let needs_typecheck = places.is_some_and(|found| builds(found, job));
            let read_until = time_limit.and_then(|limit| Instant::now().checked_add(limit));
            let prepare = || {
                if needs_typecheck && let Some(cache) = typechecks.get(&job.real) {
                    let loaded = cache.acquire();
                    let built = prepare_single(
                        job,
                        loaded.as_ref().as_ref(),
                        places,
                        (SourceText::Compact, read_until),
                    );
                    drop(loaded);
                    cache.release();
                    built
                } else {
                    prepare_single(job, None, places, (SourceText::Compact, read_until))
                }
            };
            let file = match self.later.get(&job.real) {
                Some(later) => {
                    let (file, reads) = recording(prepare);
                    if let Ok(mut later) = later.lock() {
                        later.extend(reads);
                    }
                    file
                }
                None => prepare(),
            };
            work(file, helpers)
        });
        (self.problems, results)
    }
}

pub(crate) fn checked_for(
    listed: &[Listed],
    jobs: usize,
    selection: Selection<'_>,
    source_text: SourceText,
) -> Vec<ModelFile> {
    QuintPlan::plan(listed, jobs, selection).finish_all(jobs, source_text)
}

fn plays_none(job: &Job, places: Option<&Places>) -> Option<String> {
    let check = &job.check;
    let empty = check.invariants.is_empty()
        && check.temporal.is_empty()
        && matches!(&check.runs, Runs::Named(names) if names.is_empty());
    let (imported, run) = places.filter(|_| empty)?.deeper_test(&check.main)?;
    Some(plays_no_run(&check.main, imported, &run))
}

fn quint_names(model: &earnest_ir::Model, tested: &[String]) -> Vec<(String, String)> {
    model
        .runs
        .scripts
        .iter()
        .filter_map(|script| {
            let id = &script.id;
            let ending = format!("{QUALIFIED}{id}");
            let alike: Vec<&String> = tested
                .iter()
                .filter(|name| *name == id || name.ends_with(&ending))
                .collect();
            let named = match alike.as_slice() {
                [only] => *only,
                _ => alike.iter().find(|name| *name == &id)?,
            };
            Some((id.clone(), named.clone()))
        })
        .collect()
}

fn placed_all(located: Vec<Located>, places: Option<&Places>, job: &Job) -> Vec<Problem> {
    match places {
        Some(found) => place_all(located, found, &job.check.main, &job.real, &job.shown),
        None => located.into_iter().map(|each| each.problem).collect(),
    }
}

fn one_per_file(files: Vec<ModelFile>) -> Vec<ModelFile> {
    let mut kept: Vec<ModelFile> = Vec::with_capacity(files.len());
    for file in files {
        let alone = file.declared.is_empty();
        let Content::Unreadable(problems) = file.content else {
            kept.push(file);
            continue;
        };
        let earlier = kept.iter_mut().find(|other| {
            alone
                && other.path == file.path
                && other.declared.is_empty()
                && matches!(other.content, Content::Unreadable(_))
        });
        match earlier {
            Some(ModelFile {
                content: Content::Unreadable(found),
                ..
            }) => {
                found.extend(problems);
                found.sort_by_key(Problem::place);
            }
            _ => kept.push(ModelFile {
                content: Content::Unreadable(problems),
                ..file
            }),
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::{QuintPlan, Selection, compile_said, compiled_all, found, found_checks};
    use crate::discovery::discover;
    use crate::print::DomainReport;
    use crate::run::Bounds;
    use crate::unchanged::{Outcome, Serving, Unchanged};
    use earnest_quint_syntax::{Problem, Target};
    use std::collections::{BTreeSet, HashMap};
    use std::env;
    use std::fs;
    use std::path::Path;
    use std::sync::Mutex;

    const FOLDER_VARIABLE: &str = "EARNEST_LISTED_FOLDER";
    const LIST_VARIABLE: &str = "EARNEST_LISTED_CHECKS";

    static RECORDED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static PARSED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static READ: Mutex<Vec<String>> = Mutex::new(Vec::new());

    pub(super) fn record_front_end(shown: &str) {
        if let Ok(mut read) = READ.lock() {
            read.push(shown.to_owned());
        }
    }

    pub(super) fn record_parse(shown: &str) {
        if let Ok(mut parsed) = PARSED.lock() {
            parsed.push(shown.to_owned());
        }
    }

    pub(super) fn record(target: &Target, file: &str) {
        let mut words: Vec<&str> = vec![
            "compile",
            "--target",
            "json",
            "--main",
            &target.main,
            "--init",
            &target.init,
            "--step",
            &target.step,
        ];
        for (flag, text) in [
            ("--invariant", &target.invariant),
            ("--temporal", &target.temporal),
        ] {
            if let Some(text) = text {
                words.extend([flag, text.as_str()]);
            }
        }
        words.push(file);
        if let Ok(mut recorded) = RECORDED.lock() {
            recorded.push(words.join("\t"));
        }
    }

    #[test]
    #[ignore = "writes the list of checks to the file named by EARNEST_LISTED_CHECKS"]
    fn the_checks_earnest_compiles_are_listed_as_quint_compile_is_called() {
        let list = env::var(LIST_VARIABLE).expect("EARNEST_LISTED_CHECKS names the list to write");
        let folder = env::var(FOLDER_VARIABLE).unwrap_or_else(|_| "tasks".to_owned());
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .expect("the repository is two folders above the CLI");
        let listed = discover(&[root.join(folder)])
            .expect("the folder can be searched")
            .listed;
        let (_, candidates) = found(&listed);
        let mut files = Vec::new();
        let found = found_checks(&candidates, 1, (&BTreeSet::new(), None), &mut files);
        let (checks, places) = (found.checks, found.places);
        compiled_all(
            &checks,
            &vec![None; checks.len()],
            (&HashMap::new(), &places),
            1,
        );
        let prefix = format!("{}/", root.to_string_lossy());
        let lines: BTreeSet<String> = RECORDED
            .lock()
            .expect("the list can be read")
            .iter()
            .map(|line| line.replace(&prefix, ""))
            .collect();
        let mut text = lines.into_iter().collect::<Vec<_>>().join("\n");
        text.push('\n');
        fs::write(&list, text).expect("the list can be written");
    }

    fn problem(code: &str, message: &str, source: &str) -> Problem {
        Problem {
            code: code.to_owned(),
            message: message.to_owned(),
            source: source.to_owned(),
            line: 4,
            column: 22,
        }
    }

    #[test]
    fn a_compile_error_is_said_as_the_first_line_quint_prints_for_it() {
        assert_eq!(
            compile_said(&problem(
                "QNT000",
                "Couldn't unify int and bool\nTrying to unify int and bool",
                "/specs/a.qnt"
            )),
            (
                "Error [QNT000]: Couldn't unify int and bool".to_owned(),
                true
            ),
            "an error at a place: its first line, the place after it"
        );
        assert_eq!(
            compile_said(&problem("QNT404", "Name 'nope' not found", "")),
            ("error: [QNT404] Name 'nope' not found".to_owned(), false),
            "an error in what the command line names, with no place"
        );
        assert_eq!(
            compile_said(&problem("QNT405", "module zz does not exist", "")),
            ("error: module zz does not exist".to_owned(), false),
            "a main module that is not there, which Quint prints with no code"
        );
        assert_eq!(
            compile_said(&problem(
                "QNT000",
                "Internal error while flattening [QNT404] Name 'twice' not found",
                ""
            )),
            (
                "Error: Internal error while flattening [QNT404] Name 'twice' not found".to_owned(),
                false
            ),
            "the flattener's internal error, as Node prints what Quint throws"
        );
        assert_eq!(
            compile_said(&problem(
                "unreadable",
                "Quint's type checker throws here",
                "/a.qnt"
            )),
            ("Quint's type checker throws here".to_owned(), true),
            "a file the front end refuses where Quint throws, in its own words"
        );
        assert_eq!(
            compile_said(&problem(
                "unreadable",
                "earnest could not start the thread",
                ""
            )),
            ("earnest could not start the thread".to_owned(), false),
            "a refusal of earnest's own with no place, in its own words and with no code"
        );
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Siblings {
        Unmarked,
        Marked,
    }

    fn counters_source(siblings: Siblings) -> String {
        use std::fmt::Write;
        let mut text = String::from(
            "module Counter {\n\
             \tconst LIMIT: int\n\
             \tvar x: int\n\
             \taction init = x' = 0\n\
             \taction step = all { x < LIMIT, x' = x + 1 }\n\
             \tval inRange = x >= 0 and x <= LIMIT\n\
             }\n\n\
             /// @check selectedInv\n\
             module Selected {\n\
             \timport Counter(LIMIT = 2).* from \"./Counters\"\n\
             \tval selectedInv = inRange\n\
             }\n",
        );
        for index in 1..=12 {
            text.push('\n');
            if siblings == Siblings::Marked {
                text.push_str("/// @check inRange\n");
            }
            let _ = write!(
                text,
                "module Extra{index} {{\n\
                 \timport Counter(LIMIT = {index}).* from \"./Counters\"\n\
                 }}\n"
            );
        }
        text
    }

    const SPECS: usize = 8;

    fn parses_in(folder: &Path) -> Vec<String> {
        let prefix = folder.to_string_lossy().into_owned();
        let mut found: Vec<String> = PARSED
            .lock()
            .expect("the parses can be read")
            .iter()
            .filter(|shown| shown.starts_with(&prefix))
            .filter_map(|shown| Path::new(shown).file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        found.sort();
        found
    }

    fn specs_and_an_unmarked_file_importing_them() -> tempfile::TempDir {
        use std::fmt::Write;
        let folder = tempfile::tempdir().expect("a temporary folder");
        let mut all = String::from("module All {\n");
        for index in 1..=SPECS {
            let spec = format!(
                "module Spec{index} {{\n\
                 \tvar x: int\n\
                 \taction init = x' = 0\n\
                 \taction step = x' = if (x < {index}) x + 1 else 0\n\
                 \tval inRange = x <= {index}\n\
                 }}\n\n\
                 /// @check inRange\n\
                 module Check{index} {{\n\
                 \timport Spec{index}.*\n\
                 }}\n"
            );
            fs::write(folder.path().join(format!("spec{index}.qnt")), spec)
                .expect("the spec can be written");
            let _ = writeln!(
                all,
                "\timport Spec{index} as S{index} from \"./spec{index}\""
            );
        }
        all.push_str("\tval everyRange = S1::inRange and S2::inRange\n}\n");
        fs::write(folder.path().join("all.qnt"), all).expect("the importer can be written");
        folder
    }

    #[test]
    fn planning_a_folder_parses_each_marked_file_once_and_never_an_unmarked_file_that_imports_them()
    {
        let folder = specs_and_an_unmarked_file_importing_them();
        let listed = discover(&[folder.path().to_path_buf()])
            .expect("the folder is discovered")
            .listed;
        let plan = QuintPlan::plan(&listed, 1, Selection::default());
        assert!(plan.problems.is_empty(), "no problems: {:?}", plan.problems);
        let mut names: Vec<&str> = plan.checks.iter().map(super::Job::model_name).collect();
        names.sort_unstable();
        let expected: Vec<String> = (1..=SPECS).map(|index| format!("Check{index}")).collect();
        assert_eq!(names, expected, "every marked module is a check");
        assert_eq!(
            plan.places.len(),
            SPECS,
            "the plan keeps the places of the files that hold its checks, and no other"
        );
        let mut specs: Vec<String> = (1..=SPECS)
            .map(|index| format!("spec{index}.qnt"))
            .collect();
        specs.sort();
        assert_eq!(
            parses_in(folder.path()),
            specs,
            "each marked file is parsed once, and the unmarked file that imports all of them not \
             at all"
        );

        let importer = folder.path().join("all.qnt");
        let listed = discover(&[importer])
            .expect("the file is discovered")
            .listed;
        let plan = QuintPlan::plan(&listed, 1, Selection::default());
        assert!(plan.checks.is_empty(), "the unmarked file holds no check");
        assert_eq!(
            plan.problems.len(),
            1,
            "named on the command line, the unmarked file is read and said to be no model"
        );
        assert!(parses_in(folder.path()).contains(&"all.qnt".to_owned()));
    }

    #[test]
    fn an_unmarked_file_an_old_checks_file_names_is_read_so_its_marks_can_be_written() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        fs::write(
            folder.path().join("named.qnt"),
            "module Named {\n\tvar x: int\n\taction init = x' = 0\n\taction step = x' = x\n\tval inv = x == 0\n}\n",
        )
        .expect("the spec can be written");
        fs::write(
            folder.path().join("earnest.quint.json"),
            r#"{"checks": [{"file": "named.qnt", "main": "Named", "invariants": ["inv"]}]}"#,
        )
        .expect("the old checks file can be written");
        let listed = discover(&[folder.path().to_path_buf()])
            .expect("the folder is discovered")
            .listed;
        let plan = QuintPlan::plan(&listed, 1, Selection::default());
        assert_eq!(parses_in(folder.path()), vec!["named.qnt".to_owned()]);
        assert_eq!(plan.problems.len(), 1, "{:?}", plan.problems);
        let said: String = plan.problems[0]
            .problems()
            .iter()
            .map(|problem| problem.message.as_str())
            .collect();
        assert!(
            said.contains("above `module Named` (`named.qnt:1`)"),
            "the old checks file is answered with where each mark goes: {said}"
        );
    }

    #[test]
    fn selecting_by_model_or_rule_prepares_only_matching_setups_regardless_of_sibling_marks() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let prepare_count =
            |siblings: Siblings, selection: Selection<'_>| -> (usize, Vec<String>) {
                let folder = tempfile::tempdir().expect("a temporary folder");
                let path = folder.path().join("Counters.qnt");
                fs::write(&path, counters_source(siblings)).expect("the file can be written");
                let listed = discover(&[path]).expect("the file is discovered").listed;
                let plan = QuintPlan::plan(&listed, 1, selection);
                let planned = plan.checks.len();
                let prepared = AtomicUsize::new(0);
                let (problems, built) = plan.run_streaming((1, None), |file, _| {
                    prepared.fetch_add(1, Ordering::Relaxed);
                    file.models()
                        .iter()
                        .map(|readable| readable.model.name.clone())
                        .collect::<Vec<_>>()
                });
                assert!(
                    problems.is_empty(),
                    "no parse or mark problems: {problems:?}"
                );
                assert_eq!(
                    prepared.load(Ordering::Relaxed),
                    planned,
                    "only planned checks are prepared"
                );
                (
                    prepared.load(Ordering::Relaxed),
                    built.into_iter().flatten().collect(),
                )
            };

        let (plain_model_unmarked, names_a) = prepare_count(
            Siblings::Unmarked,
            Selection {
                model: Some("Selected"),
                rule: None,
            },
        );
        let (plain_model_marked, names_b) = prepare_count(
            Siblings::Marked,
            Selection {
                model: Some("Selected"),
                rule: None,
            },
        );
        assert_eq!(
            plain_model_unmarked, 1,
            "one setup prepared without sibling marks"
        );
        assert_eq!(
            plain_model_marked, plain_model_unmarked,
            "--model prepares the same count even when 12 sibling setups are marked"
        );
        assert_eq!(names_a, ["Selected"]);
        assert_eq!(names_b, ["Selected"]);

        let (rule_unmarked, rule_names_a) = prepare_count(
            Siblings::Unmarked,
            Selection {
                model: None,
                rule: Some("selectedInv"),
            },
        );
        let (rule_marked, rule_names_b) = prepare_count(
            Siblings::Marked,
            Selection {
                model: None,
                rule: Some("selectedInv"),
            },
        );
        assert_eq!(
            rule_unmarked, 1,
            "one setup prepared for --rule without sibling marks"
        );
        assert_eq!(
            rule_marked, rule_unmarked,
            "--rule prepares the same count even when 12 sibling setups are marked"
        );
        assert_eq!(rule_names_a, ["Selected"]);
        assert_eq!(rule_names_b, ["Selected"]);

        let (all_marked, all_names) = prepare_count(Siblings::Marked, Selection::default());
        assert_eq!(
            all_marked, 13,
            "without a filter every marked setup is prepared"
        );
        assert_eq!(all_names.len(), 13);
    }

    fn front_ends_in(folder: &Path) -> usize {
        let prefix = folder.to_string_lossy().into_owned();
        READ.lock()
            .expect("the readings can be read")
            .iter()
            .filter(|shown| shown.starts_with(&prefix))
            .count()
    }

    const BASE: &str = "module Base {\n  pure val LIMIT = 3\n}\n";
    const COUNTER: &str = "module Counter {\n\
                           \x20 import Base.* from \"./base\"\n\
                           \x20 var x: int\n\
                           \x20 action init = x' = 0\n\
                           \x20 action step = x' = if (x < LIMIT) x + 1 else 0\n\
                           \x20 val inRange = x <= LIMIT\n\
                           }\n";
    const CHECK: &str =
        "/// @check inRange\nmodule Check {\n  import Counter.* from \"./counter\"\n}\n";
    const LONE: &str = "/// @check small\nmodule Lone {\n\
                        \x20 var y: int\n\
                        \x20 action init = y' = 0\n\
                        \x20 action step = y' = if (y < 2) y + 1 else y\n\
                        \x20 val small = y <= 2\n\
                        }\n";

    fn checks_importing_through_another_file() -> tempfile::TempDir {
        let folder = tempfile::tempdir().expect("a temporary folder");
        for (name, text) in [
            ("base.qnt", BASE),
            ("counter.qnt", COUNTER),
            ("check.qnt", CHECK),
            ("lone.qnt", LONE),
            ("notes.qnt", "module Notes {\n  pure val unused = 1\n}\n"),
        ] {
            fs::write(folder.path().join(name), text).expect("the file can be written");
        }
        folder
    }

    struct Ran {
        kept: Vec<String>,
        fresh: usize,
        front_ends: usize,
    }

    fn run_keeping(folder: &Path, unchanged: &Unchanged, selection: Selection<'_>) -> Ran {
        let before = front_ends_in(folder);
        let listed = discover(&[folder.to_path_buf()])
            .expect("the folder is discovered")
            .listed;
        let mut plan = QuintPlan::plan_keeping(&listed, 1, selection, Some(unchanged));
        let (kept, fresh) = plan.take_kept();
        let (_, built) = plan.run_streaming((1, None), |file, _| file.declared);
        let fresh_files = fresh.len();
        for each in fresh {
            let outcomes = each
                .checks()
                .iter()
                .map(|(at, name)| Outcome::Unreadable {
                    name: name.clone(),
                    declared: built.get(*at).cloned().unwrap_or_default(),
                    problems: Vec::new(),
                })
                .collect();
            unchanged.keep(each, outcomes);
        }
        let mut kept: Vec<String> = kept
            .iter()
            .map(|(_, outcome)| outcome.name().to_owned())
            .collect();
        kept.sort();
        Ran {
            kept,
            fresh: fresh_files,
            front_ends: front_ends_in(folder).saturating_sub(before),
        }
    }

    fn bounds() -> Bounds {
        Bounds {
            max_states: 1000,
            time_limit: None,
            jobs: 1,
        }
    }

    #[test]
    fn a_check_whose_files_are_all_unchanged_is_given_again_with_no_parse_typecheck_or_compile() {
        let folder = checks_importing_through_another_file();
        let store = tempfile::tempdir().expect("a temporary folder");
        let unchanged = Unchanged::under(store.path(), bounds(), DomainReport::Off, Serving::Given);
        let first = run_keeping(folder.path(), &unchanged, Selection::default());
        assert!(
            first.kept.is_empty(),
            "nothing is kept before the first run"
        );
        assert_eq!(first.fresh, 2, "the two marked files are planned and kept");
        assert!(first.front_ends > 0, "the first run reads the files");
        let parsed = parses_in(folder.path()).len();
        let again = run_keeping(folder.path(), &unchanged, Selection::default());
        assert_eq!(again.kept, ["Check", "Lone"], "both checks are given again");
        assert_eq!(again.fresh, 0, "no file is planned again");
        assert_eq!(
            again.front_ends, 0,
            "no file is parsed, typechecked or compiled"
        );
        assert_eq!(parses_in(folder.path()).len(), parsed, "no parse at all");
    }

    #[test]
    fn a_change_to_a_checked_file_or_to_any_file_it_imports_plans_it_again() {
        let folder = checks_importing_through_another_file();
        let store = tempfile::tempdir().expect("a temporary folder");
        let unchanged = Unchanged::under(store.path(), bounds(), DomainReport::Off, Serving::Given);
        run_keeping(folder.path(), &unchanged, Selection::default());
        for (file, what) in [
            ("check.qnt", "the checked file"),
            ("counter.qnt", "a file it imports"),
            ("base.qnt", "a file imported through another file"),
        ] {
            let path = folder.path().join(file);
            let text = fs::read_to_string(&path).expect("the file can be read");
            fs::write(&path, format!("{text}// edited\n")).expect("the file can be written");
            let changed = run_keeping(folder.path(), &unchanged, Selection::default());
            assert_eq!(
                changed.kept,
                ["Lone"],
                "a change to {what} plans `Check` again"
            );
            assert_eq!(changed.fresh, 1, "a change to {what} plans one file");
            assert!(changed.front_ends > 0, "a change to {what} reads it");
            let again = run_keeping(folder.path(), &unchanged, Selection::default());
            assert_eq!(
                again.kept,
                ["Check", "Lone"],
                "after {what}, both are kept again"
            );
        }
        fs::write(folder.path().join("notes.qnt"), "module Notes {}\n").expect("written");
        let unrelated = run_keeping(folder.path(), &unchanged, Selection::default());
        assert_eq!(
            unrelated.kept,
            ["Check", "Lone"],
            "a file no check reads changes nothing"
        );
    }

    #[test]
    fn an_import_that_could_not_be_read_plans_the_file_again_once_it_can() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        fs::write(folder.path().join("check.qnt"), CHECK).expect("written");
        fs::write(folder.path().join("base.qnt"), BASE).expect("written");
        let store = tempfile::tempdir().expect("a temporary folder");
        let unchanged = Unchanged::under(store.path(), bounds(), DomainReport::Off, Serving::Given);
        let missing = run_keeping(folder.path(), &unchanged, Selection::default());
        assert_eq!(
            missing.fresh, 1,
            "the file that can't be read whole is kept too"
        );
        let again = run_keeping(folder.path(), &unchanged, Selection::default());
        assert_eq!(
            again.front_ends, 0,
            "and given again while the import is missing"
        );
        fs::write(folder.path().join("counter.qnt"), COUNTER).expect("written");
        let found = run_keeping(folder.path(), &unchanged, Selection::default());
        assert!(
            found.front_ends > 0,
            "the import is there now, so the file is read"
        );
        assert!(found.kept.is_empty(), "nothing is given from before");
    }

    #[test]
    fn a_run_for_one_model_gives_its_outcomes_and_keeps_nothing_new() {
        let folder = checks_importing_through_another_file();
        let store = tempfile::tempdir().expect("a temporary folder");
        let unchanged = Unchanged::under(store.path(), bounds(), DomainReport::Off, Serving::Given);
        let one = Selection {
            model: Some("Lone"),
            rule: None,
        };
        let first = run_keeping(folder.path(), &unchanged, one);
        assert_eq!(first.fresh, 0, "a run of one model keeps no file");
        run_keeping(folder.path(), &unchanged, Selection::default());
        let again = run_keeping(folder.path(), &unchanged, one);
        assert_eq!(again.kept, ["Lone"], "only the model asked for is given");
        assert_eq!(again.front_ends, 0, "and nothing is read");
    }

    #[test]
    fn without_serving_a_run_keeps_its_outcomes_but_gives_none_back() {
        let folder = checks_importing_through_another_file();
        let store = tempfile::tempdir().expect("a temporary folder");
        let not_serving =
            Unchanged::under(store.path(), bounds(), DomainReport::Off, Serving::Withheld);
        run_keeping(folder.path(), &not_serving, Selection::default());
        let again = run_keeping(folder.path(), &not_serving, Selection::default());
        assert!(again.kept.is_empty(), "`--no-cache` gives nothing back");
        assert!(again.front_ends > 0, "and reads every file");
        let serving = Unchanged::under(store.path(), bounds(), DomainReport::Off, Serving::Given);
        let later = run_keeping(folder.path(), &serving, Selection::default());
        assert_eq!(
            later.kept,
            ["Check", "Lone"],
            "what it kept serves a later run"
        );
    }

    #[test]
    fn a_folder_that_holds_an_old_checks_file_is_planned_in_full_each_run() {
        let folder = checks_importing_through_another_file();
        fs::write(folder.path().join("earnest.quint.json"), "[]\n").expect("written");
        let store = tempfile::tempdir().expect("a temporary folder");
        let unchanged = Unchanged::under(store.path(), bounds(), DomainReport::Off, Serving::Given);
        let first = run_keeping(folder.path(), &unchanged, Selection::default());
        assert_eq!(first.fresh, 0, "nothing is kept beside an old checks file");
        let again = run_keeping(folder.path(), &unchanged, Selection::default());
        assert!(again.kept.is_empty(), "nothing is given");
        assert!(again.front_ends > 0, "every marked file is read again");
    }
}
