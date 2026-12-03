use crate::view_marks::{UNSPACED_VIEW, is_view_line};

const MARK: &str = "@check";
const BROKEN: &str = "broken";
const REACHABLE: &str = "reachable";
const UNSPACED: &str = "check";
const INIT: &str = "init";
pub(crate) const DOC_SLASHES: &str = "///";
const MARK_WORDS: [&str; 2] = [UNSPACED, UNSPACED_VIEW];
const SKIPPED_AFTER_SLASHES: [char; 4] = [' ', '\t', '/', '@'];
const STEP: &str = "step";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Holds,
    Broken,
    Reachable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Init,
    Step,
}

impl Role {
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Init => INIT,
            Self::Step => STEP,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chosen {
    pub(crate) role: Role,
    pub(crate) name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    pub(crate) kind: Kind,
    pub(crate) names: Vec<String>,
    pub(crate) chosen: Vec<Chosen>,
    pub(crate) line: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Doc {
    pub(crate) marks: Vec<Mark>,
    pub(crate) says: Option<String>,
    pub(crate) wrong: Vec<(usize, String)>,
    pub(crate) sentence: Vec<(usize, String)>,
}

impl Doc {
    pub(crate) fn is_marked(&self) -> bool {
        !self.marks.is_empty() || !self.wrong.is_empty()
    }
}

fn is_a_name(text: &str) -> bool {
    !text.is_empty()
        && text.split("::").all(|segment| {
            segment
                .chars()
                .next()
                .is_some_and(|first| first.is_alphabetic() || first == '_')
                && segment
                    .chars()
                    .all(|each| each.is_alphanumeric() || each == '_')
        })
}

fn chosen_in(item: &str) -> Option<Chosen> {
    let (role, name) = item.split_once('=')?;
    let role = match role.trim() {
        INIT => Role::Init,
        STEP => Role::Step,
        _ => return None,
    };
    Some(Chosen {
        role,
        name: name.trim().to_owned(),
    })
}

type Listed = (Kind, Vec<String>, Vec<Chosen>);

fn words_after(rest: &str) -> Option<Listed> {
    let rest = rest.trim();
    let word = |kind: &str| {
        rest.strip_prefix(kind).filter(|after| {
            after.is_empty() || after.starts_with(|each: char| each.is_whitespace() || each == ',')
        })
    };
    let (kind, listed) = if let Some(after) = word(BROKEN) {
        (Kind::Broken, after)
    } else if let Some(after) = word(REACHABLE) {
        (Kind::Reachable, after)
    } else {
        (Kind::Holds, rest)
    };
    let listed = listed.trim().strip_prefix(',').unwrap_or(listed).trim();
    if listed.is_empty() {
        return Some((kind, Vec::new(), Vec::new()));
    }
    let mut names = Vec::new();
    let mut chosen = Vec::new();
    for item in listed.split(',').map(str::trim) {
        if item.contains('=') {
            chosen.push(chosen_in(item)?);
        } else if is_a_name(item) && item != BROKEN && item != REACHABLE {
            names.push(item.to_owned());
        } else {
            return None;
        }
    }
    Some((kind, names, chosen))
}

fn is_unspaced(line: &str) -> bool {
    let Some(rest) = line.strip_prefix(UNSPACED) else {
        return false;
    };
    rest.is_empty()
        || rest == format!(" {BROKEN}")
        || rest == format!(" {REACHABLE}")
        || rest.starts_with(&format!(" {BROKEN} "))
        || rest.starts_with(&format!(" {REACHABLE} "))
        || (rest.contains(',') && words_after(rest).is_some())
}

pub(crate) fn starts_a_mark(text: &str) -> bool {
    let word = text
        .split(|each: char| each.is_whitespace() || each == ',')
        .next();
    word.is_some_and(|word| word.eq_ignore_ascii_case(MARK))
}

fn is_miscased(line: &str) -> bool {
    starts_a_mark(line) && !line.starts_with(MARK)
}

fn miscased_mark(written: &str) -> String {
    let word = written.split(char::is_whitespace).next().unwrap_or(written);
    format!(
        "the doc comment holds `{word}`, but a mark is written `{MARK}`, in lower case: it is read \
         as a sentence and nothing is checked"
    )
}

pub(crate) fn commented_mark(written: &str, below: &str) -> String {
    format!(
        "the comment holds `{written}`, but a mark is a doc comment, `/// {MARK}`, and a plain \
         comment above {below} is not read: nothing is checked. A mark is removed by deleting it, \
         not by commenting it out"
    )
}

pub(crate) fn may_hold_a_mark(text: &str) -> bool {
    let starts_a_word = |rest: &str| {
        MARK_WORDS.iter().any(|word| {
            rest.get(..word.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(word))
        })
    };
    let after_at = text
        .match_indices('@')
        .any(|(at, _)| text.get(at.saturating_add(1)..).is_some_and(starts_a_word));
    if after_at {
        return true;
    }
    let mut skipped_to = 0;
    for (at, _) in text.match_indices(DOC_SLASHES) {
        let from = at.saturating_add(DOC_SLASHES.len());
        let after = text.get(from..).unwrap_or_default();
        let one_dropped = after
            .char_indices()
            .nth(1)
            .and_then(|(next, _)| after.get(next..))
            .unwrap_or_default();
        if starts_a_word(one_dropped.trim_start()) {
            return true;
        }
        if from > skipped_to {
            let rest = after.trim_start_matches(SKIPPED_AFTER_SLASHES);
            skipped_to = text.len().saturating_sub(rest.len());
            if starts_a_word(rest) {
                return true;
            }
        }
    }
    false
}

pub(crate) fn read_doc(doc: &str) -> Doc {
    let mut read = Doc::default();
    let mut lines = doc.lines().map(str::trim).enumerate();
    while let Some((line, trimmed)) = lines.next() {
        if let Some(rest) = trimmed.strip_prefix(MARK) {
            let spaced = rest.is_empty()
                || rest.starts_with(|each: char| each.is_whitespace() || each == ',');
            let mut written = rest.trim_end().to_owned();
            let mut went_on: Option<&str> = None;
            while written.ends_with(',') {
                match lines.next() {
                    Some((_, next)) if !next.is_empty() => {
                        went_on.get_or_insert(next);
                        written.push(' ');
                        written.push_str(next);
                    }
                    _ => break,
                }
            }
            if let Some((kind, names, chosen)) = words_after(&written).filter(|_| spaced) {
                read.marks.push(Mark {
                    kind,
                    names,
                    chosen,
                    line,
                });
            } else {
                let on_its_line = rest.trim_end().strip_suffix(',').unwrap_or(rest);
                let without_comma = written.strip_suffix(',');
                let message = match went_on {
                    _ if spaced
                        && without_comma.is_some_and(|names| words_after(names).is_some()) =>
                    {
                        comma_ends_the_doc(&format!("{MARK}{written}"))
                    }
                    Some(next) if spaced && words_after(on_its_line).is_some() => {
                        list_goes_on(trimmed, next)
                    }
                    _ => unknown_mark(trimmed),
                };
                read.wrong.push((line, message));
            }
        } else if is_miscased(trimmed) {
            read.wrong.push((line, miscased_mark(trimmed)));
        } else if is_unspaced(trimmed) {
            read.wrong.push((line, unspaced_mark(trimmed)));
        } else if !trimmed.is_empty() && !is_view_line(trimmed) {
            read.sentence.push((line, trimmed.to_owned()));
        }
    }
    read.says = (!read.sentence.is_empty()).then(|| {
        read.sentence
            .iter()
            .map(|(_, text)| text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    });
    read
}

/// The names a doc line is made of, when it is a comma list of names and nothing else.
pub(crate) fn names_alone(text: &str) -> Option<Vec<&str>> {
    let names: Vec<&str> = text.split(',').map(str::trim).collect();
    names.iter().all(|name| is_a_name(name)).then_some(names)
}

pub(crate) fn names_unended(names: &[&str]) -> String {
    let listed: Vec<String> = names.iter().map(|name| format!("`{name}`")).collect();
    format!(
        "this line of the doc comment is made of names the module sees, {}, and the line above \
         does not end with a comma, so it is read as the check's sentence and none of them is \
         judged: end the line of the mark with a comma, `{MARK} a,`, so the list goes on here",
        listed.join(", ")
    )
}

fn list_goes_on(written: &str, next: &str) -> String {
    format!(
        "the mark `{written}` ends with a comma, so its list of names goes on over the next doc \
         line, and `{next}` is not a list of names: take the comma away to end the list there, or \
         write the rest of the names on the next line"
    )
}

fn comma_ends_the_doc(written: &str) -> String {
    format!(
        "the mark `{written}` ends with a comma, which makes its list of names go on, and no \
         names follow it: take the comma away to end the list, or write the next name on the \
         next doc line"
    )
}

pub(crate) fn not_a_boolean(name: &str, kind: Kind) -> String {
    let written = match kind {
        Kind::Holds => MARK.to_owned(),
        Kind::Broken => format!("{MARK} {BROKEN}"),
        Kind::Reachable => format!("{MARK} {REACHABLE}"),
    };
    format!(
        "the definition `{name}` is marked `{written}` and does not give a boolean in this \
         state: a mark judges a value that is true or false, so mark a `val` of that kind"
    )
}

pub(crate) fn listed_twice(name: &str) -> String {
    format!(
        "the doc comment lists `{name}` twice in one mark: a name is judged once in a check, so \
         write it once"
    )
}

pub(crate) fn named_twice(name: &str) -> String {
    format!(
        "the doc comment names `{name}` under two marks: a name is judged one way in a check, so \
         keep it after one of `{MARK}`, `{MARK} {BROKEN}` and `{MARK} {REACHABLE}`"
    )
}

pub(crate) fn unspaced_source(written: &str) -> String {
    unspaced_mark(written)
}

fn unspaced_mark(written: &str) -> String {
    format!(
        "the doc comment holds `{written}`, which is how Quint hands over `///@{written}`: a \
         mark needs a space after the three slashes, `/// @{written}`, or it is read as a \
         sentence and nothing is checked"
    )
}

pub(crate) fn second_mark() -> String {
    format!(
        "the doc comment holds a second mark: a definition takes one, `{MARK}`, `{MARK} {BROKEN}` \
         or `{MARK} {REACHABLE}`"
    )
}

pub(crate) fn names_off_module(name: &str) -> String {
    format!(
        "the mark names definitions, which only the doc comment of a check's module does: write \
         `{MARK}` alone above `{name}`, or move the names to the module's doc comment"
    )
}

pub(crate) fn not_judged(name: &str, what: &str) -> String {
    format!(
        "`{name}` is {what}, which no check judges, so the mark would be ignored: mark a `val`, a \
         `temporal` definition or a `run` with no parameters"
    )
}

pub(crate) fn not_seen_named(name: &str, module: &str) -> String {
    format!(
        "the doc comment of `{module}` names `{name}`, which the module does not see: name a \
         definition or a run of `{module}`, or of a module it imports, as `{module}` writes it"
    )
}

pub(crate) fn no_init_or_step(module: &str, missing: &str, action: &str, judged: &str) -> String {
    format!(
        "the check `{module}` judges {judged}, so it searches, and it sees no `{missing}`: name \
         the action to search with in the module's mark, `/// {MARK} {missing} = {action}`, as \
         Quint's `--{missing}` takes it, or write `action {missing} = {action}` in `{module}`, so \
         that they are judged"
    )
}

fn chosen_as(role: Role, name: &str) -> String {
    format!("`{} = {name}`", role.word())
}

pub(crate) fn chosen_unseen(role: Role, name: &str, module: &str) -> String {
    format!(
        "the mark of `{module}` chooses {}, and `{module}` does not see `{name}`: name an \
         `action` of `{module}`, or of a module it imports, as `{module}` writes it, such as \
         `{} = C::{}` under `import Spec(...) as C`",
        chosen_as(role, name),
        role.word(),
        role.word()
    )
}

pub(crate) fn chosen_not_action(role: Role, name: &str, what: &str) -> String {
    format!(
        "the mark chooses {}, and `{name}` is {what}: `{} =` names an `action` with no \
         parameters that the module sees, as Quint's `--{}` takes it",
        chosen_as(role, name),
        role.word(),
        role.word()
    )
}

pub(crate) fn chosen_twice(role: Role) -> String {
    format!(
        "the doc comment chooses `{} =` twice: a check starts from one `init` and steps with one \
         `step`, so write `{} = name` once",
        role.word(),
        role.word()
    )
}

pub(crate) fn chosen_empty(role: Role) -> String {
    format!(
        "the mark holds `{} =` with no name after it: write the action the check {} with, as \
         `/// {MARK} {} = name`, or take `{} =` away to use the module's own `{}`",
        role.word(),
        match role {
            Role::Init => "starts",
            Role::Step => "steps",
        },
        role.word(),
        role.word(),
        role.word()
    )
}

pub(crate) fn chosen_not_a_name(role: Role, written: &str) -> String {
    format!(
        "the mark chooses `{} = {written}`, and `{written}` is not a name: a mark names an \
         action and holds no expression, so declare `action chosen = {written}` in the module \
         and write `{} = chosen`",
        role.word(),
        role.word()
    )
}

pub(crate) fn chosen_off_module(name: &str) -> String {
    format!(
        "the mark on `{name}` chooses an `init` or a `step`, which only the mark of a check's \
         module does: move `init = ...` and `step = ...` to the doc comment of the module, as \
         `/// {MARK} init = name, step = name` above `module Name {{`"
    )
}

pub(crate) fn unknown_mark(written: &str) -> String {
    format!(
        "the doc comment holds `{written}`, which is not a mark the checker knows: the \
         marks are `{MARK}` (the property holds), `{MARK} {BROKEN}` (it must have a \
         counterexample) and `{MARK} {REACHABLE}` (a state where it is true must be reached), \
         and a module's mark may choose its start and its step, `{MARK} init = name, step = \
         name`"
    )
}

pub(crate) fn misplaced_mark(kind: Kind, name: &str, qualifier: &str) -> String {
    let marks = match kind {
        Kind::Reachable => format!("`{MARK} {REACHABLE}` marks a `val`"),
        Kind::Holds => {
            format!("`{MARK}` marks a module, a `val`, a `temporal` definition or a `run`")
        }
        Kind::Broken => {
            format!("`{MARK} {BROKEN}` marks a `val`, a `temporal` definition or a `run`")
        }
    };
    format!("{marks}, and `{name}` is declared with `{qualifier}`")
}

pub(crate) fn module_mark_alone() -> String {
    format!(
        "a module is made a check by `{MARK}`, alone or with names: `{MARK} {BROKEN}` and \
         `{MARK} {REACHABLE}` on a module need the names of what they judge, as `{MARK} {BROKEN} \
         neverFull`"
    )
}

pub(crate) fn constant_unset(module: &str) -> String {
    format!(
        "the module `{module}` is marked `{MARK}`, and it leaves a constant unset, so there is \
         nothing to search: mark a module that sets it instead, as `module Small {{ import \
         {module}(N = 3).* }}`"
    )
}

fn nothing_because(module: &str, why: &str) -> String {
    format!(
        "the module `{module}` is marked `{MARK}`, and {why}: mark a `val`, a `temporal` \
         definition or a `run` it sees, or name a run so that it ends in `Test`"
    )
}

pub(crate) const PLAYS_NO_RUN: &str = "it plays no run";

pub(crate) fn plays_no_run(module: &str, imported: &str, run: &str) -> String {
    format!(
        "{PLAYS_NO_RUN}, as `quint test --main {module}` plays none: `{module}` imports \
         `{imported}`, which sees `{run}` through an import of its own, and Quint plays only the \
         runs of the modules `{module}` imports; put the `/// {MARK}` mark on `{imported}` to \
         play `{run}`"
    )
}

pub(crate) fn nothing_to_judge(module: &str) -> String {
    nothing_because(module, "it sees no marked property and no run to play")
}

pub(crate) fn not_seen(name: &str) -> String {
    format!(
        "`{name}` is marked, and no check sees it, so it is never judged: mark with `/// {MARK}` \
         the module that should judge it, one that sees `{name}` or imports its module"
    )
}

pub(crate) fn how_to_mark() -> String {
    format!(
        "a module is checked when its doc comment holds the mark `/// {MARK}`: write it on the \
         line above `module Name {{`, and mark each property it judges the same way, on the line \
         above its `val` or `temporal` definition, or name the properties after the module's \
         mark, `/// {MARK} inRange, alwaysInRange`. A module that sees `init` and `step`, or \
         names its own in the mark, `/// {MARK} init = name, step = name`, searches; every run \
         it sees whose name ends in `Test` is played"
    )
}

#[cfg(test)]
mod tests {
    use super::{Chosen, Kind, Mark, Role, may_hold_a_mark, read_doc};
    use crate::view_marks::is_view_line;

    #[test]
    fn every_doc_line_earnest_reads_as_a_mark_or_a_mark_written_wrong_passes_the_text_filter() {
        for line in [
            "@check",
            "@check inv",
            "@check broken inv",
            "@CHECK inv",
            "@Check, inv",
            "@checkinv",
            "@ check inv",
            "check inv",
            "Check inv",
            "check: inv",
            "checks inv",
            "@chek inv",
            "@view state",
            "@view group",
            "@VIEW state",
            "view state",
            "@viewstate",
            "@ view",
            "@check(inv)",
            "  @check   inv",
            "@check\tinv",
            "@check broken",
            "chekc inv",
        ] {
            let doc = read_doc(line);
            let read_as_a_mark = doc.is_marked() || is_view_line(line.trim());
            for written in [
                format!("///{line}"),
                format!("/// {line}"),
                format!("///\t{line}"),
            ] {
                assert!(
                    !read_as_a_mark || may_hold_a_mark(&written),
                    "`{written}` is read as a mark, and the text filter skips it"
                );
            }
        }
    }

    #[test]
    fn a_file_may_hold_a_mark_when_any_line_earnest_reads_as_one_is_there() {
        for text in [
            "/// @check\nmodule A {}",
            "module A {\n  /// @check broken\n  val x = true\n}",
            "// @check\nmodule A {}",
            "/* @Check */\nmodule A {}",
            "///@check\nmodule A {}",
            "/// check\nmodule A {}",
            "///  check broken\nmodule A {}",
            "//// check\nmodule A {}",
            "///xcheck\nmodule A {}",
            "/// @CHECK\nmodule A {}",
            "  /// @view state\n  val v = 1",
            "///@view\nval v = 1",
            "// @View group\nval v = 1",
            "val x = 1 /// check a, b",
        ] {
            assert!(may_hold_a_mark(text), "{text}");
        }
    }

    #[test]
    fn a_long_run_of_slashes_and_spaces_is_read_once() {
        let slashes = "/".repeat(400_000);
        let docs = "/// ".repeat(100_000);
        assert!(!may_hold_a_mark(&slashes));
        assert!(!may_hold_a_mark(&docs));
        assert!(may_hold_a_mark(&format!("{slashes}check")));
        assert!(may_hold_a_mark(&format!("{docs}view")));
    }

    #[test]
    fn a_file_with_no_mark_and_no_line_like_one_holds_none() {
        for text in [
            "module A {\n  val checkout = 1\n  /// The view of the cart.\n  val view = 2\n}",
            "// a helper, checked by B\nmodule A {}",
            "/// Reads the list. Then check it.\nmodule A {}",
            "module A { val mail = \"a@b.c\" }",
            "",
        ] {
            assert!(!may_hold_a_mark(text), "{text}");
        }
    }

    fn marks(doc: &str) -> (Vec<Mark>, Option<String>, Vec<usize>) {
        let read = read_doc(doc);
        let wrong = read.wrong.iter().map(|(line, _)| *line).collect();
        (read.marks, read.says, wrong)
    }

    fn mark(kind: Kind, names: &[&str], line: usize) -> Mark {
        Mark {
            kind,
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            chosen: Vec::new(),
            line,
        }
    }

    #[test]
    fn a_mark_is_any_line_of_the_doc_and_the_other_lines_are_its_sentence() {
        assert_eq!(
            marks("@check\nThe balance never goes below zero."),
            (
                vec![mark(Kind::Holds, &[], 0)],
                Some("The balance never goes below zero.".to_owned()),
                vec![]
            )
        );
        assert_eq!(
            marks("It wraps\n@check broken\naround."),
            (
                vec![mark(Kind::Broken, &[], 1)],
                Some("It wraps around.".to_owned()),
                vec![]
            )
        );
        assert_eq!(
            marks(" @check  reachable "),
            (vec![mark(Kind::Reachable, &[], 0)], None, vec![])
        );
        assert_eq!(
            marks("The lamp.\n\n@check levelOk, C::darkWhenOff\n@check broken neverFull"),
            (
                vec![
                    mark(Kind::Holds, &["levelOk", "C::darkWhenOff"], 2),
                    mark(Kind::Broken, &["neverFull"], 3)
                ],
                Some("The lamp.".to_owned()),
                vec![]
            )
        );
        assert_eq!(
            marks("@invariant"),
            (vec![], Some("@invariant".to_owned()), vec![])
        );
    }

    #[test]
    fn a_mark_in_another_case_is_wrong_at_its_line_and_is_no_mark() {
        let read = read_doc("The counter.\n@Check broken\nsee @check here");
        assert_eq!(read.marks, vec![], "no mark");
        assert_eq!(read.wrong.len(), 1, "one wrong line");
        assert_eq!(
            read.wrong.first().map(|(line, _)| *line),
            Some(1),
            "its line"
        );
        assert_eq!(
            read.sentence.len(),
            2,
            "a `@check` in the middle of a line is a sentence"
        );
    }

    #[test]
    fn a_name_list_whose_line_ends_with_a_comma_goes_on_over_the_next_line() {
        assert_eq!(
            marks("@check inRange,\n  small, tiny\nThe counter."),
            (
                vec![mark(Kind::Holds, &["inRange", "small", "tiny"], 0)],
                Some("The counter.".to_owned()),
                vec![]
            )
        );
        assert_eq!(
            read_doc("@check inRange\n  small, tiny").sentence,
            [(1, "small, tiny".to_owned())],
            "with no comma the next line is the sentence, which the planner then reports"
        );
        assert_eq!(
            marks("@check inRange,").2,
            [0],
            "a list that ends with a comma"
        );
        assert_eq!(
            marks("@check,\nok").0,
            [mark(Kind::Holds, &["ok"], 0)],
            "a bare mark with a comma goes on too"
        );
        assert_eq!(
            marks("@check broken,\nsmall").0,
            [mark(Kind::Broken, &["small"], 0)]
        );
        let (_, _, wrong) = marks("@check broken small,\nwhich the third step breaks.");
        assert_eq!(wrong, [0], "the comma sends the list on to a sentence");
    }

    #[test]
    fn a_module_s_mark_chooses_its_init_and_step_beside_the_names_it_judges() {
        let chosen = |role, name: &str| Chosen {
            role,
            name: name.to_owned(),
        };
        let read = read_doc("@check init = badInit, step = C::badStep, guarded");
        assert_eq!(
            read.marks,
            [Mark {
                chosen: vec![
                    chosen(Role::Init, "badInit"),
                    chosen(Role::Step, "C::badStep")
                ],
                ..mark(Kind::Holds, &["guarded"], 0)
            }]
        );
        assert_eq!(
            read_doc("@check broken small,\n  step=go").marks,
            [Mark {
                chosen: vec![chosen(Role::Step, "go")],
                ..mark(Kind::Broken, &["small"], 0)
            }],
            "a choice may go on over the next line, with or without spaces"
        );
        assert_eq!(
            read_doc("@check init =, init = a b").marks,
            [Mark {
                chosen: vec![chosen(Role::Init, ""), chosen(Role::Init, "a b")],
                ..mark(Kind::Holds, &[], 0)
            }],
            "an empty name, a second `init` and a name that is not one are read, for the planner \
             to refuse with what to write"
        );
        for doc in ["@check foo = bar", "@check = x"] {
            assert_eq!(marks(doc).2, [0], "{doc}");
        }
    }

    #[test]
    fn a_mark_the_checker_can_not_read_is_wrong_at_its_line() {
        for (doc, line) in [
            ("@checked", 0),
            ("first\n@check brokn x", 1),
            ("check", 0),
            ("check broken", 0),
            ("says\ncheck reachable", 1),
        ] {
            assert_eq!(marks(doc).2, [line], "{doc}");
        }
        assert_eq!(
            marks("check the balance").2,
            Vec::<usize>::new(),
            "a sentence that starts with the word check"
        );
    }
}
