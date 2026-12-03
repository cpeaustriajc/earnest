use crate::arguments::Verify;
use crate::cache::{Cache, Key};
use crate::changes::{Compare, check_base, rule_changes};
use crate::commands::{Exit, Gathered, gather, limits_of, refusing, say_what_is_unread};
use crate::discovery::{Listed, discover};
use crate::print::{
    CheckedMeta, DomainReport, Empty, Since, Verified, meta_of, to_stderr, to_stdout,
};
use crate::quint::{QuintPlan, Selection, SourceText};
use crate::reading::{Content, Declared, ModelFile, load};
use crate::run::{
    Bounds, Checked, Expecting, Graphs, Search, Stops, checked, explore_expecting, explore_one,
};
use crate::select::{Target, select_with_removed};
use crate::unchanged::{Fresh, Outcome, Serving, Unchanged};
use earnest_check::stopped_by_time_limit;
use std::path::Path;
use std::ptr;
use std::sync::Mutex;

const HERE: &str = ".";

#[derive(Debug)]
struct Entry<'a> {
    file: &'a ModelFile,
    path: &'a str,
    key: Key,
    stored: Vec<Checked>,
    fresh: Vec<Checked>,
}

fn is_result_of(stored: &Checked, target: &Target<'_>) -> bool {
    stored.is_of(target.readable)
}

fn served(stored: &Checked) -> Checked {
    let mut served = stored.clone();
    served.result.cached = true;
    served.result.milliseconds = 0;
    served
}

fn entries<'a>(
    targets: &[Target<'a>],
    arguments: &Verify,
    bounds: Bounds,
    cache: &Cache,
) -> Vec<Entry<'a>> {
    let rule = arguments.selection.rule.as_deref();
    let mut entries: Vec<Entry<'a>> = Vec::new();
    for target in targets {
        let path = target.file.path.as_str();
        if entries
            .last()
            .is_some_and(|entry| ptr::eq(entry.file, target.file))
        {
            continue;
        }
        let key = Key::new(&cached_as(target.file), &target.file.source, bounds, rule);
        let stored = cache.load(&key);
        entries.push(Entry {
            file: target.file,
            path,
            key,
            stored,
            fresh: Vec::new(),
        });
    }
    entries
}

fn cached_as(file: &ModelFile) -> String {
    match file.quint_check() {
        Some(check) => match file.models().first() {
            Some(readable) => {
                let judged: Vec<&str> = readable.model.rule_ids().collect();
                format!(
                    "{}\n{check}\njudged:{}\nexpected:{}",
                    file.path,
                    judged.join(","),
                    readable.expected.join(",")
                )
            }
            None => format!("{}\n{check}", file.path),
        },
        None => file.path.clone(),
    }
}

fn is_lasting(key: &Key, checked: &Checked) -> bool {
    !(key.has_time_limit()
        && checked
            .result
            .reason
            .as_deref()
            .is_some_and(stopped_by_time_limit))
}

fn keep(entry: &Entry<'_>, cache: &Cache) {
    if entry.fresh.is_empty() {
        return;
    }
    let still_current = |old: &&Checked| !entry.fresh.iter().any(|new| new.is_the_run_of(old));
    let models: Vec<Checked> = entry
        .stored
        .iter()
        .filter(still_current)
        .chain(
            entry
                .fresh
                .iter()
                .filter(|fresh| is_lasting(&entry.key, fresh)),
        )
        .cloned()
        .collect();
    if let Err(error) = cache.store(&entry.key, &models) {
        to_stderr(&format!(
            "warning: the result of {} was not cached: {error}",
            entry.path
        ));
    }
}

fn keep_one(cache: &Cache, lock: &Mutex<()>, key: &Key, path: &str, fresh: &Checked) {
    if !is_lasting(key, fresh) {
        return;
    }
    let Ok(_guard) = lock.lock() else {
        return;
    };
    let stored = cache.load(key);
    let mut models: Vec<Checked> = stored
        .into_iter()
        .filter(|old| !fresh.is_the_run_of(old))
        .collect();
    models.push(fresh.clone());
    if let Err(error) = cache.store(key, &models) {
        to_stderr(&format!(
            "warning: the result of {path} was not cached: {error}"
        ));
    }
}

fn check_all(
    targets: &[Target<'_>],
    arguments: &Verify,
    bounds: Bounds,
    domains: DomainReport,
) -> Result<(Vec<Checked>, Vec<CheckedMeta>), String> {
    let cache = Cache::under(Path::new(HERE));
    let mut entries = entries(targets, arguments, bounds, &cache);
    let entry_of = |entries: &[Entry<'_>], target: &Target<'_>| {
        entries
            .iter()
            .position(|entry| ptr::eq(entry.file, target.file))
    };
    let mut results: Vec<Option<Checked>> = targets
        .iter()
        .map(|target| {
            let entry = entries.get(entry_of(&entries, target)?)?;
            entry
                .stored
                .iter()
                .find(|stored| is_result_of(stored, target))
                .filter(|_| !arguments.no_cache)
                .map(served)
        })
        .collect();
    let missing: Vec<usize> = (0..targets.len())
        .filter(|position| results.get(*position).is_some_and(Option::is_none))
        .collect();
    let rule = arguments.selection.rule.as_deref();
    let searches: Vec<Expecting<'_>> = missing
        .iter()
        .filter_map(|position| targets.get(*position))
        .map(|target| Expecting {
            search: Search {
                model: &target.readable.model,
                only_rule: rule,
            },
            expected: &target.readable.expected,
            reachable: &target.readable.reachable,
            stops: Stops::Early,
        })
        .collect();
    let ran = explore_expecting(&searches, bounds, Graphs::Dropped);
    let checked_targets = missing
        .iter()
        .filter_map(|position| Some((*position, targets.get(*position)?)));
    for ((position, target), ran) in checked_targets.zip(&ran) {
        let fresh = checked(target.readable, ran)?;
        if let Some(entry) = entry_of(&entries, target).and_then(|at| entries.get_mut(at)) {
            entry.fresh.push(fresh.clone());
        }
        if let Some(slot) = results.get_mut(position) {
            *slot = Some(fresh);
        }
    }
    for entry in &entries {
        keep(entry, &cache);
    }
    let meta: Vec<CheckedMeta> = targets
        .iter()
        .map(|target| meta_of(target.readable, domains))
        .collect();
    Ok((results.into_iter().flatten().collect(), meta))
}

struct StreamedChecked {
    path: String,
    declared: Vec<Declared>,
    checked: Checked,
    meta: CheckedMeta,
}

enum Streamed {
    Checked(Box<StreamedChecked>),
    Unreadable(ModelFile),
    Error(String),
}

fn outcome_of(streamed: &Streamed, name: &str, fresh: &Fresh) -> Option<Outcome> {
    match streamed {
        Streamed::Checked(done) if fresh.lasts(&done.checked) => Some(Outcome::Checked {
            name: name.to_owned(),
            declared: done.declared.clone(),
            checked: Box::new(done.checked.clone()),
            meta: Box::new(done.meta.clone()),
        }),
        Streamed::Unreadable(ModelFile {
            declared,
            content: Content::Unreadable(problems),
            ..
        }) => Some(Outcome::Unreadable {
            name: name.to_owned(),
            declared: declared.clone(),
            problems: problems.clone(),
        }),
        Streamed::Checked(_) | Streamed::Unreadable(_) | Streamed::Error(_) => None,
    }
}

fn keep_fresh(unchanged: &Unchanged, fresh: Fresh, streamed: &[Streamed]) {
    let outcomes: Option<Vec<Outcome>> = fresh
        .checks()
        .iter()
        .map(|(at, name)| outcome_of(streamed.get(*at)?, name, &fresh))
        .collect();
    if let Some(outcomes) = outcomes {
        unchanged.keep(fresh, outcomes);
    }
}

fn streamed_of(path: String, outcome: Outcome) -> Streamed {
    match outcome {
        Outcome::Checked {
            declared,
            checked,
            meta,
            ..
        } => Streamed::Checked(Box::new(StreamedChecked {
            path,
            declared,
            checked: served(&checked),
            meta: *meta,
        })),
        Outcome::Unreadable {
            declared, problems, ..
        } => Streamed::Unreadable(ModelFile {
            path,
            source: String::new(),
            declared,
            content: Content::Unreadable(problems),
        }),
    }
}

fn check_streamed_one(
    file: ModelFile,
    arguments: &Verify,
    bounds: Bounds,
    domains: DomainReport,
    (cache, cache_lock): (&Cache, &Mutex<()>),
    helpers: &earnest_check::Helpers,
) -> Streamed {
    if !file.problems().is_empty() {
        return Streamed::Unreadable(file);
    }
    let Some(readable) = file.models().first() else {
        return Streamed::Unreadable(file);
    };
    let key = Key::new(&cached_as(&file), &file.source, bounds, None);
    let cached = if arguments.no_cache {
        None
    } else {
        cache
            .load(&key)
            .into_iter()
            .find(|stored| stored.is_of(readable))
            .map(|stored| served(&stored))
    };
    let result = if let Some(found) = cached {
        found
    } else {
        let expecting = Expecting {
            search: Search {
                model: &readable.model,
                only_rule: None,
            },
            expected: &readable.expected,
            reachable: &readable.reachable,
            stops: Stops::Early,
        };
        let ran = explore_one(&expecting, bounds, Graphs::Dropped, helpers);
        match checked(readable, &ran) {
            Ok(fresh) => {
                keep_one(cache, cache_lock, &key, &file.path, &fresh);
                fresh
            }
            Err(error) => return Streamed::Error(error),
        }
    };
    let meta = meta_of(readable, domains);
    Streamed::Checked(Box::new(StreamedChecked {
        path: file.path,
        declared: file.declared,
        checked: result,
        meta,
    }))
}

fn verify_with_rule(
    arguments: &Verify,
    bounds: Bounds,
    domains: DomainReport,
    empty: Empty,
) -> Result<Exit, String> {
    let model = arguments.selection.models.model.as_deref();
    let rule = arguments.selection.rule.as_deref();
    let Gathered {
        files,
        skipped,
        no_model,
    } = gather(
        &arguments.selection.models,
        rule,
        bounds.jobs,
        SourceText::Compact,
    )?;
    let selected = select_with_removed(&files, model, rule, arguments.base.as_deref())
        .map_err(|error| refusing(&skipped, &no_model, model, rule, error))?;
    let targets = selected.targets;
    say_what_is_unread(&files, model, rule, &targets);
    let (checked, meta) = match check_all(&targets, arguments, bounds, domains) {
        Ok(found) => found,
        Err(error) => {
            to_stderr(&format!("error: {error}"));
            return Ok(Exit::Failed);
        }
    };
    finish(
        arguments,
        bounds,
        empty,
        Finished {
            files: &files,
            targets: &targets,
            skipped: &skipped,
            no_model: &no_model,
            checked: &checked,
            meta: &meta,
            unmatched: selected.unmatched,
        },
    )
}

fn streamed_quint(
    listed: &[Listed],
    arguments: &Verify,
    bounds: Bounds,
    (domains, selection): (DomainReport, Selection<'_>),
) -> (Vec<ModelFile>, Vec<Streamed>) {
    let unchanged = Unchanged::under(
        Path::new(HERE),
        bounds,
        domains,
        if arguments.no_cache {
            Serving::Withheld
        } else {
            Serving::Given
        },
    );
    let mut quint_plan = QuintPlan::plan_keeping(listed, bounds.jobs, selection, Some(&unchanged));
    let (kept, fresh) = quint_plan.take_kept();
    let cache = Cache::under(Path::new(HERE));
    let cache_lock = Mutex::new(());
    let (quint_problems, mut streamed) = quint_plan.run_streaming(bounds.jobs, |file, helpers| {
        check_streamed_one(
            file,
            arguments,
            bounds,
            domains,
            (&cache, &cache_lock),
            helpers,
        )
    });
    for each in fresh {
        keep_fresh(&unchanged, each, &streamed);
    }
    streamed.extend(
        kept.into_iter()
            .map(|(path, outcome)| streamed_of(path, outcome)),
    );
    (quint_problems, streamed)
}

fn verify_streamed(
    arguments: &Verify,
    bounds: Bounds,
    domains: DomainReport,
    empty: Empty,
) -> Result<Exit, String> {
    let model = arguments.selection.models.model.as_deref();
    let discovered = discover(&arguments.selection.models.paths)?;
    let (quint_problems, streamed) = streamed_quint(
        &discovered.listed,
        arguments,
        bounds,
        (domains, Selection { model, rule: None }),
    );
    let mut files: Vec<ModelFile> = discovered.found.into_iter().map(load).collect();
    files.extend(quint_problems);
    let mut paired: Vec<(Checked, CheckedMeta)> = Vec::new();
    for item in streamed {
        match item {
            Streamed::Checked(done) => {
                files.push(ModelFile {
                    path: done.path,
                    source: String::new(),
                    declared: done.declared,
                    content: Content::Models(Vec::new()),
                });
                paired.push((done.checked, done.meta));
            }
            Streamed::Unreadable(file) => files.push(file),
            Streamed::Error(error) => {
                to_stderr(&format!("error: {error}"));
                return Ok(Exit::Failed);
            }
        }
    }
    files.sort_by(|first, second| Path::new(&first.path).cmp(Path::new(&second.path)));
    let other_targets: Vec<Target<'_>> = files
        .iter()
        .flat_map(|file| {
            file.models()
                .iter()
                .map(move |readable| Target { file, readable })
        })
        .filter(|target| model.is_none_or(|name| target.readable.model.name == name))
        .collect();
    let unmatched = if model.is_some() && paired.is_empty() && other_targets.is_empty() {
        let selected = select_with_removed(&files, model, None, arguments.base.as_deref())
            .map_err(|error| {
                refusing(
                    &discovered.skipped,
                    &discovered.no_model,
                    model,
                    None,
                    error,
                )
            })?;
        say_what_is_unread(&files, model, None, &other_targets);
        selected.unmatched
    } else {
        None
    };
    if !other_targets.is_empty() {
        match check_all(&other_targets, arguments, bounds, domains) {
            Ok((other_checked, other_meta)) => {
                paired.extend(other_checked.into_iter().zip(other_meta));
            }
            Err(error) => {
                to_stderr(&format!("error: {error}"));
                return Ok(Exit::Failed);
            }
        }
    }
    paired.sort_by(|(first, _), (second, _)| {
        Path::new(&first.result.file).cmp(Path::new(&second.result.file))
    });
    let (checked, meta): (Vec<Checked>, Vec<CheckedMeta>) = paired.into_iter().unzip();
    finish(
        arguments,
        bounds,
        empty,
        Finished {
            files: &files,
            targets: &other_targets,
            skipped: &discovered.skipped,
            no_model: &discovered.no_model,
            checked: &checked,
            meta: &meta,
            unmatched,
        },
    )
}

struct Finished<'a> {
    files: &'a [ModelFile],
    targets: &'a [Target<'a>],
    skipped: &'a [String],
    no_model: &'a [String],
    checked: &'a [Checked],
    meta: &'a [CheckedMeta],
    unmatched: Option<String>,
}

fn finish(
    arguments: &Verify,
    bounds: Bounds,
    empty: Empty,
    finished: Finished<'_>,
) -> Result<Exit, String> {
    let model = arguments.selection.models.model.as_deref();
    let rule = arguments.selection.rule.as_deref();
    let compared = arguments.base.as_deref().map(|base| {
        let compare = Compare {
            base,
            roots: &arguments.selection.models.paths,
            files: finished.files,
            model,
            rule,
            bounds,
        };
        (base, rule_changes(&compare, finished.targets))
    });
    if let Some((base, compared)) = &compared {
        to_stderr(&compared.warnings(base).join("\n"));
    }
    if let Some(error) = finished.unmatched
        && compared
            .as_ref()
            .is_none_or(|(_, compared)| compared.lists_nothing())
    {
        return Err(refusing(
            finished.skipped,
            finished.no_model,
            model,
            rule,
            error,
        ));
    }
    let verified = Verified {
        files: finished.files,
        skipped: finished.skipped,
        no_model: finished.no_model,
        checked: finished.checked,
        meta: finished.meta,
        since: compared.as_ref().map(|(base, compared)| Since {
            base,
            changes: &compared.changes,
            not_compared: &compared.not_compared,
        }),
    };
    if arguments.output.json {
        match verified.json() {
            Ok(json) => to_stdout(&json),
            Err(error) => {
                to_stderr(&format!("error: {error}"));
                return Ok(Exit::Failed);
            }
        }
    } else {
        to_stdout(&verified.text());
    }
    let summary = verified.summary();
    if summary.is_empty() && empty == Empty::Failed {
        to_stderr("error: no model was checked (pass `--allow-empty` to exit 0)");
    }
    Ok(if summary.everything_passed(empty) {
        Exit::Passed
    } else {
        Exit::Failed
    })
}

pub(crate) fn verify(arguments: &Verify) -> Result<Exit, String> {
    let bounds = limits_of(&arguments.bounds);
    if let Some(base) = &arguments.base {
        check_base(base)?;
    }
    let domains = if arguments.output.domains {
        DomainReport::On
    } else {
        DomainReport::Off
    };
    let empty = if arguments.allow_empty {
        Empty::Allowed
    } else {
        Empty::Failed
    };
    if arguments.selection.rule.is_some() {
        verify_with_rule(arguments, bounds, domains, empty)
    } else {
        verify_streamed(arguments, bounds, domains, empty)
    }
}
