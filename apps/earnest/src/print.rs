use crate::changes::{Difference, NotRead, for_the_chart, whys};
use crate::reading::{ModelFile, Readable};
use crate::run::only_runs_not_played;
use crate::run::{
    Checked, FindingResult, ModelResult, RuleResult, SetupName, Status, is_expected_result,
    whole_of,
};
use earnest_chart::{RuleChange, RuleChanges, one_line, rule_change_lines_noting};
use earnest_check::{EVERY_EXPECTED_FOUND, Packing, packing};
use earnest_diagnostics::Problem;
use earnest_ir::Model;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};

const INDENT: &str = "  ";
const STATUS_WIDTH: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Empty {
    Allowed,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DomainReport {
    Off,
    On,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct CheckedMeta {
    pub(crate) expected: Vec<String>,
    pub(crate) reachable: Vec<String>,
    pub(crate) counts: Option<(String, bool)>,
    pub(crate) unread: Vec<Problem>,
    pub(crate) domains: Option<Packing>,
}

pub(crate) fn meta_of(readable: &Readable, domains: DomainReport) -> CheckedMeta {
    CheckedMeta {
        expected: readable.expected.clone(),
        reachable: readable.reachable.clone(),
        counts: readable
            .counted
            .then(|| (counts_of(&readable.model), only_runs(&readable.model))),
        unread: readable.unread.clone(),
        domains: match domains {
            DomainReport::On => Some(packing(&readable.model)),
            DomainReport::Off => None,
        },
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Since<'a> {
    pub(crate) base: &'a str,
    pub(crate) changes: &'a [Difference],
    pub(crate) not_compared: &'a [NotRead],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Verified<'a> {
    pub(crate) files: &'a [ModelFile],
    pub(crate) skipped: &'a [String],
    pub(crate) no_model: &'a [String],
    pub(crate) checked: &'a [Checked],
    pub(crate) meta: &'a [CheckedMeta],
    pub(crate) since: Option<Since<'a>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Summary {
    models: usize,
    pass: usize,
    fail: usize,
    unfinished: usize,
    unreadable: usize,
}

impl Summary {
    pub(crate) fn is_empty(&self) -> bool {
        self.models == 0 && self.unreadable == 0
    }

    pub(crate) fn everything_passed(&self, empty: Empty) -> bool {
        self.fail == 0
            && self.unfinished == 0
            && self.unreadable == 0
            && (empty == Empty::Allowed || self.models > 0)
    }
}

const EXPECTED: &str = "broken";
const REACHED: &str = "reached";

#[derive(Debug, Serialize)]
struct ExpectedRule<'a> {
    #[serde(flatten)]
    rule: &'a RuleResult,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected: Option<&'static str>,
}

#[derive(Debug, Serialize)]
struct Expecting<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    setup: Option<&'a SetupName>,
    file: &'a str,
    line: u32,
    status: Status,
    states: usize,
    milliseconds: u64,
    cached: bool,
    reason: Option<&'a str>,
    rules: Vec<ExpectedRule<'a>>,
    findings: &'a [FindingResult],
    #[serde(rename = "runsNotPlayed", skip_serializing_if = "<[_]>::is_empty")]
    runs_not_played: &'a [String],
    #[serde(rename = "notJudged", skip_serializing_if = "<[_]>::is_empty")]
    not_judged: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    domains: Option<&'a Packing>,
}

#[derive(Debug, Serialize)]
struct WithDomains<'a> {
    #[serde(flatten)]
    result: &'a ModelResult,
    domains: &'a Packing,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Shown<'a> {
    Plain(&'a ModelResult),
    WithDomains(WithDomains<'a>),
    Expecting(Expecting<'a>),
}

fn shown<'a>(
    result: &'a ModelResult,
    (expected, reachable): Marked<'_>,
    domains: Option<&'a Packing>,
) -> Shown<'a> {
    if expected.is_empty() {
        return match domains {
            Some(domains) => Shown::WithDomains(WithDomains { result, domains }),
            None => Shown::Plain(result),
        };
    }
    Shown::Expecting(Expecting {
        name: &result.name,
        setup: result.setup.as_ref(),
        file: &result.file,
        line: result.line,
        status: result.status,
        states: result.states,
        milliseconds: result.milliseconds,
        cached: result.cached,
        reason: result.reason.as_deref(),
        rules: result
            .rules
            .iter()
            .map(|rule| ExpectedRule {
                rule,
                expected: if is_expected_result(reachable, rule) {
                    Some(REACHED)
                } else {
                    is_expected_result(expected, rule).then_some(EXPECTED)
                },
            })
            .collect(),
        findings: &result.findings,
        runs_not_played: &result.runs_not_played,
        not_judged: &result.not_judged,
        domains,
    })
}

#[derive(Debug, Serialize)]
struct Document<'a> {
    models: Vec<Shown<'a>>,
    unreadable: Vec<&'a Problem>,
    skipped: &'a [String],
    #[serde(rename = "noModel")]
    no_model: &'a [String],
    #[serde(rename = "ruleChanges")]
    rule_changes: &'a [Difference],
    #[serde(rename = "notCompared", skip_serializing_if = "<[_]>::is_empty")]
    not_compared: &'a [NotRead],
    summary: Summary,
}

type Marked<'a> = (&'a [String], &'a [String]);

fn counted(count: usize, one: &str, many: &str) -> String {
    let noun = if count == 1 { one } else { many };
    format!("{count} {noun}")
}

fn domain_lines(packing: &Packing) -> Vec<String> {
    let storage = if packing.packed_storage {
        format!("packed ({})", counted(packing.row_words, "word", "words"))
    } else {
        let grown = packing
            .fields
            .iter()
            .filter(|field| field.storage == earnest_check::FieldStorage::Grown)
            .count();
        format!(
            "general ({})",
            counted(grown, "grown field", "grown fields")
        )
    };
    let fast = packing.actions.packed.saturating_add(packing.actions.flat);
    let actions = format!(
        "{fast}/{} packed ({} row, {} flat, {} general)",
        packing.actions.total,
        packing.actions.packed,
        packing.actions.flat,
        packing.actions.general
    );
    let mut lines = vec![format!(
        "{INDENT}domains{INDENT}storage: {storage}{INDENT}actions: {actions}"
    )];
    for field in &packing.fields {
        let mut line = format!(
            "{INDENT}{INDENT}{}{INDENT}{}{INDENT}{} ({})",
            one_line(&field.name),
            one_line(&field.domain),
            field.storage.word(),
            counted(
                usize::try_from(field.bits).unwrap_or(usize::MAX),
                "bit",
                "bits"
            )
        );
        if let Some(reason) = &field.reason {
            line.push_str(INDENT);
            line.push_str(&one_line(reason));
        }
        lines.push(line);
    }
    lines
}

impl Verified<'_> {
    pub(crate) fn summary(&self) -> Summary {
        let with = |status: Status| {
            self.checked
                .iter()
                .filter(|checked| checked.result.status == status)
                .count()
        };
        let read_in_part = with(Status::Unreadable);
        Summary {
            models: self.checked.len().saturating_sub(read_in_part),
            pass: with(Status::Pass),
            fail: with(Status::Fail),
            unfinished: with(Status::Unfinished),
            unreadable: self
                .files
                .iter()
                .filter(|file| !file.problems().is_empty())
                .count()
                .saturating_add(read_in_part),
        }
    }

    fn readable_of(&self, checked: &Checked) -> Option<&Readable> {
        self.files
            .iter()
            .filter(|file| file.path == checked.result.file)
            .flat_map(ModelFile::models)
            .find(|readable| checked.is_of(readable))
    }

    fn expected_of(&self, index: usize, checked: &Checked) -> Marked<'_> {
        if let Some(meta) = self.meta.get(index) {
            return (meta.expected.as_slice(), meta.reachable.as_slice());
        }
        self.readable_of(checked).map_or((&[], &[]), |readable| {
            (readable.expected.as_slice(), readable.reachable.as_slice())
        })
    }

    fn unread_of(&self, index: usize, checked: &Checked) -> &[Problem] {
        if let Some(meta) = self.meta.get(index) {
            return meta.unread.as_slice();
        }
        self.readable_of(checked)
            .map_or(&[][..], |readable| readable.unread.as_slice())
    }

    pub(crate) fn text(&self) -> String {
        let mut lines = Vec::new();
        let mut checked = self.checked.iter().enumerate().peekable();
        for file in self.files {
            if !file.problems().is_empty() {
                lines.extend(unreadable_lines(file));
            }
            while let Some((index, next)) =
                checked.next_if(|(_, next)| next.result.file == file.path)
            {
                let counts = match self.meta.get(index) {
                    Some(meta) => meta.counts.clone(),
                    None => self
                        .readable_of(next)
                        .filter(|readable| readable.counted)
                        .map(|readable| (counts_of(&readable.model), only_runs(&readable.model))),
                };
                lines.push(model_line(
                    &next.result,
                    counts.as_ref().map(|(text, only)| (text.as_str(), *only)),
                ));
                if let Some(domains) = self.meta.get(index).and_then(|meta| meta.domains.as_ref()) {
                    lines.extend(domain_lines(domains));
                }
                lines.extend(not_played_line(&next.result));
                let unread = self.unread_of(index, next);
                lines.extend(
                    not_judged_lines(&next.result.not_judged, unread)
                        .into_iter()
                        .map(|line| format!("{INDENT}{line}")),
                );
                lines.extend(next.detail.iter().map(|line| format!("{INDENT}{line}")));
            }
        }
        if let Some(since) = self.since {
            let changes: Vec<RuleChange<'_>> = since
                .changes
                .iter()
                .map(Difference::for_the_chart)
                .collect();
            let whys = whys(since.not_compared, since.base);
            let not_compared = for_the_chart(since.not_compared, &whys);
            lines.extend(rule_change_lines_noting(
                &RuleChanges {
                    base: since.base,
                    changes: &changes,
                },
                &not_compared,
            ));
        }
        lines.extend(skipped_line(self.skipped.len()));
        lines.extend(no_model_line(self.no_model.len()));
        lines.push(summary_line(&self.summary()));
        lines.join("\n")
    }

    pub(crate) fn json(&self) -> Result<String, String> {
        let mut unreadable: Vec<&Problem> = Vec::new();
        let mut checked_iter = self.checked.iter().enumerate().peekable();
        for file in self.files {
            unreadable.extend(file.problems());
            if self.meta.is_empty() {
                unreadable.extend(file.models().iter().flat_map(|readable| &readable.unread));
            } else {
                while let Some((index, _)) =
                    checked_iter.next_if(|(_, next)| next.result.file == file.path)
                {
                    if let Some(meta) = self.meta.get(index) {
                        unreadable.extend(&meta.unread);
                    }
                }
            }
        }
        let document = Document {
            models: self
                .checked
                .iter()
                .enumerate()
                .map(|(index, checked)| {
                    shown(
                        &checked.result,
                        self.expected_of(index, checked),
                        self.meta.get(index).and_then(|meta| meta.domains.as_ref()),
                    )
                })
                .collect(),
            unreadable,
            skipped: self.skipped,
            no_model: self.no_model,
            rule_changes: self.since.map_or(&[], |since| since.changes),
            not_compared: self.since.map_or(&[], |since| since.not_compared),
            summary: self.summary(),
        };
        serde_json::to_string_pretty(&document)
            .map_err(|error| format!("the results can't be written as JSON: {error}"))
    }
}

fn only_runs(model: &Model) -> bool {
    model.rules.is_empty() && model.runs.eventually.is_empty() && !model.runs.scripts.is_empty()
}

fn counts_of(model: &Model) -> String {
    let mut rules: Vec<&str> = Vec::new();
    let always = model.rules.iter().map(|rule| rule.id.as_str());
    let eventually = model.runs.eventually.iter().map(|rule| rule.id.as_str());
    for id in always.chain(eventually).map(whole_of) {
        if !rules.contains(&id) {
            rules.push(id);
        }
    }
    let mut runs: Vec<&str> = Vec::new();
    for id in model.runs.scripts.iter().map(|script| whole_of(&script.id)) {
        if !runs.contains(&id) {
            runs.push(id);
        }
    }
    format!(
        "{}, {}",
        counted(rules.len(), "rule", "rules"),
        counted(runs.len(), "run", "runs")
    )
}

fn model_line(result: &ModelResult, counts: Option<(&str, bool)>) -> String {
    let searched_nothing = result.rules.is_empty() && result.states == 0;
    let so_far = if !searched_nothing
        && result.reason.as_deref().is_some_and(|reason| {
            reason != EVERY_EXPECTED_FOUND && !only_runs_not_played(reason, &result.runs_not_played)
        }) {
        " so far"
    } else {
        ""
    };
    let mut fields = vec![
        format!("{:<STATUS_WIDTH$}", result.status.word()),
        one_line(&result.run_name()),
    ];
    if !counts.is_some_and(|(_, only_runs)| only_runs && result.states == 0) {
        fields.push(format!("{} states{so_far}", result.states));
    }
    fields.push(format!("{} ms", result.milliseconds));
    fields.extend(counts.map(|(text, _)| text.to_owned()));
    fields.extend(result.reason.as_ref().map(|reason| format!("({reason})")));
    if result.cached {
        fields.push("(cached)".to_owned());
    }
    fields.join(INDENT)
}

fn not_played_line(result: &ModelResult) -> Option<String> {
    if result.runs_not_played.is_empty() {
        return None;
    }
    Some(format!(
        "{INDENT}note{INDENT}runs not played: {} (written in a module this one imports, whose \
         runs are dropped when it is compiled as Quint: the checker plays them only in a setup it \
         builds itself; \
         as a last resort, write them in this module to play them here)",
        one_line(&result.runs_not_played.join(", "))
    ))
}

pub(crate) fn not_judged_lines(not_judged: &[String], unread: &[Problem]) -> Vec<String> {
    let mut lines = Vec::new();
    if !not_judged.is_empty() {
        lines.push(format!(
            "note{INDENT}not judged: {} (each reaches what the checker can't read, listed \
             below, so the check does not pass)",
            one_line(&not_judged.join(", "))
        ));
    }
    lines.extend(lines_of(unread));
    lines
}

pub(crate) fn problem_lines(file: &ModelFile) -> Vec<String> {
    lines_of(file.problems())
}

pub(crate) fn lines_of(problems: &[Problem]) -> Vec<String> {
    let mut lines = Vec::new();
    for problem in problems {
        let mut message = problem.message.lines();
        lines.push(format!(
            "{}:{}:{}{INDENT}{}{INDENT}{}",
            one_line(&problem.file),
            problem.line,
            problem.column,
            one_line(&problem.feature),
            one_line(message.next().unwrap_or_default())
        ));
        lines.extend(
            message
                .map(str::trim_end)
                .filter(|line| !line.trim().is_empty())
                .map(|line| format!("{INDENT}{INDENT}{line}")),
        );
    }
    lines
}

pub(crate) fn unreadable_lines(file: &ModelFile) -> Vec<String> {
    let mut header = format!(
        "{:<STATUS_WIDTH$}{INDENT}{}",
        "unreadable",
        one_line(&file.path)
    );
    if let Some(check) = file.quint_check() {
        header.push_str(INDENT);
        header.push_str(&one_line(check));
    }
    let mut lines = vec![header];
    lines.extend(
        problem_lines(file)
            .into_iter()
            .map(|line| format!("{INDENT}{line}")),
    );
    lines
}

pub(crate) fn skipped_line(count: usize) -> Option<String> {
    let noun = if count == 1 {
        "test file that uses"
    } else {
        "test files that use"
    };
    (count > 0).then(|| {
        format!(
            "{:<STATUS_WIDTH$}{INDENT}{count} {noun} the library",
            "skipped"
        )
    })
}

pub(crate) fn no_model_line(count: usize) -> Option<String> {
    let noun = if count == 1 {
        "file that uses the library and declares"
    } else {
        "files that use the library and declare"
    };
    (count > 0).then(|| {
        format!(
            "{:<STATUS_WIDTH$}{INDENT}{count} {noun} no model",
            "skipped"
        )
    })
}

fn summary_line(summary: &Summary) -> String {
    let line = format!(
        "{}: {} pass, {} fail, {} unfinished",
        counted(
            summary.models.saturating_add(summary.unreadable),
            "model",
            "models"
        ),
        summary.pass,
        summary.fail,
        summary.unfinished
    );
    if summary.unreadable > 0 {
        return format!("{line}, {} unreadable", summary.unreadable);
    }
    line
}

fn write_line(mut stream: impl Write, text: &str) {
    if text.is_empty() {
        return;
    }
    let written = stream
        .write_all(text.as_bytes())
        .and_then(|()| stream.write_all(b"\n"))
        .and_then(|()| stream.flush());
    drop(written);
}

pub(crate) fn to_stdout(text: &str) {
    write_line(io::stdout().lock(), text);
}

pub(crate) fn to_stderr(text: &str) {
    write_line(io::stderr().lock(), text);
}

#[cfg(test)]
mod tests {
    use super::{Empty, Since, Summary, Verified, shown, summary_line, write_line};
    use crate::changes::{Difference, Kind, Wording};
    use crate::discovery::{Found, Language};
    use crate::reading::{ModelFile, load};
    use crate::run::{Checked, ModelResult, RuleResult, Status};
    use serde_json::{Value, json};
    use std::io::{self, Write};

    fn file(path: &str, body: &str) -> ModelFile {
        load(Found::model(
            path,
            Language::TypeScript,
            &format!("import {{ m }} from \"@earnestjs/model\";\n{body}"),
        ))
    }

    fn files() -> Vec<ModelFile> {
        vec![
            file(
                "src/a.model.ts",
                "export const A = m.model(\"A\", { on: m.boolean() });\n",
            ),
            file("src/clock.model.ts", "export const now = Date.now();\n"),
            file(
                "src/z.model.ts",
                "export const Z = m.model(\"Z\", { on: m.boolean() });\n",
            ),
        ]
    }

    fn result(name: &str, file: &str, status: Status) -> ModelResult {
        ModelResult {
            name: name.to_owned(),
            setup: None,
            file: file.to_owned(),
            line: 2,
            status,
            states: 4,
            milliseconds: 1,
            cached: false,
            reason: None,
            runs_not_played: Vec::new(),
            not_judged: Vec::new(),
            rules: vec![RuleResult {
                id: "fine".to_owned(),
                says: "All is fine".to_owned(),
                verdict: "holds".to_owned(),
                path: None,
                kind: None,
                reason: None,
                repeats_from: None,
                quint_name: None,
            }],
            findings: Vec::new(),
        }
    }

    fn checked() -> Vec<Checked> {
        vec![
            Checked {
                position: 0,
                result: result("A", "src/a.model.ts", Status::Fail),
                detail: vec![
                    "stuck  nothing can happen".to_owned(),
                    "  start  on = false".to_owned(),
                ],
            },
            Checked {
                position: 0,
                result: ModelResult {
                    states: 1000,
                    milliseconds: 3,
                    reason: Some("state limit of 1000".to_owned()),
                    cached: true,
                    ..result("Z", "src/z.model.ts", Status::Unfinished)
                },
                detail: Vec::new(),
            },
        ]
    }

    #[test]
    fn a_result_with_expected_marks_keeps_its_runs_not_played_and_its_names_not_judged() {
        let result = ModelResult {
            runs_not_played: vec!["Base::upTest".to_owned()],
            not_judged: vec!["picked".to_owned()],
            ..result("A", "src/a.model.ts", Status::Unfinished)
        };
        let plain = serde_json::to_value(shown(&result, (&[], &[]), None)).unwrap_or_default();
        let marked = serde_json::to_value(shown(&result, (&["fine".to_owned()], &[]), None))
            .unwrap_or_default();
        for key in ["runsNotPlayed", "notJudged"] {
            assert_eq!(marked[key], plain[key], "{key}: {marked}");
        }
        assert_eq!(marked["runsNotPlayed"], json!(["Base::upTest"]), "{marked}");
        assert_eq!(marked["rules"][0]["expected"], "broken", "{marked}");
    }

    #[test]
    fn the_text_has_a_line_per_model_its_detail_each_unreadable_file_and_a_summary() {
        let (files, checked) = (files(), checked());
        let verified = Verified {
            files: &files,
            skipped: &[],
            no_model: &[],
            checked: &checked,
            meta: &[],
            since: None,
        };
        let problem = &files[1].problems()[0];
        assert_eq!(
            verified.text(),
            format!(
                "\
fail        A  4 states  1 ms
  stuck  nothing can happen
    start  on = false
unreadable  src/clock.model.ts
  src/clock.model.ts:2:{}  `Date.now`  {}
unfinished  Z  1000 states so far  3 ms  (state limit of 1000)  (cached)
3 models: 0 pass, 1 fail, 1 unfinished, 1 unreadable",
                problem.column, problem.message
            )
        );
    }

    #[test]
    fn the_rule_changes_come_before_the_summary() {
        let (files, checked) = (files(), checked());
        let changes = [Difference {
            file: "tank.model.ts".to_owned(),
            model: "A".to_owned(),
            id: "fresh".to_owned(),
            change: Kind::Added,
            part: None,
            was: None,
            now: Some(Wording {
                says: "New".to_owned(),
                holds: "s.on".to_owned(),
            }),
        }];
        let verified = Verified {
            files: &files,
            skipped: &[],
            no_model: &[],
            checked: &checked,
            meta: &[],
            since: Some(Since {
                base: "origin/main",
                changes: &changes,
                not_compared: &[],
            }),
        };
        let text = verified.text();
        let tail: Vec<&str> = text.lines().rev().take(3).collect();
        assert_eq!(
            tail,
            [
                "3 models: 0 pass, 1 fail, 1 unfinished, 1 unreadable",
                "  added      A.fresh  \"New\"  tank.model.ts",
                "rule changes since origin/main",
            ]
        );
    }

    #[test]
    fn the_summary_counts_models_and_names_unreadable_files_only_when_there_are_some() {
        let summary = |models, pass, unreadable| Summary {
            models,
            pass,
            fail: 0,
            unfinished: 0,
            unreadable,
        };
        assert_eq!(
            summary_line(&summary(1, 1, 0)),
            "1 model: 1 pass, 0 fail, 0 unfinished"
        );
        assert_eq!(
            summary_line(&summary(0, 0, 0)),
            "0 models: 0 pass, 0 fail, 0 unfinished"
        );
        assert_eq!(
            summary_line(&summary(2, 2, 2)),
            "4 models: 2 pass, 0 fail, 0 unfinished, 2 unreadable"
        );
        let readme_example = Summary {
            models: 3,
            pass: 1,
            fail: 1,
            unfinished: 1,
            unreadable: 1,
        };
        assert_eq!(
            summary_line(&readme_example),
            "4 models: 1 pass, 1 fail, 1 unfinished, 1 unreadable",
            "the last line of the README's text example"
        );
        assert!(
            summary(2, 2, 0).everything_passed(Empty::Failed),
            "two models pass"
        );
        assert!(
            !summary(2, 2, 1).everything_passed(Empty::Failed),
            "a file is unreadable"
        );
        assert!(
            !summary(0, 0, 0).everything_passed(Empty::Failed),
            "nothing checked fails without `--allow-empty`"
        );
        assert!(
            summary(0, 0, 0).everything_passed(Empty::Allowed),
            "nothing checked passes with `--allow-empty`"
        );
    }

    #[test]
    fn the_json_has_the_documented_members() {
        let (files, checked) = (files(), checked());
        let verified = Verified {
            files: &files,
            skipped: &[],
            no_model: &[],
            checked: &checked,
            meta: &[],
            since: None,
        };
        let document: Value = serde_json::from_str(&verified.json().unwrap()).unwrap();
        assert_eq!(
            document["summary"],
            json!({ "models": 2, "pass": 0, "fail": 1, "unfinished": 1, "unreadable": 1 })
        );
        assert_eq!(document["ruleChanges"], json!([]), "no base, no changes");
        assert_eq!(
            document["models"][1],
            json!({
                "name": "Z",
                "file": "src/z.model.ts",
                "line": 2,
                "status": "unfinished",
                "states": 1000,
                "milliseconds": 3,
                "cached": true,
                "reason": "state limit of 1000",
                "rules": [{ "id": "fine", "says": "All is fine", "verdict": "holds", "path": null }],
                "findings": [],
            })
        );
        let problem = &document["unreadable"][0];
        assert_eq!(problem["file"], "src/clock.model.ts", "the file");
        assert_eq!(problem["line"], 2, "the line");
        assert_eq!(problem["feature"], "`Date.now`", "the feature");
        assert!(problem["column"].is_u64(), "the column");
        assert!(problem["message"].is_string(), "the sentence");
        assert!(
            !verified.json().unwrap().contains("detail"),
            "the text lines are not part of the JSON"
        );
    }

    #[test]
    fn a_model_or_file_name_with_a_line_break_stays_on_one_line() {
        let named = Checked {
            position: 0,
            result: result(
                "First\nSecond\u{b}Third",
                "first\nsecond.model.ts",
                Status::Pass,
            ),
            detail: Vec::new(),
        };
        let unreadable = file("first\nsecond.model.ts", "export const now = Date.now();\n");
        let files = [unreadable];
        let checked = [named];
        let text = Verified {
            files: &files,
            skipped: &[],
            no_model: &[],
            checked: &checked,
            meta: &[],
            since: None,
        }
        .text();
        let lines: Vec<&str> = text.lines().collect();
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("pass") && line.contains("First Second Third")),
            "the model is one line: {text}"
        );
        assert!(
            lines.iter().any(
                |line| line.starts_with("unreadable") && line.contains("first second.model.ts")
            ),
            "the file is one line: {text}"
        );
        assert!(
            lines
                .iter()
                .any(|line| line.contains("first second.model.ts:") && line.contains("`Date.now`")),
            "each problem names the file on its one line: {text}"
        );
    }

    struct ClosedPipe;

    impl Write for ClosedPipe {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }

    #[test]
    fn a_closed_pipe_is_not_a_panic() {
        write_line(ClosedPipe, "anything");
    }

    #[test]
    fn text_is_written_with_one_line_break_and_nothing_is_written_for_no_text() {
        let mut written = Vec::new();
        write_line(&mut written, "one\ntwo");
        assert_eq!(written, b"one\ntwo\n", "one line break at the end");
        let mut nothing = Vec::new();
        write_line(&mut nothing, "");
        assert!(nothing.is_empty(), "no empty line");
    }
}
