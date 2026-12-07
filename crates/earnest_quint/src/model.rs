use crate::Runs as Chosen;
use crate::code;
use crate::json::{Compiled, Declaration, Definition, Entry, Expression as Quint, Module};
use crate::names::Short;
use crate::notation::notation;
use crate::reach::variables_reached;
use crate::reader::{
    MOST_ACTIONS, Path, Pieces, Read, Reader, Refusal, all_of, refusal, too_many_actions,
};
use crate::runs::{Variables, scripts};
use crate::scan::refused;
use crate::starts::{Asserts, start_states};
use crate::temporal::{Step, temporal};
use crate::view::{self, Views};
use earnest_ir::{
    Action, Code, End, Eventually, Expression, FairStep, Field, Input, Model, Pick, Rule, Runs,
    Script, View, eval,
};
use earnest_value::{Domain, Symbols, Value};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

const INIT: &str = "q::init";
const STEP: &str = "q::step";
const INVARIANTS: &str = "q::inv";
const PROPERTIES: &str = "q::temporalProps";
const WRITTEN_INVARIANT: &str = "invariant";
const NOT_BOOLEAN: [&str; 22] = [
    "iadd",
    "isub",
    "imul",
    "idiv",
    "imod",
    "ipow",
    "iuminus",
    "Set",
    "List",
    "Map",
    "Rec",
    "Tup",
    "to",
    "range",
    "size",
    "length",
    "keys",
    "map",
    "filter",
    "union",
    "intersect",
    "exclude",
];
const STOPS_ANYWHERE: &str = "stops_anywhere";
const STOPS_ANYWHERE_SAYS: &str =
    "A run may stop in any state, as in Quint's TLC runs, which do not check deadlock";
const DECLARED_ON: u32 = 1;

struct Variable<'a> {
    id: u64,
    name: &'a str,
    domain: Domain,
}

pub(crate) fn assigned(path: &Path, fields: &[String], within: &str) -> Read<Vec<Expression>> {
    let mut values: Vec<Option<Expression>> = vec![None; fields.len()];
    for (position, expression) in &path.assigns {
        let name = fields.get(*position).map_or("", String::as_str);
        match values.get_mut(*position) {
            Some(Some(_)) => {
                return Err(refusal(
                    &format!("`{name}'`"),
                    &format!("one path through `{within}` assigns this variable twice"),
                )
                .within(within));
            }
            Some(slot) => *slot = Some(expression.clone()),
            None => {}
        }
    }
    values
        .into_iter()
        .zip(fields)
        .map(|(value, name)| {
            value.ok_or_else(|| {
                refusal(
                    &format!("`{name}`"),
                    &format!(
                        "a path through `{within}` leaves this variable unassigned, which Quint's \
                         TLC runs stop on"
                    ),
                )
                .within(within)
            })
        })
        .collect()
}

fn named<'a>(definitions: &HashMap<u64, &'a Definition>, name: &str) -> Option<&'a Definition> {
    definitions
        .values()
        .find(|definition| definition.name == name)
        .copied()
}

fn unsearched(name: &str) -> Vec<Refusal> {
    let shown = name.strip_prefix("q::").unwrap_or(name);
    vec![refusal(
        &format!("`{shown}`"),
        &format!(
            "the check lists invariants or temporal properties, which are checked on the states \
             that `init` and `step` reach, and the module has no `{shown}`: name the module's \
             `init` and `step` in the check, or list only `runs`"
        ),
    )]
}

fn missing(name: &str) -> Vec<Refusal> {
    vec![refusal(
        &format!("`{name}`"),
        "the compiled module has no such definition: compile it with `quint compile --target json`",
    )]
}

pub(crate) fn ids(paths: &[Path], fallback: &str) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    paths
        .iter()
        .map(|path| {
            let mut name = path.name.clone().unwrap_or_else(|| fallback.to_owned());
            for tag in &path.branch {
                name.push(' ');
                name.push_str(tag);
            }
            let count = seen.entry(name.clone()).or_insert(0);
            *count += 1;
            if *count == 1 {
                name
            } else {
                format!("{name}#{count}")
            }
        })
        .collect()
}

pub(crate) fn picks(
    script: Option<usize>,
    position: usize,
    path: &Path,
) -> impl Iterator<Item = Pick> + '_ {
    path.choices
        .iter()
        .enumerate()
        .filter_map(move |(input, choice)| {
            Some(Pick {
                script,
                action: position,
                input,
                from: code(choice.from.clone()?),
            })
        })
}

pub(crate) fn action(id: String, path: &Path, fields: &[String], slots: usize) -> Read<Action> {
    let mut unready = unready(id, path, fields, slots)?;
    let codes = Code::together(std::mem::take(&mut unready.expressions));
    Ok(unready.ready(codes))
}

fn actions_across<'p>(
    each: impl IntoIterator<Item = (String, &'p Path)>,
    fields: &[String],
    slots: usize,
    refused: &mut Vec<Refusal>,
) -> Vec<Action> {
    let mut unready: Vec<Unready> = each
        .into_iter()
        .filter_map(|(id, path)| kept(unready(id, path, fields, slots), refused))
        .collect();
    let groups = unready
        .iter_mut()
        .map(|action| {
            let inputs = action.inputs.iter().map(|input| input.slot).collect();
            (std::mem::take(&mut action.expressions), inputs)
        })
        .collect();
    unready
        .into_iter()
        .zip(Code::across(groups))
        .map(|(action, codes)| action.ready(codes))
        .collect()
}

struct Unready {
    id: String,
    expressions: Vec<Expression>,
    changed: Vec<bool>,
    inputs: Vec<Input>,
    slots: usize,
}

fn unready(id: String, path: &Path, fields: &[String], slots: usize) -> Read<Unready> {
    let updates = assigned(path, fields, &id)?;
    let changed: Vec<bool> = updates
        .iter()
        .enumerate()
        .map(|(position, update)| *update != Expression::Field(position))
        .collect();
    let guard = all_of(path.guards.clone());
    let expressions = std::iter::once(guard)
        .chain(
            updates
                .into_iter()
                .zip(&changed)
                .filter(|(_, changes)| **changes)
                .map(|(update, _)| update),
        )
        .collect();
    let slots = path
        .choices
        .iter()
        .map(|choice| choice.slot.saturating_add(1))
        .max()
        .unwrap_or(0)
        .max(slots);
    Ok(Unready {
        id,
        expressions,
        changed,
        inputs: path
            .choices
            .iter()
            .map(|choice| Input {
                name: choice.name.clone(),
                slot: choice.slot,
                domain: choice.domain.clone(),
                values: choice.values.clone(),
            })
            .collect(),
        slots,
    })
}

impl Unready {
    fn ready(self, codes: Vec<Code>) -> Action {
        let mut prepared = codes.into_iter().map(Code::of_any_size);
        let guard = prepared
            .next()
            .unwrap_or_else(|| code(Expression::Const(Value::Bool(true))));
        Action {
            label: self.id.clone(),
            id: self.id,
            line: DECLARED_ON,
            inputs: self.inputs,
            guard,
            updates: self
                .changed
                .into_iter()
                .map(|changes| if changes { prepared.next() } else { None })
                .collect(),
            slots: self.slots,
        }
    }
}

fn kept<T>(read: Read<T>, refused: &mut Vec<Refusal>) -> Option<T> {
    read.map_err(|refusal| refused.push(refusal)).ok()
}

fn gives_no_boolean(expression: &Quint) -> bool {
    match expression {
        Quint::Int { .. } | Quint::Str { .. } | Quint::Lambda { .. } => true,
        Quint::App { opcode, .. } => NOT_BOOLEAN.contains(&opcode.as_str()),
        Quint::Let { expression, .. } => gives_no_boolean(expression),
        Quint::Bool { .. } | Quint::Name { .. } => false,
    }
}

fn invariant_name(conjunct: &Quint, position: usize) -> String {
    match conjunct {
        Quint::Name { name, .. } => name.clone(),
        _ => format!("{WRITTEN_INVARIANT} {}", position.saturating_add(1)),
    }
}

fn conjuncts_of<'a>(definitions: &HashMap<u64, &'a Definition>, name: &str) -> &'a [Quint] {
    match named(definitions, name).map(|definition| &definition.expression) {
        Some(Quint::App {
            opcode, arguments, ..
        }) if opcode == "and" => arguments,
        Some(other) => std::slice::from_ref(other),
        None => &[],
    }
}

fn properties_listed(definitions: &HashMap<u64, &Definition>) -> Vec<String> {
    let invariants = conjuncts_of(definitions, INVARIANTS)
        .iter()
        .enumerate()
        .map(|(position, conjunct)| invariant_name(conjunct, position));
    let temporal =
        conjuncts_of(definitions, PROPERTIES)
            .iter()
            .filter_map(|conjunct| match conjunct {
                Quint::Name { name, .. } => Some(name.clone()),
                _ => None,
            });
    invariants.chain(temporal).collect()
}

fn rules<'a>(
    reader: &mut Reader<'a>,
    definitions: &HashMap<u64, &'a Definition>,
    refused: &mut Vec<Refusal>,
) -> Vec<Rule> {
    let conjuncts = conjuncts_of(definitions, INVARIANTS);
    let mut rules = Vec::with_capacity(conjuncts.len());
    for (position, conjunct) in conjuncts.iter().enumerate() {
        if reader.left.has_invariant(position) {
            continue;
        }
        INVARIANTS.clone_into(&mut reader.within);
        let name = invariant_name(conjunct, position);
        if !matches!(conjunct, Quint::Name { .. }) && gives_no_boolean(conjunct) {
            kept(
                reader.refuse::<()>(
                    "an invariant",
                    "an invariant that gives a value that is not a boolean, which Quint's \
                     TLC runs refuse",
                ),
                refused,
            );
            reader.unread.invariants.push((position, name));
            continue;
        }
        let Some(holds) = kept(reader.pure(conjunct), refused) else {
            reader.unread.invariants.push((position, name));
            continue;
        };
        let slots = reader.slots;
        rules.push(Rule {
            id: name.clone(),
            says: format!("Quint invariant `{name}`"),
            line: DECLARED_ON,
            text: name,
            holds: code(holds),
            slots,
        });
    }
    rules
}

fn aliases<'a>(reader: &Reader<'a>, root: &'a Definition) -> Vec<u64> {
    let mut chain = vec![root.id];
    let mut definition = root;
    while let Quint::Name { name, .. } = &definition.expression
        && let Some(found) = reader.top(name)
        && !chain.contains(&found.id)
    {
        chain.push(found.id);
        definition = found;
    }
    chain
}

fn unfolded<'a>(reader: &mut Reader<'a>, root: &'a Definition) -> Read<Vec<Path>> {
    let chain = aliases(reader, root);
    reader.unnamed.extend(chain);
    reader.within.clone_from(&root.name);
    reader.paths(&root.expression)
}

fn variables(declarations: &[Declaration]) -> Vec<Variable<'_>> {
    declarations
        .iter()
        .filter_map(|declaration| match declaration {
            Declaration::Var {
                id,
                name,
                type_annotation,
            } => Some(Variable {
                id: *id,
                name,
                domain: if type_annotation.kind == "bool" {
                    Domain::Bool
                } else {
                    Domain::Any
                },
            }),
            _ => None,
        })
        .collect()
}

type Parts = (
    Vec<Vec<Value>>,
    Vec<Action>,
    Vec<Rule>,
    (Vec<Eventually>, Vec<FairStep>),
    Vec<Pick>,
);

fn stepped<'a>(
    reader: &mut Reader<'a>,
    step: &'a Definition,
    refused: &mut Vec<Refusal>,
) -> (Vec<Path>, Vec<String>) {
    let chain = aliases(reader, step);
    reader.unnamed.extend(chain);
    reader.within.clone_from(&step.name);
    let mut stepping = Vec::new();
    let mut unread = Vec::new();
    for (written, read) in reader.alternatives(step) {
        match read {
            Ok(paths) => stepping.extend(paths),
            Err(refusal) => {
                refused.push(refusal);
                if let Quint::Name { name, .. } = written {
                    unread.push(name.clone());
                }
            }
        }
    }
    if stepping.len() > MOST_ACTIONS {
        refused.push(too_many_actions());
    }
    (stepping, unread)
}

fn parts<'a>(
    reader: &mut Reader<'a>,
    table: &'a HashMap<String, Entry>,
    definitions: &HashMap<u64, &'a Definition>,
    (init, step): (&'a Definition, &'a Definition),
    names: &[String],
) -> Result<Parts, Vec<Refusal>> {
    let mut refused = Vec::new();
    let rules = rules(reader, definitions, &mut refused);
    let searched_from = refused.len();
    reader.in_init = true;
    let starting = kept(unfolded(reader, init), &mut refused);
    reader.in_init = false;
    let starts = starting.and_then(|starting| {
        kept(
            start_states((&starting, "`init`"), names, reader.slots, Asserts::Refuse)
                .map(Option::unwrap_or_default),
            &mut refused,
        )
    });
    let (stepping, unread) = stepped(reader, step, &mut refused);
    let fallback = match &step.expression {
        Quint::Name { name, .. } => name.clone(),
        _ => step.name.clone(),
    };
    let actions = actions_across(
        ids(&stepping, &fallback).into_iter().zip(&stepping),
        names,
        reader.slots,
        &mut refused,
    );
    if refused.len() > searched_from {
        reader.unread.search = true;
    }
    let mut parts: HashMap<String, Vec<usize>> = HashMap::new();
    for (position, path) in stepping.iter().enumerate() {
        if let Some(name) = &path.name {
            parts.entry(name.clone()).or_default().push(position);
        }
    }
    for name in unread {
        parts.entry(name).or_default();
    }
    let step = Step {
        definitions: aliases(reader, step),
        parts: &parts,
        fields: names,
        paths: &stepping,
        starts: starts.as_deref().unwrap_or_default(),
    };
    let mut rules = rules;
    let read =
        temporal(reader, table, definitions, &step).map_err(|mut found| refused.append(&mut found));
    let (Some(starts), Ok(read), true) = (starts, read, refused.is_empty()) else {
        return Err(refused);
    };
    rules.extend(read.rules);
    let picks = stepping
        .iter()
        .enumerate()
        .flat_map(|(position, path)| picks(None, position, path))
        .collect();
    Ok((
        starts,
        actions,
        rules,
        (read.eventually, read.fair_steps),
        picks,
    ))
}

fn both<A, B>(
    first: Result<A, Vec<Refusal>>,
    second: Result<B, Vec<Refusal>>,
    definitions: &HashMap<u64, &Definition>,
) -> Result<(A, B), Vec<Refusal>> {
    match (first, second) {
        (Ok(first), Ok(second)) => Ok((first, second)),
        (first, second) => {
            let refused = first
                .err()
                .into_iter()
                .chain(second.err())
                .flatten()
                .collect();
            Err(listed(refused, definitions))
        }
    }
}

fn listed(mut refused: Vec<Refusal>, definitions: &HashMap<u64, &Definition>) -> Vec<Refusal> {
    let mut seen = HashSet::new();
    refused.retain(|each| {
        let within = each.id.is_none().then(|| each.within.clone());
        seen.insert((each.feature.clone(), each.id, within))
    });
    refused.sort_by_key(|each| {
        each.id
            .or_else(|| {
                let within = each.within.as_deref()?;
                named(definitions, within).map(|definition| definition.id)
            })
            .unwrap_or(u64::MAX)
    });
    refused
}

fn imported_runs(table: &HashMap<String, Entry>, main: &str) -> Vec<String> {
    let flattened = format!("{main}::");
    let mut found: Vec<String> = table
        .values()
        .filter(|entry| entry.kind == "def" && entry.qualifier.as_deref() == Some("run"))
        .filter_map(|entry| entry.name.as_deref())
        .filter_map(|name| name.strip_prefix(&flattened))
        .filter_map(|rest| rest.rsplit_once("::").map(|(_, last)| last.to_owned()))
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

fn written_twice(declarations: &[Declaration], main: &str) -> Option<Refusal> {
    let variables: Vec<(u64, &str)> = declarations
        .iter()
        .filter_map(|declaration| match declaration {
            Declaration::Var { id, name, .. } => Some((*id, name.as_str())),
            _ => None,
        })
        .collect();
    variables.iter().enumerate().find_map(|(at, (id, first))| {
        let (_, second) = variables
            .iter()
            .skip(at.saturating_add(1))
            .find(|(other, _)| other == id)?;
        Some(refusal(
            &format!("`{first}`"),
            &format!(
                "compiling `{main}` as Quint writes this variable twice under one id, as \
                 `{first}` and `{second}`, so the compiled module is not one Quint means: Quint's \
                 own TLC run (`quint verify --backend tlc`) stops on it too, while `quint test` \
                 plays the module. Quint compiles it so when another module of the file brings \
                 in a module this one imports another way, under a name (`import Spec as S` \
                 beside `import Spec.*`) or through an `export`: put the modules that bring it \
                 in differently in separate files"
            ),
        ))
    })
}

fn definitions_of(declarations: &[Declaration]) -> HashMap<u64, &Definition> {
    declarations
        .iter()
        .filter_map(|declaration| match declaration {
            Declaration::Definition(definition) => Some((definition.id, definition)),
            _ => None,
        })
        .collect()
}

fn runs_declared(declarations: &[Declaration]) -> Vec<&str> {
    declarations
        .iter()
        .filter_map(|declaration| match declaration {
            Declaration::Definition(definition) if definition.qualifier == "run" => {
                Some(definition.name.as_str())
            }
            _ => None,
        })
        .collect()
}

fn shorten(
    actions: &mut [Action],
    rules: &mut [Rule],
    eventually: &mut [Eventually],
    scripts: &mut [Script],
    (runs, not_judged): (&[&str], &[String]),
) -> Vec<String> {
    let played = scripts.iter().flat_map(|script| &script.actions);
    let short_actions = Short::of_ids(actions.iter().chain(played).map(|each| each.id.as_str()));
    for action in actions.iter_mut() {
        short_actions.rename_action(action);
    }
    for action in scripts.iter_mut().flat_map(|script| &mut script.actions) {
        short_actions.rename_action(action);
    }
    let short_rules = Short::of_ids(
        rules
            .iter()
            .map(|each| each.id.as_str())
            .chain(eventually.iter().map(|each| each.id.as_str()))
            .chain(scripts.iter().map(|each| each.id.as_str()))
            .chain(runs.iter().copied())
            .chain(not_judged.iter().map(String::as_str)),
    );
    for rule in rules {
        short_rules.rename_rule(rule);
    }
    for rule in eventually {
        short_rules.rename_eventually(rule);
    }
    for script in scripts {
        short_rules.rename_script(script);
    }
    not_judged.iter().map(|name| short_rules.id(name)).collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wanted {
    Search,
    Runs,
}

pub(crate) struct ReadInPart {
    pub(crate) model: Model,
    pub(crate) not_judged: Vec<String>,
    pub(crate) refused: Vec<Refusal>,
    pub(crate) out_of_time: bool,
}

fn not_judged(compiled: &Compiled, left: &Pieces) -> Vec<String> {
    let listed = if left.search {
        main_module(compiled).map_or_else(
            |_| Vec::new(),
            |module| properties_listed(&definitions_of(&module.declarations)),
        )
    } else {
        left.invariants
            .iter()
            .map(|(_, name)| name.clone())
            .chain(left.temporal.iter().cloned())
            .collect()
    };
    let mut names: Vec<String> = Vec::new();
    for name in listed.into_iter().chain(left.runs.iter().cloned()) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

pub(crate) fn model(
    path: &str,
    compiled: &Compiled,
    runs: &Chosen,
    (wanted, views): (Wanted, &Views),
    deadline: Option<Instant>,
) -> Result<ReadInPart, Vec<Refusal>> {
    let mut left = Pieces::default();
    let mut refused: Vec<Refusal> = Vec::new();
    let symbols = loop {
        let mut unread = Pieces::default();
        let searched = if left.search { Wanted::Runs } else { wanted };
        let more = match built(
            path,
            compiled,
            (Symbols::default(), Domains::Declared),
            (runs, searched, views),
            (&left, &mut unread, deadline),
        ) {
            Ok((met, _)) => break met.symbols,
            Err(more) => more,
        };
        refused.extend(more);
        let grows = unread.only_some() && (left.is_empty() || unread.adds_only_runs_to(&left));
        if !grows {
            return Err(once_each(refused));
        }
        left.merge(unread);
    };
    let refused = once_each(refused);
    let wanted = if left.search { Wanted::Runs } else { wanted };
    let symbols = symbols.alphabetical().written_in(notation(compiled));
    let mut again = Pieces::default();
    let (mut read, not_judged) = match built(
        path,
        compiled,
        (symbols, Domains::Inferred),
        (runs, wanted, views),
        (&left, &mut again, deadline),
    ) {
        Ok(read) => read,
        Err(more) => return Err(once_each(refused.into_iter().chain(more).collect())),
    };
    read.symbols = std::mem::take(&mut read.symbols).written_in(notation(compiled));
    Ok(ReadInPart {
        model: read,
        not_judged,
        refused,
        out_of_time: again.out_of_time,
    })
}

fn once_each(mut refused: Vec<Refusal>) -> Vec<Refusal> {
    let mut seen = HashSet::new();
    refused.retain(|each| {
        let within = each.id.is_none().then(|| each.within.clone());
        seen.insert((each.feature.clone(), each.id, within))
    });
    refused
}

type Layout<'a> = (Vec<(u64, String, Domain)>, Vec<(Variable<'a>, String)>);

fn layout<'a>(
    compiled: &Compiled,
    definitions: &HashMap<u64, &'a Definition>,
    declarations: &'a [Declaration],
    wanted: Wanted,
) -> Layout<'a> {
    let every_variable = variables(declarations);
    let short_fields = Short::of(every_variable.iter().map(|each| each.name));
    let checked: Vec<&Quint> = [INIT, STEP, INVARIANTS, PROPERTIES]
        .iter()
        .filter(|_| wanted == Wanted::Search)
        .filter_map(|name| named(definitions, name))
        .map(|definition| &definition.expression)
        .collect();
    let reached = variables_reached(&compiled.table, definitions, &checked);
    let every = every_variable
        .iter()
        .map(|each| (each.id, short_fields.name(each.name), each.domain.clone()))
        .collect();
    let searched = every_variable
        .into_iter()
        .filter(|each| reached.contains(&each.id))
        .map(|each| {
            let name = short_fields.name(each.name);
            (each, name)
        })
        .collect();
    (every, searched)
}

type Searched<'a> = Option<(&'a Definition, &'a Definition)>;

fn search_of<'a>(
    definitions: &HashMap<u64, &'a Definition>,
    (runs, wanted): (&Chosen, Wanted),
) -> Result<Searched<'a>, Vec<Refusal>> {
    match (named(definitions, INIT), named(definitions, STEP)) {
        _ if wanted == Wanted::Runs => Ok(None),
        (Some(init), Some(step)) => Ok(Some((init, step))),
        (init, _) => {
            let absent = if init.is_none() { INIT } else { STEP };
            if named(definitions, INVARIANTS).is_some() || named(definitions, PROPERTIES).is_some()
            {
                return Err(unsearched(absent));
            }
            if matches!(runs, Chosen::None) {
                return Err(missing(absent));
            }
            Ok(None)
        }
    }
}

fn assumed<'a>(reader: &mut Reader<'a>, declarations: &'a [Declaration]) -> Read<()> {
    for declaration in declarations {
        let Declaration::Assume { name, assumption } = declaration else {
            continue;
        };
        name.clone_into(&mut reader.within);
        let code = reader.pure(assumption)?;
        let short = name.rsplit("::").next().unwrap_or(name);
        let feature = format!("`assume {short}`");
        let mut frame = crate::frame(&[], reader.slots);
        match eval(&code, &mut frame) {
            Ok(Value::Bool(true)) => {}
            Ok(_) => {
                return Err(refusal(
                    &feature,
                    &format!(
                        "the assumption `{short}` is false, so no state is checked. Quint's TLC run \
                         (`quint verify --backend tlc`) stops on a false assumption of the \
                         module it checks; `quint test` and `quint run` do not check it. Make \
                         it true, in a setup by giving the constants other values"
                    ),
                )
                .within(name));
            }
            Err(fault) => {
                return Err(refusal(
                    &feature,
                    &format!(
                        "the assumption `{short}` has no value: {}",
                        fault.describe()
                    ),
                )
                .within(name));
            }
        }
    }
    Ok(())
}

type Labels<'a> = (Option<&'a Definition>, Option<&'a Definition>);

fn view_definitions<'a>(
    definitions: &HashMap<u64, &'a Definition>,
    views: &Views,
) -> Result<Labels<'a>, Vec<Refusal>> {
    let find = |name: Option<&String>| match name {
        None => Ok(None),
        Some(name) => view::found(definitions, Some(name))
            .map(Some)
            .ok_or_else(|| missing(name)),
    };
    let state = find(views.state.as_ref());
    let group = find(views.group.as_ref());
    match (state, group) {
        (Ok(state), Ok(group)) => Ok((state, group)),
        (state, group) => Err(state
            .err()
            .into_iter()
            .chain(group.err())
            .flatten()
            .collect()),
    }
}

fn unheld<'a>(
    reader: &Reader<'a>,
    (compiled, definitions): (&'a Compiled, &HashMap<u64, &'a Definition>),
    (state, group): Labels<'a>,
    (declarations, searched): (&'a [Declaration], &[u64]),
) -> Result<(), Vec<Refusal>> {
    let names: HashMap<u64, &str> = variables(declarations)
        .into_iter()
        .map(|each| (each.id, each.name))
        .collect();
    let labels: Vec<&Definition> = state.into_iter().chain(group).collect();
    let refused = view::unheld_variables(
        reader,
        (&compiled.table, definitions),
        &labels,
        (searched, &names),
    );
    if refused.is_empty() {
        Ok(())
    } else {
        Err(refused)
    }
}

fn labels<'a>(reader: &mut Reader<'a>, (state, group): Labels<'a>) -> Result<View, Vec<Refusal>> {
    let state = state
        .map(|definition| view::label(reader, definition))
        .transpose();
    let group = group
        .map(|definition| view::label(reader, definition))
        .transpose();
    match (state, group) {
        (Ok(state), Ok(group)) => Ok(View {
            state,
            group,
            ..View::default()
        }),
        (state, group) => Err(state.err().into_iter().chain(group.err()).collect()),
    }
}

fn main_module(compiled: &Compiled) -> Result<&Module, Vec<Refusal>> {
    if !compiled.errors.is_empty() {
        return Err(vec![refusal(
            "the compiled module",
            "Quint reported errors when it compiled the module",
        )]);
    }
    let Some(module) = compiled
        .modules
        .iter()
        .find(|module| module.name == compiled.main)
    else {
        return Err(missing(&compiled.main));
    };
    let mut refusals = refused(&module.declarations);
    refusals.extend(written_twice(&module.declarations, &compiled.main));
    if refusals.is_empty() {
        Ok(module)
    } else {
        Err(refusals)
    }
}

fn build_fields(
    (variables, domains): (Vec<(Variable<'_>, String)>, Domains),
    starts: &[Vec<Value>],
    actions: &[Action],
    picks: &[Pick],
    scripts: &mut [Script],
    symbols: &mut Symbols,
) -> Vec<Field> {
    let initial_domains: Vec<Domain> = variables
        .iter()
        .map(|(variable, _)| variable.domain.clone())
        .collect();
    let inferred = match domains {
        Domains::Inferred => crate::domains::infer(&initial_domains, starts, actions, picks),
        Domains::Declared => crate::domains::Inferred::unchanged(&initial_domains),
    };
    let tightened = inferred.domains != initial_domains;
    let fields: Vec<Field> = variables
        .into_iter()
        .zip(inferred.domains.into_iter().zip(inferred.guesses))
        .enumerate()
        .map(|(position, ((_, name), (domain, guess)))| {
            let mut values: Vec<Value> = starts
                .iter()
                .filter_map(|state| state.get(position).cloned())
                .collect();
            values.sort();
            values.dedup();
            Field {
                symbol: symbols.intern(&name),
                name,
                domain,
                starts: values,
                guess,
            }
        })
        .collect();
    if tightened {
        for script in scripts {
            if script.fields.is_empty() {
                script.fields = fields
                    .iter()
                    .zip(&initial_domains)
                    .map(|(field, domain)| Field {
                        domain: domain.clone(),
                        guess: None,
                        ..field.clone()
                    })
                    .collect();
            }
        }
    }
    fields
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Domains {
    Declared,
    Inferred,
}

fn built(
    path: &str,
    compiled: &Compiled,
    (symbols, domains): (Symbols, Domains),
    (runs, wanted, views): (&Chosen, Wanted, &Views),
    (left, unread, deadline): (&Pieces, &mut Pieces, Option<Instant>),
) -> Result<(Model, Vec<String>), Vec<Refusal>> {
    let module = main_module(compiled)?;
    let definitions = definitions_of(&module.declarations);
    let (every, variables) = layout(compiled, &definitions, &module.declarations, wanted);
    let searched: Vec<u64> = variables.iter().map(|(each, _)| each.id).collect();
    let names: Vec<String> = variables.iter().map(|(_, name)| name.clone()).collect();
    let positions = searched
        .iter()
        .enumerate()
        .map(|(position, id)| (*id, position))
        .collect();
    let search = search_of(&definitions, (runs, wanted))?;
    let mut reader = Reader::new(compiled, definitions.clone(), positions, symbols);
    reader.deadline = deadline;
    left.clone_into(&mut reader.left);
    assumed(&mut reader, &module.declarations).map_err(|refusal| vec![refusal])?;
    let labelled = view_definitions(&definitions, views)?;
    unheld(
        &reader,
        (compiled, &definitions),
        labelled,
        (&module.declarations, &searched),
    )?;
    let read = match search {
        Some(search) => parts(&mut reader, &compiled.table, &definitions, search, &names),
        None => Ok(Default::default()),
    };
    let imported = imported_runs(&compiled.table, &compiled.main);
    let played = scripts(
        &mut reader,
        (&module.declarations, &imported),
        (search.map(|(init, _)| init), runs),
        &Variables {
            every: &every,
            searched: &searched,
        },
    );
    let found = both(read, played, &definitions);
    *unread = std::mem::take(&mut reader.unread);
    let (
        (starts, mut actions, mut rules, (mut eventually, fair_steps), picks),
        (mut scripts, script_picks),
    ) = found?;
    let picks: Vec<Pick> = picks.into_iter().chain(script_picks).collect();
    let not_judged = shorten(
        &mut actions,
        &mut rules,
        &mut eventually,
        &mut scripts,
        (
            &runs_declared(&module.declarations),
            &not_judged(compiled, left),
        ),
    );
    let view = labels(&mut reader, labelled)?;
    let mut symbols = std::mem::take(&mut reader.symbols);
    let fields = build_fields(
        (variables, domains),
        &starts,
        &actions,
        &picks,
        &mut scripts,
        &mut symbols,
    );
    Ok((
        Model {
            name: compiled.main.clone(),
            file: path.to_owned(),
            line: DECLARED_ON,
            symbols,
            fields,
            actions,
            rules,
            ends: vec![End {
                id: STOPS_ANYWHERE.to_owned(),
                says: STOPS_ANYWHERE_SAYS.to_owned(),
                when: code(Expression::Const(Value::Bool(true))),
                slots: 0,
            }],
            view,
            runs: Runs {
                starts: Some(starts),
                eventually,
                scripts,
                picks,
                fair_steps,
                ..Runs::default()
            },
        },
        not_judged,
    ))
}
