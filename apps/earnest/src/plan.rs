use crate::marks::{
    Doc, Kind, Mark, Role, chosen_empty, chosen_not_a_name, chosen_not_action, chosen_off_module,
    chosen_twice, chosen_unseen, commented_mark, constant_unset, listed_twice, misplaced_mark,
    module_mark_alone, named_twice, names_alone, names_off_module, names_unended, no_init_or_step,
    not_judged, not_seen, not_seen_named, nothing_to_judge, read_doc, second_mark, starts_a_mark,
    unknown_mark, unspaced_source,
};
use crate::places::{Marked, Places};
use crate::quint::{quint_text, shown_in_folder};
use earnest_diagnostics::{Place, Problem};
use earnest_quint::Runs;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

mod views;

pub(crate) use views::{Labels, Viewing};

const VALUES: [&str; 4] = ["val", "def", "pureval", "puredef"];
const TEMPORAL: &str = "temporal";
pub(crate) const DOC_SLASHES: &str = "///";
const UNSPACED_MARK: &str = "check";
const RUN: &str = "run";
const INIT: &str = "init";
const STEP: &str = "step";
const TOP_OF_FILE: Place = Place { line: 1, column: 1 };

pub(crate) type Spot = (PathBuf, u32, u32);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    pub(crate) name: Option<String>,
    pub(crate) main: String,
    pub(crate) init: String,
    pub(crate) step: String,
    pub(crate) invariants: Vec<String>,
    pub(crate) temporal: Vec<String>,
    pub(crate) expected: Vec<String>,
    pub(crate) reachable: Vec<String>,
    pub(crate) said: Vec<(String, String)>,
    pub(crate) runs: Runs,
    pub(crate) labels: Labels,
}

#[derive(Debug, Default)]
pub(crate) struct Planned {
    pub(crate) plans: Vec<Plan>,
    pub(crate) problems: Vec<(Option<String>, Problem)>,
    pub(crate) seen: BTreeSet<Spot>,
    pub(crate) marked: Vec<(Spot, Problem)>,
    pub(crate) viewing: Viewing,
    pub(crate) module_marked: bool,
}

struct Judged {
    name: String,
    id: u64,
    kind: Kind,
    says: Option<String>,
}

fn real(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn spot_key(spot: Option<(&str, u32, u32)>) -> Option<Spot> {
    spot.map(|(file, line, column)| (real(Path::new(file)), line, column))
}

fn what_is(places: &Places, id: u64) -> Option<&'static str> {
    match (places.kind_of(id), places.qualifier_of(id)) {
        (Some("def"), Some(qualifier))
            if VALUES.contains(&qualifier) || qualifier == TEMPORAL || qualifier == RUN =>
        {
            places
                .takes_parameters(id)
                .then_some("a definition with parameters")
        }
        (Some("def"), Some("action")) => Some("an `action`"),
        (Some("def"), _) => Some("a definition of that kind"),
        (Some("var"), _) => Some("a `var`"),
        (Some("const"), _) => Some("a `const`"),
        (Some("instance"), _) => Some("an instance"),
        (Some("import"), _) => Some("an `import`"),
        (Some("export"), _) => Some("an `export`"),
        (Some("typedef"), _) => Some("a type"),
        (Some("assume"), _) => Some("an `assume`"),
        _ => Some("a declaration of that kind"),
    }
}

fn fits(places: &Places, id: u64, kind: Kind) -> bool {
    let qualifier = places.qualifier_of(id).unwrap_or_default();
    match kind {
        Kind::Reachable => VALUES.contains(&qualifier),
        Kind::Holds | Kind::Broken => true,
    }
}

struct Placer<'a> {
    places: &'a Places,
    real: &'a Path,
    shown: &'a str,
    text: String,
}

impl Placer<'_> {
    fn at_definition(
        &self,
        each: &Marked<'_>,
        line: usize,
        (feature, message): (&str, &str),
    ) -> Problem {
        let Some((file, spot_line, column)) = each.spot else {
            return Problem::new(self.shown, TOP_OF_FILE, feature, message);
        };
        let doc_lines = u32::try_from(each.doc.split('\n').count()).unwrap_or(0);
        let offset = u32::try_from(line).unwrap_or(0);
        let place = Place {
            line: spot_line
                .saturating_add(1)
                .saturating_sub(doc_lines)
                .saturating_add(offset)
                .max(1),
            column: column.saturating_add(1),
        };
        let shown = shown_in_folder(Path::new(file), self.real, self.shown);
        Problem::new(&shown, place, feature, message)
    }

    fn module_line(&self, name: &str) -> Option<u32> {
        let position = self.text.lines().position(|line| {
            line.trim_start()
                .strip_prefix("module")
                .and_then(|rest| rest.trim_start().strip_prefix(name))
                .is_some_and(|rest| {
                    rest.is_empty()
                        || rest.starts_with(|each: char| each.is_whitespace() || each == '{')
                })
        })?;
        u32::try_from(position.saturating_add(1)).ok()
    }

    fn unspaced_above(&self, declared: u32, feature: &str) -> Vec<Problem> {
        let lines: Vec<&str> = self.text.lines().collect();
        let mut found = Vec::new();
        let mut at = usize::try_from(declared).unwrap_or(0).saturating_sub(1);
        while let Some(above) = at.checked_sub(1) {
            let Some(written) = lines.get(above).map(|line| line.trim()) else {
                break;
            };
            let Some(doc) = written.strip_prefix(DOC_SLASHES) else {
                break;
            };
            if let Some(mark) = doc.strip_prefix('@') {
                let place = Place {
                    line: u32::try_from(above.saturating_add(1)).unwrap_or(1),
                    column: 1,
                };
                found.push(Problem::new(
                    self.shown,
                    place,
                    feature,
                    &unspaced_source(mark),
                ));
            }
            at = above;
        }
        found.reverse();
        found
    }

    fn commented_above(&self, declared: usize) -> Vec<(usize, String)> {
        let lines: Vec<&str> = self.text.lines().map(str::trim).collect();
        let mut found = Vec::new();
        let mut at = declared;
        while let Some(above) = at.checked_sub(1) {
            let Some(written) = lines.get(above).copied() else {
                break;
            };
            if written.starts_with(DOC_SLASHES) {
                at = above;
            } else if let Some(comment) = written.strip_prefix("//") {
                if starts_a_mark(comment.trim()) {
                    found.push((above, comment.trim().to_owned()));
                }
                at = above;
            } else if written.ends_with("*/") {
                let opens = (0..=above)
                    .rev()
                    .find(|each| lines.get(*each).is_some_and(|line| line.contains("/*")));
                let Some(opens) = opens else {
                    break;
                };
                let text = lines.get(opens).copied().unwrap_or_default();
                let inside = text.split_once("/*").map_or("", |(_, rest)| rest);
                let inside = inside.trim_start_matches('*').trim();
                if starts_a_mark(inside) {
                    found.push((opens, inside.trim_end_matches("*/").trim().to_owned()));
                }
                at = opens;
            } else {
                break;
            }
        }
        found.reverse();
        found
    }

    fn commented_marks(&self) -> Vec<(Option<String>, Problem)> {
        let lines: Vec<&str> = self.text.lines().collect();
        let mut found = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            let line = line.trim_start();
            let Some((keyword, rest)) = line.split_once(char::is_whitespace) else {
                continue;
            };
            if !["module", "val", "temporal", "run"].contains(&keyword) {
                continue;
            }
            let name: String = rest
                .trim_start()
                .chars()
                .take_while(|each| each.is_alphanumeric() || *each == '_')
                .collect();
            if name.is_empty() {
                continue;
            }
            let (feature, owner) = if keyword == "module" {
                (format!("`module {name}`"), Some(name.clone()))
            } else {
                (format!("`{name}`"), None)
            };
            for (above, written) in self.commented_above(index) {
                let place = Place {
                    line: u32::try_from(above.saturating_add(1)).unwrap_or(1),
                    column: 1,
                };
                let below = format!("`{keyword} {name}`");
                found.push((
                    owner.clone(),
                    Problem::new(
                        self.shown,
                        place,
                        &feature,
                        &commented_mark(&written, &below),
                    ),
                ));
            }
        }
        found
    }

    fn at_module(&self, (name, doc): (&str, &str), line: usize, message: &str) -> Problem {
        let feature = format!("`module {name}`");
        let place = self.module_line(name).map_or(TOP_OF_FILE, |found| {
            let doc_lines = u32::try_from(doc.split('\n').count()).unwrap_or(0);
            Place {
                line: found
                    .saturating_sub(doc_lines)
                    .saturating_add(u32::try_from(line).unwrap_or(0))
                    .max(1),
                column: 1,
            }
        });
        Problem::new(self.shown, place, &feature, message)
    }
}

fn definition_problems(locator: &Placer<'_>, each: &Marked<'_>, doc: &Doc) -> Vec<Problem> {
    let feature = format!("`{}`", each.name);
    let mut found: Vec<Problem> = doc
        .wrong
        .iter()
        .map(|(line, message)| locator.at_definition(each, *line, (&feature, message)))
        .collect();
    if let Some(second) = doc.marks.get(1) {
        found.push(locator.at_definition(each, second.line, (&feature, &second_mark())));
    }
    let Some(mark) = doc.marks.first() else {
        return found;
    };
    let wrong = if !mark.chosen.is_empty() {
        Some(chosen_off_module(&each.name))
    } else if let [only] = mark.names.as_slice()
        && mark.kind == Kind::Holds
    {
        Some(unknown_mark(&format!("@check {only}")))
    } else if !mark.names.is_empty() {
        Some(names_off_module(&each.name))
    } else if let Some(what) = what_is(locator.places, each.id) {
        Some(not_judged(&each.name, what))
    } else if !fits(locator.places, each.id, mark.kind) {
        let qualifier = locator.places.qualifier_of(each.id).unwrap_or_default();
        Some(misplaced_mark(mark.kind, &each.name, qualifier))
    } else {
        None
    };
    found.extend(wrong.map(|message| locator.at_definition(each, mark.line, (&feature, &message))));
    found
}

fn is_judged(places: &Places, id: u64, doc: &Doc) -> Option<(Kind, Option<String>)> {
    let [mark] = doc.marks.as_slice() else {
        return None;
    };
    (doc.wrong.is_empty()
        && mark.names.is_empty()
        && mark.chosen.is_empty()
        && what_is(places, id).is_none()
        && fits(places, id, mark.kind))
    .then(|| (mark.kind, doc.says.clone()))
}

fn push_new(list: &mut Vec<String>, name: &str) {
    if !list.iter().any(|each| each == name) {
        list.push(name.to_owned());
    }
}

fn named_in_module(
    locator: &Placer<'_>,
    (main, doc_text): (&str, &str),
    mark: &Mark,
    judged: &mut Vec<Judged>,
    problems: &mut Vec<Problem>,
) {
    let places = locator.places;
    let visible = places.visible(main);
    for name in &mark.names {
        let Some(found) = visible.iter().find(|each| each.name == *name) else {
            problems.push(locator.at_module(
                (main, doc_text),
                mark.line,
                &not_seen_named(name, main),
            ));
            continue;
        };
        if let Some(what) = what_is(places, found.id) {
            problems.push(locator.at_module((main, doc_text), mark.line, &not_judged(name, what)));
            continue;
        }
        if !fits(places, found.id, mark.kind) {
            let qualifier = places.qualifier_of(found.id).unwrap_or_default();
            problems.push(locator.at_module(
                (main, doc_text),
                mark.line,
                &misplaced_mark(mark.kind, name, qualifier),
            ));
            continue;
        }
        judged.retain(|each| each.id != found.id || each.name != found.name);
        judged.push(Judged {
            name: found.name.clone(),
            id: found.id,
            kind: mark.kind,
            says: None,
        });
    }
}

fn chosen_actions(
    locator: &Placer<'_>,
    (main, doc_text, doc): (&str, &str, &Doc),
    problems: &mut Vec<Problem>,
) -> (Option<String>, Option<String>) {
    let places = locator.places;
    let visible = places.visible(main);
    let mut init: Option<String> = None;
    let mut step: Option<String> = None;
    let mut given: Vec<Role> = Vec::new();
    for mark in &doc.marks {
        for each in &mark.chosen {
            let at = |message: &str| locator.at_module((main, doc_text), mark.line, message);
            if given.contains(&each.role) {
                problems.push(at(&chosen_twice(each.role)));
                continue;
            }
            given.push(each.role);
            let name = each.name.as_str();
            let refused = if name.is_empty() {
                Some(chosen_empty(each.role))
            } else if !is_a_name(name) {
                Some(chosen_not_a_name(each.role, name))
            } else if let Some(found) = visible.iter().find(|seen| seen.name == name) {
                action_refused(places, found.id)
                    .map(|what| chosen_not_action(each.role, name, what))
            } else {
                Some(chosen_unseen(each.role, name, main))
            };
            if let Some(message) = refused {
                problems.push(at(&message));
                continue;
            }
            let slot = match each.role {
                Role::Init => &mut init,
                Role::Step => &mut step,
            };
            *slot = Some(name.to_owned());
        }
    }
    (init, step)
}

fn is_a_name(text: &str) -> bool {
    names_alone(text).is_some_and(|names| names.len() == 1)
}

fn action_refused(places: &Places, id: u64) -> Option<&'static str> {
    match (places.kind_of(id), places.qualifier_of(id)) {
        (Some("def"), Some("action")) if places.takes_parameters(id) => {
            Some("an `action` with parameters")
        }
        (Some("def"), Some("action")) => None,
        (Some("def"), Some(TEMPORAL)) => Some("a `temporal` definition"),
        (Some("def"), Some(RUN)) => Some("a `run`"),
        (Some("def"), Some("val" | "pureval")) => Some("a `val`"),
        (Some("def"), Some("def" | "puredef")) => Some("a `def`"),
        (Some("def"), Some(_)) => Some("a definition that is not an `action`"),
        _ => what_is(places, id),
    }
}

fn without_init_or_step(
    locator: &Placer<'_>,
    (main, doc_text): (&str, &str),
    plan: &Plan,
) -> Vec<Problem> {
    let places = locator.places;
    let action = places
        .own_actions(main)
        .into_iter()
        .find(|each| *each != plan.init && *each != plan.step)
        .unwrap_or("...");
    let judged: Vec<String> = plan
        .invariants
        .iter()
        .chain(&plan.temporal)
        .map(|name| format!("`{name}`"))
        .collect();
    [plan.init.as_str(), plan.step.as_str()]
        .into_iter()
        .filter(|missing| !places.sees(main, missing))
        .map(|missing| {
            locator.at_module(
                (main, doc_text),
                0,
                &no_init_or_step(main, missing, action, &judged.join(", ")),
            )
        })
        .collect()
}

fn module_doc_names(
    locator: &Placer<'_>,
    (main, doc_text, doc): (&str, &str, &Doc),
    judged: &mut Vec<Judged>,
    problems: &mut Vec<Problem>,
) {
    let mut listed: Vec<(&str, usize)> = Vec::new();
    for (index, mark) in doc.marks.iter().enumerate() {
        let mut once = mark.clone();
        once.names.clear();
        for name in &mark.names {
            if let Some((_, first)) = listed.iter().find(|(each, _)| *each == name.as_str()) {
                let message = if *first == index {
                    listed_twice(name)
                } else {
                    named_twice(name)
                };
                problems.push(locator.at_module((main, doc_text), mark.line, &message));
            } else {
                listed.push((name, index));
                once.names.push(name.clone());
            }
        }
        named_in_module(locator, (main, doc_text), &once, judged, problems);
    }
    let visible = locator.places.visible(main);
    for (line, text) in &doc.sentence {
        if let Some(names) = names_alone(text)
            && names
                .iter()
                .all(|name| visible.iter().any(|each| each.name == *name))
        {
            problems.push(locator.at_module((main, doc_text), *line, &names_unended(&names)));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Whole,
    OwnStart,
}

struct Grouped {
    doc: Doc,
    name: Option<String>,
    group: Group,
}

fn grouped(main: &str, doc: &Doc) -> Vec<Grouped> {
    let mut runs: Vec<(Option<String>, Vec<Mark>)> = Vec::new();
    for mark in &doc.marks {
        if !mark.chosen.is_empty() {
            let chosen: Vec<String> = mark
                .chosen
                .iter()
                .map(|each| format!("{} = {}", each.role.word(), each.name))
                .collect();
            runs.push((Some(format!("{main} ({})", chosen.join(", "))), Vec::new()));
        } else if runs.is_empty() {
            runs.push((None, Vec::new()));
        }
        if let Some((_, marks)) = runs.last_mut() {
            marks.push(mark.clone());
        }
    }
    if runs.len() < 2 {
        return vec![Grouped {
            doc: doc.clone(),
            name: None,
            group: Group::Whole,
        }];
    }
    runs.into_iter()
        .map(|(name, marks)| Grouped {
            group: if name.is_some() {
                Group::OwnStart
            } else {
                Group::Whole
            },
            name,
            doc: Doc {
                marks,
                ..doc.clone()
            },
        })
        .collect()
}

fn plan_of(
    locator: &Placer<'_>,
    (main, doc_text, doc): (&str, &str, &Doc),
    group: Group,
    seen: &mut BTreeSet<Spot>,
) -> Result<Plan, Vec<Problem>> {
    let places = locator.places;
    let mut problems = Vec::new();
    let mut judged: Vec<Judged> = Vec::new();
    let mut ids: Vec<(u64, String)> = Vec::new();
    let mut faulty = false;
    let mut visible = places.visible(main);
    visible.sort_by_key(|each| each.id);
    let names_its_own =
        group == Group::OwnStart && doc.marks.iter().any(|mark| !mark.names.is_empty());
    if names_its_own {
        visible.clear();
    }
    for each in visible {
        let Some(doc) = places.doc_of(each.id).map(read_doc) else {
            continue;
        };
        let Some((kind, says)) = is_judged(places, each.id, &doc) else {
            faulty |= doc.is_marked();
            continue;
        };
        seen.extend(spot_key(places.spot_of(each.id)));
        if ids
            .iter()
            .any(|(id, name)| *id == each.id && *name == each.name)
        {
            continue;
        }
        ids.push((each.id, each.name.clone()));
        judged.push(Judged {
            name: each.name,
            id: each.id,
            kind,
            says,
        });
    }
    module_doc_names(locator, (main, doc_text, doc), &mut judged, &mut problems);
    for each in &judged {
        seen.extend(spot_key(places.spot_of(each.id)));
    }
    let (init, step) = chosen_actions(locator, (main, doc_text, doc), &mut problems);
    let mut plan = Plan {
        main: main.to_owned(),
        init: init.unwrap_or_else(|| INIT.to_owned()),
        step: step.unwrap_or_else(|| STEP.to_owned()),
        ..Plan::default()
    };
    let mut marked_runs: Vec<String> = Vec::new();
    for each in &judged {
        let qualifier = places.qualifier_of(each.id).unwrap_or_default();
        if qualifier == RUN {
            push_new(&mut marked_runs, &each.name);
        } else if qualifier == TEMPORAL {
            push_new(&mut plan.temporal, &each.name);
        } else {
            push_new(&mut plan.invariants, &each.name);
        }
        if each.kind != Kind::Holds {
            push_new(&mut plan.expected, &each.name);
        }
        if each.kind == Kind::Reachable {
            push_new(&mut plan.reachable, &each.name);
        }
        if let Some(says) = &each.says {
            plan.said.push((each.name.clone(), says.clone()));
        }
    }
    plan.runs = if group == Group::OwnStart {
        if marked_runs.is_empty() {
            Runs::None
        } else {
            Runs::Named(marked_runs)
        }
    } else if !marked_runs.is_empty() {
        Runs::TestsAnd(marked_runs)
    } else if places.sees_a_test(main) {
        Runs::Tests
    } else {
        Runs::None
    };
    let searches = !plan.invariants.is_empty() || !plan.temporal.is_empty();
    if searches {
        problems.extend(without_init_or_step(locator, (main, doc_text), &plan));
    } else if plan.runs == Runs::None && problems.is_empty() {
        if faulty {
            return Err(problems);
        }
        if places.deeper_test(main).is_some() {
            plan.runs = Runs::Named(Vec::new());
        } else {
            problems.push(locator.at_module((main, doc_text), 0, &nothing_to_judge(main)));
        }
    }
    if problems.is_empty() {
        Ok(plan)
    } else {
        Err(problems)
    }
}

fn hands_over_unspaced(doc: &Doc) -> bool {
    doc.sentence.iter().any(|(_, text)| {
        text.strip_prefix(UNSPACED_MARK)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
    })
}

fn plan_each_group(
    locator: &Placer<'_>,
    (main, text, doc): (&str, &str, &Doc),
    planned: &mut Planned,
    problems: &mut Vec<Problem>,
) {
    for Grouped { doc, name, group } in grouped(main, doc) {
        let plan = plan_of(locator, (main, text, &doc), group, &mut planned.seen);
        if !problems.is_empty() {
            continue;
        }
        match plan {
            Ok(plan) => views::push_labelled(locator, Plan { name, ..plan }, planned, problems),
            Err(found) => problems.extend(found),
        }
    }
}

pub(crate) fn planned(places: &Places, real_file: &Path, shown: &str) -> Planned {
    let locator = Placer {
        places,
        real: real_file,
        shown,
        text: quint_text(real_file).unwrap_or_default(),
    };
    let mut planned = Planned::default();
    views::view_definitions(&locator, &mut planned);
    planned.problems.extend(locator.commented_marks());
    for each in places.marks_in(real_file) {
        let doc = read_doc(each.doc);
        if !doc.is_marked() {
            if hands_over_unspaced(&doc)
                && let Some((file, line, _)) = each.spot
                && real(Path::new(file)) == real(real_file)
            {
                let feature = format!("`{}`", each.name);
                planned.problems.extend(
                    locator
                        .unspaced_above(line.saturating_add(1), &feature)
                        .into_iter()
                        .map(|problem| (None, problem)),
                );
            }
            continue;
        }
        let problems = definition_problems(&locator, &each, &doc);
        if problems.is_empty() {
            if let Some(spot) = spot_key(each.spot) {
                let feature = format!("`{}`", each.name);
                let mark_line = doc.marks.first().map_or(0, |mark| mark.line);
                planned.marked.push((
                    spot,
                    locator.at_definition(&each, mark_line, (&feature, &not_seen(&each.name))),
                ));
            }
        } else {
            planned
                .problems
                .extend(problems.into_iter().map(|problem| (None, problem)));
        }
    }
    let mut modules = places.modules_in(real_file);
    modules.sort_by_key(|module| locator.module_line(module.name).unwrap_or(u32::MAX));
    for module in modules {
        let Some(text) = module.doc else {
            continue;
        };
        let doc = read_doc(text);
        planned.module_marked |= doc.is_marked();
        let at = |line: usize, message: &str| locator.at_module((module.name, text), line, message);
        let mut problems: Vec<Problem> = doc
            .wrong
            .iter()
            .map(|(line, message)| at(*line, message))
            .collect();
        problems.extend(views::module_views(&locator, (module.name, text), &doc));
        if doc.marks.is_empty() {
            if doc.wrong.is_empty()
                && hands_over_unspaced(&doc)
                && let Some(line) = locator.module_line(module.name)
            {
                let feature = format!("`module {}`", module.name);
                planned.problems.extend(
                    locator
                        .unspaced_above(line, &feature)
                        .into_iter()
                        .map(|problem| (Some(module.name.to_owned()), problem)),
                );
            }
            planned
                .problems
                .extend(problems.into_iter().map(|problem| (None, problem)));
            continue;
        }
        problems.extend(
            doc.marks
                .iter()
                .filter(|mark| mark.kind != Kind::Holds && mark.names.is_empty())
                .map(|mark| at(mark.line, &module_mark_alone())),
        );
        if module.constants {
            problems.push(at(0, &constant_unset(module.name)));
        }
        plan_each_group(
            &locator,
            (module.name, text, &doc),
            &mut planned,
            &mut problems,
        );
        views::seen_if_refused(&locator, (module.name, &problems), &mut planned.viewing);
        planned.problems.extend(
            problems
                .into_iter()
                .map(|problem| (Some(module.name.to_owned()), problem)),
        );
    }
    planned
}
