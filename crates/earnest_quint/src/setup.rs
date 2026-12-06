use crate::{Runs, TESTS_END_WITH, typecheck_read};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

const SEPARATOR: &str = "::";
const WILDCARD: &str = "_";
const MOST_ALIASES: usize = 64;
const FIELD_NAMES: &str = "fieldNames";
const MOST_IMPORTS: usize = 64;
const MOST_MODULES: usize = 1024;

type Fill<T> = Option<T>;

fn text<'v>(value: &'v Value, key: &str) -> Option<&'v str> {
    value.get(key).and_then(Value::as_str)
}

fn number(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(Value::as_u64)
}

fn list<'v>(value: &'v Value, key: &str) -> &'v [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn namespaced(namespace: &str, name: &str) -> String {
    if name == WILDCARD || name.starts_with(&format!("{namespace}{SEPARATOR}")) {
        name.to_owned()
    } else {
        format!("{namespace}{SEPARATOR}{name}")
    }
}

fn ids_in(value: &Value, found: &mut HashSet<u64>) {
    match value {
        Value::Object(fields) => {
            for (key, field) in fields {
                if key == "id"
                    && let Some(id) = field.as_u64()
                {
                    found.insert(id);
                }
                ids_in(field, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| ids_in(item, found)),
        _ => {}
    }
}

fn whole(declaration: &Value) -> bool {
    matches!(
        (
            text(declaration, "defName"),
            text(declaration, "qualifiedName"),
        ),
        (Some("*"), None) | (None, _)
    )
}

fn import_alias(declaration: &Value) -> Option<&str> {
    text(declaration, "qualifiedName").or_else(|| {
        text(declaration, "defName")
            .is_none()
            .then(|| text(declaration, "protoName"))
            .flatten()
    })
}

#[derive(Default)]
struct Imported<'t> {
    definitions: Vec<(&'t Value, &'t str, String)>,
    typedefs: Vec<(&'t Value, String)>,
    modules: Vec<&'t str>,
}

fn named_alone(declaration: &Value) -> bool {
    text(declaration, "defName").is_some_and(|name| name != "*")
        && declaration.get("qualifiedName").is_none()
}

fn imported_into<'t>(
    typechecked: &'t Typechecked,
    module: &'t Value,
    prefix: &str,
    depth: usize,
    into: &mut Imported<'t>,
) -> Fill<()> {
    if depth > MOST_IMPORTS {
        return None;
    }
    let owner = text(module, "name")?;
    let mut seen_typedefs: HashSet<(u64, String)> = HashSet::new();
    for each in list(module, "declarations") {
        match text(each, "kind")? {
            "def" | "var" => into.definitions.push((each, owner, prefix.to_owned())),
            "typedef" => {
                let id = number(each, "id")?;
                for space in [prefix.to_owned(), format!("{owner}{SEPARATOR}")] {
                    if seen_typedefs.insert((id, space.clone())) {
                        into.typedefs.push((each, space));
                    }
                }
            }
            "assume" => {}
            "export" if named_alone(each) || exported_space(module, each).is_some() => {}
            "import" if whole(each) || named_alone(each) => {
                let proto = text(each, "protoName")?;
                let inner = typechecked.module(proto)?;
                if !into.modules.contains(&proto) {
                    into.modules.push(proto);
                }
                let alias = import_alias(each);
                let inner_prefix = alias.map_or_else(
                    || prefix.to_owned(),
                    |alias| format!("{prefix}{alias}{SEPARATOR}"),
                );
                let before = into.typedefs.len();
                imported_into(typechecked, inner, &inner_prefix, depth + 1, into)?;
                let alias_prefix =
                    alias.map_or_else(String::new, |alias| format!("{alias}{SEPARATOR}"));
                let owner_space = format!("{owner}{SEPARATOR}{alias_prefix}");
                let added: Vec<(&'t Value, String)> = into
                    .typedefs
                    .get(before..)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|(typedef, _)| {
                        let id = number(typedef, "id")?;
                        seen_typedefs
                            .insert((id, owner_space.clone()))
                            .then_some((*typedef, owner_space.clone()))
                    })
                    .collect();
                into.typedefs.extend(added);
            }
            _ => return None,
        }
    }
    Some(())
}

fn typed_ids(value: &Value, wanted: &mut HashSet<String>) {
    match value {
        Value::Object(fields) => {
            let kind = text(value, "kind");
            if kind == Some("var")
                && value.get("typeAnnotation").is_some()
                && let Some(id) = number(value, "id")
            {
                wanted.insert(id.to_string());
            }
            if kind == Some("app") && text(value, "opcode") == Some(FIELD_NAMES) {
                let arguments = list(value, "args")
                    .iter()
                    .filter_map(|argument| number(argument, "id"));
                wanted.extend(arguments.map(|id| id.to_string()));
            }
            fields.values().for_each(|field| typed_ids(field, wanted));
        }
        Value::Array(items) => items.iter().for_each(|item| typed_ids(item, wanted)),
        _ => {}
    }
}

/// The parts of what `quint typecheck --out` writes that [`Typechecked::of_parts`] reads, for a
/// caller that holds the output as values rather than as JSON text.
pub trait TypecheckParts {
    /// The `modules`, whole.
    fn modules(&self) -> Vec<Value>;
    /// The `table`, by key. Of an entry that is an object, only the keys in `kept` are given,
    /// and of its `importedFrom`, when that is an object, only the keys in `kept_in_import`.
    fn table(&self, kept: &[&str], kept_in_import: &[&str]) -> Map<String, Value>;
    /// The entry of `types` for `id`, when there is one.
    fn scheme(&self, id: &str) -> Option<Value>;
    /// The largest whole number under an `id` key anywhere in the output, 0 when there is none.
    fn most_id(&self) -> u64;
}

/// What `quint typecheck --out` wrote for a `.qnt` file: every module of it, unflattened.
///
/// [`Typechecked::setup`] builds from it the module `quint compile --main <setup>` would give
/// for a setup such as `module Small { import Spec(K = e).* }`, so that a file of many setups
/// costs one Quint run.
#[derive(Clone, Debug)]
pub struct Typechecked {
    modules: Vec<Value>,
    table: Map<String, Value>,
    types: Map<String, Value>,
    next: u64,
}

/// One check of a setup module: its `init`, `step`, properties and runs, as its marks give them.
#[derive(Clone, Copy, Debug)]
pub struct Setup<'c> {
    main: &'c str,
    init: &'c str,
    step: &'c str,
    invariants: &'c [String],
    temporal: &'c [String],
    runs: &'c Runs,
    labels: &'c [String],
}

impl Setup<'_> {
    fn runs_only(&self) -> bool {
        self.invariants.is_empty() && self.temporal.is_empty() && *self.runs != Runs::None
    }
}

impl<'c> Setup<'c> {
    /// The check of the module `main`, with its `init` and `step`, the invariants and temporal
    /// properties it lists, and the runs it plays.
    #[must_use]
    pub const fn new(
        main: &'c str,
        (init, step): (&'c str, &'c str),
        (invariants, temporal): (&'c [String], &'c [String]),
        runs: &'c Runs,
    ) -> Self {
        Self {
            main,
            init,
            step,
            invariants,
            temporal,
            runs,
            labels: &[],
        }
    }

    /// The same check with the chart labels it was asked for: each `value` named in `labels`, as
    /// the module sees it, ends the invariants as `name == name`, after every invariant, as
    /// `quint compile --invariant "inv,name == name"` writes it. The equality is true in every
    /// state and well typed for a value of any type, so the module keeps the label's
    /// definition and its invariants judge nothing more. [`crate::split_views`] takes it out
    /// again.
    #[must_use]
    pub const fn with_labels(self, labels: &'c [String]) -> Self {
        Self { labels, ..self }
    }
}

impl Typechecked {
    /// The id and the written form of the first declaration that keeps [`Typechecked::setup`]
    /// from building `main`: one of `main` or of a module it brings in that the setup does not
    /// take. `None` when every declaration is of a kind it takes.
    #[must_use]
    pub fn not_built(&self, main: &str) -> Option<(u64, String)> {
        let module = self.module(main)?;
        let mut imported = HashSet::new();
        list(module, "declarations")
            .iter()
            .find_map(|each| self.refused_in_main(each, &mut imported))
    }

    /// The module of the first import of `main` that keeps [`Typechecked::setup`] from building
    /// `main`, as [`Typechecked::not_built`] finds it. `None` when no import of `main` does.
    #[must_use]
    pub fn blocking_import(&self, main: &str) -> Option<&str> {
        let module = self.module(main)?;
        let mut imported = HashSet::new();
        list(module, "declarations")
            .iter()
            .find(|each| {
                let refused = self.refused_in_main(each, &mut imported).is_some();
                refused && text(each, "kind") == Some("import")
            })
            .and_then(|each| text(each, "protoName"))
    }

    fn refused_in_main<'v>(
        &'v self,
        each: &'v Value,
        imported: &mut HashSet<&'v str>,
    ) -> Option<(u64, String)> {
        match text(each, "kind")? {
            "import" if imported_by_name(self, each) => self
                .module(text(each, "protoName")?)
                .and_then(|spec| self.declaration_refused(spec, 0, Within::Import)),
            "import" if !imported.insert(text(each, "protoName")?) => written(each),
            "instance" => self
                .module(text(each, "protoName")?)
                .and_then(|spec| self.declaration_refused(spec, 0, Within::Instance)),
            "import"
                if whole(each)
                    || (named_alone(each)
                        && self.reaches_an_instance(text(each, "protoName")?)) =>
            {
                let spec = self.module(text(each, "protoName")?)?;
                let within = if reaches_an_instance(self, spec, 0) {
                    Within::Instance
                } else {
                    Within::Import
                };
                self.declaration_refused(spec, 0, within)
            }
            "def" | "var" | "typedef" | "assume" | "export" => None,
            _ => written(each),
        }
    }

    fn declaration_refused(
        &self,
        module: &Value,
        depth: usize,
        within: Within,
    ) -> Option<(u64, String)> {
        if depth > MOST_IMPORTS {
            return None;
        }
        list(module, "declarations")
            .iter()
            .find_map(|each| match text(each, "kind")? {
                "import" if whole(each) || named_alone(each) => {
                    let inner = self.module(text(each, "protoName")?)?;
                    let gathered = within == Within::Instance
                        && whole(each)
                        && reaches_an_instance(self, inner, depth);
                    let next = if gathered { within } else { within.inner() };
                    self.declaration_refused(inner, depth + 1, next)
                }
                "export" if named_alone(each) || exported_space(module, each).is_some() => None,
                "instance" if within == Within::Instance => self
                    .module(text(each, "protoName")?)
                    .and_then(|inner| self.declaration_refused(inner, depth + 1, within)),
                kind if within.takes(kind) => None,
                _ => written(each),
            })
    }

    /// Reads what `quint typecheck --out` wrote. `None` when it is not that, or when Quint
    /// reported errors.
    #[must_use]
    pub fn read(source: &str) -> Option<Self> {
        let exact = crate::json::exact(source);
        let next = typecheck_read::most_id(&exact)?.checked_add(1)?;
        let fields = typecheck_read::fields(&exact)?;
        let field = |key: &str| {
            fields
                .get(key)
                .and_then(|raw| typecheck_read::parsed::<Value>(raw.get()))
        };
        let reported = field("errors")
            .is_some_and(|errors| errors.as_array().is_some_and(|errors| !errors.is_empty()));
        if reported || field("stage").as_ref().and_then(Value::as_str) != Some("typechecking") {
            return None;
        }
        let Some(Value::Array(modules)) = field("modules") else {
            return None;
        };
        let table = typecheck_read::table_read(fields.get("table")?.get())?;
        let mut wanted = HashSet::new();
        for module in &modules {
            typed_ids(module, &mut wanted);
        }
        let types = fields.get("types").map_or_else(Map::new, |raw| {
            typecheck_read::types_read(raw.get(), &wanted)
        });
        Some(Self {
            modules,
            table,
            types,
            next,
        })
    }

    /// Reads a typecheck as [`Typechecked::read`] reads its text, from a caller that holds it
    /// as values. The caller checks first that the output holds no errors and is at the stage
    /// `typechecking`.
    #[must_use]
    pub fn of_parts(parts: &dyn TypecheckParts) -> Option<Self> {
        let next = parts.most_id().checked_add(1)?;
        let modules = parts.modules();
        let table = parts.table(
            &typecheck_read::READ_OF_AN_ENTRY,
            &typecheck_read::READ_OF_AN_IMPORT,
        );
        let mut wanted = HashSet::new();
        for module in &modules {
            typed_ids(module, &mut wanted);
        }
        let types = wanted
            .into_iter()
            .filter_map(|id| Some((id.clone(), parts.scheme(&id)?)))
            .collect();
        Some(Self {
            modules,
            table,
            types,
            next,
        })
    }

    fn only_definitions(&self, name: &str) -> bool {
        self.module(name).is_some_and(|module| {
            list(module, "declarations").iter().all(|each| {
                text(each, "kind") == Some("typedef")
                    || (text(each, "kind") == Some("def")
                        && text(each, "qualifier")
                            .is_some_and(|qualifier| qualifier.starts_with("pure")))
            })
        })
    }

    fn reaches_an_instance(&self, name: &str) -> bool {
        self.module(name)
            .is_some_and(|module| reaches_an_instance(self, module, 0))
    }

    fn module(&self, name: &str) -> Option<&Value> {
        self.modules
            .iter()
            .find(|module| text(module, "name") == Some(name))
    }

    /// The JSON `quint compile --target json` would write for `check`, with the runs of the
    /// instantiated modules that `check` plays kept, or `None` when the setup is of a shape this
    /// does not build. It builds a module made of instances (`import Spec(K = e).*` or
    /// `import Spec(K = e) as C`), `import Lib.*` of modules of definitions only, plain imports
    /// of modules that hold instances, `export C.*` of its own instances, and definitions of its
    /// own. A spec may import modules of definitions and variables, whole or one name alone, and
    /// hold instances itself, at any depth: each constant gets the expression its instance
    /// gives, read where that instance is written, so a constant passed down through several
    /// instances keeps its value where Quint `0.33.1` loses it. What a spec's instance holds is
    /// seen from outside only through `export C.*`, as Quint sees it. A check that lists only
    /// runs needs no `init` or `step`: when the module lacks either, the JSON has neither
    /// `q::init` nor `q::step`, and only [`crate::read_runs`] reads it.
    #[must_use]
    pub fn setup(&self, check: &Setup<'_>) -> Option<String> {
        self.built(check).map(|(json, _)| json)
    }

    /// As [`Typechecked::setup`], with the runs to play in place of `check.runs` when the built
    /// module holds a run whose name ends in `Test` only because a played run calls it, which
    /// `quint test --main` does not play: `None` when `check.runs` already plays the right ones.
    #[must_use]
    pub fn built(&self, check: &Setup<'_>) -> Option<(String, Option<Runs>)> {
        let copied = self.with_repeats_copied(check.main)?;
        let filler = Filler::new(copied.as_ref().unwrap_or(self), check)?;
        filler.filled(check)
    }

    fn with_repeats_copied(&self, main: &str) -> Fill<Option<Self>> {
        let mut seen: HashSet<String> = self.module(main).map_or_else(HashSet::new, |module| {
            list(module, "declarations")
                .iter()
                .filter(|each| text(each, "kind") == Some("instance"))
                .filter_map(|each| text(each, "protoName").map(str::to_owned))
                .collect()
        });
        let mut copying: Option<Copying> = None;
        let mut position = 0;
        while let Some(module) = copying
            .as_ref()
            .map_or(self, |each| &each.typechecked)
            .modules
            .get(position)
        {
            let repeats: Vec<Option<u64>> = if text(module, "name") == Some(main) {
                Vec::new()
            } else {
                list(module, "declarations")
                    .iter()
                    .filter(|each| text(each, "kind") == Some("instance"))
                    .filter_map(|each| {
                        let proto = text(each, "protoName")?;
                        let repeated = !seen.insert(proto.to_owned());
                        repeated.then(|| number(each, "id"))
                    })
                    .collect()
            };
            if !repeats.is_empty() {
                let owned = copying.get_or_insert_with(|| Copying::new(self, main));
                for instance in repeats {
                    owned.copy_instanced(position, instance?)?;
                }
                if owned.typechecked.modules.len() > MOST_MODULES {
                    return None;
                }
            }
            position += 1;
        }
        Some(copying.map(|each| each.typechecked))
    }

    fn reached_from<'t>(&'t self, main: &'t str) -> HashSet<&'t str> {
        let mut reached = HashSet::from([main]);
        let mut waiting = vec![main];
        while let Some(name) = waiting.pop() {
            let modules = self
                .modules
                .iter()
                .filter(|module| text(module, "name") == Some(name));
            for each in modules.flat_map(|module| list(module, "declarations")) {
                if let Some(proto) = text(each, "protoName")
                    && reached.insert(proto)
                {
                    waiting.push(proto);
                }
            }
        }
        reached
    }
}

struct Copying {
    typechecked: Typechecked,
    whole: Vec<bool>,
    outlined_ids: HashMap<String, Vec<u64>>,
}

impl Copying {
    fn new(typechecked: &Typechecked, main: &str) -> Self {
        let reached = typechecked.reached_from(main);
        let mut whole = Vec::with_capacity(typechecked.modules.len());
        let mut outlined_ids = HashMap::new();
        let modules = typechecked
            .modules
            .iter()
            .map(|module| {
                let name = text(module, "name");
                let kept_whole = name.is_some_and(|name| reached.contains(name));
                whole.push(kept_whole);
                if kept_whole {
                    return module.clone();
                }
                if let Some(name) = name {
                    outlined_ids.insert(name.to_owned(), sorted_ids(module));
                }
                outline(module)
            })
            .collect();
        Self {
            typechecked: Typechecked {
                modules,
                table: typechecked.table.clone(),
                types: typechecked.types.clone(),
                next: typechecked.next,
            },
            whole,
            outlined_ids,
        }
    }

    fn copy_instanced(&mut self, position: usize, instance_id: u64) -> Fill<()> {
        let held = &mut self.typechecked;
        let owner_whole = *self.whole.get(position)?;
        let instance = list(held.modules.get(position)?, "declarations")
            .iter()
            .find(|each| is_instance(each, instance_id))?;
        let proto = text(instance, "protoName")?.to_owned();
        let source = held.module(&proto)?;
        let (ids, source_whole) = match self.outlined_ids.get(&proto) {
            Some(ids) => (ids.clone(), false),
            None => (sorted_ids(source), true),
        };
        let copy_whole = owner_whole && source_whole;
        let mut copy = if copy_whole {
            source.clone()
        } else {
            outline(source)
        };
        let mut fresh = HashMap::new();
        for id in &ids {
            fresh.insert(*id, held.next);
            held.next = held.next.checked_add(1)?;
        }
        renumbered(&mut copy, &fresh);
        let name = format!("{proto}{SEPARATOR}{}", held.modules.len());
        copy["name"] = Value::String(name.clone());
        let mut added = Vec::new();
        for (key, entry) in &mut held.table {
            let used = key.parse::<u64>().ok().and_then(|id| fresh.get(&id));
            if let Some(new) = used {
                let mut moved = entry.clone();
                renumbered(&mut moved, &fresh);
                added.push((new.to_string(), moved));
            } else if entry
                .get("importedFrom")
                .and_then(|from| number(from, "id"))
                == Some(instance_id)
            {
                renumbered(entry, &fresh);
            }
        }
        held.table.extend(added);
        let types: Vec<(String, Value)> = fresh
            .iter()
            .filter_map(|(old, new)| {
                let mut scheme = held.types.get(&old.to_string())?.clone();
                renumbered(&mut scheme, &fresh);
                Some((new.to_string(), scheme))
            })
            .collect();
        held.types.extend(types);
        let instance = held
            .modules
            .get_mut(position)?
            .get_mut("declarations")?
            .as_array_mut()?
            .iter_mut()
            .find(|each| is_instance(each, instance_id))?;
        instance["protoName"] = Value::String(name.clone());
        held.modules.push(copy);
        self.whole.push(copy_whole);
        if !copy_whole {
            let renumbered_ids = ids.iter().filter_map(|id| fresh.get(id).copied());
            self.outlined_ids.insert(name, renumbered_ids.collect());
        }
        Some(())
    }
}

fn is_instance(declaration: &Value, id: u64) -> bool {
    text(declaration, "kind") == Some("instance") && number(declaration, "id") == Some(id)
}

fn sorted_ids(module: &Value) -> Vec<u64> {
    let mut ids = HashSet::new();
    ids_in(module, &mut ids);
    let mut sorted: Vec<u64> = ids.into_iter().collect();
    sorted.sort_unstable();
    sorted
}

fn outline(module: &Value) -> Value {
    let instances: Vec<Value> = list(module, "declarations")
        .iter()
        .filter(|each| text(each, "kind") == Some("instance"))
        .cloned()
        .collect();
    json!({ "name": module.get("name"), "declarations": instances })
}

fn without_ids(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .filter(|(key, _)| *key != "id")
                .map(|(key, field)| (key.clone(), without_ids(field)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_ids).collect()),
        other => other.clone(),
    }
}

fn renumbered(value: &mut Value, fresh: &HashMap<u64, u64>) {
    match value {
        Value::Object(fields) => {
            for (key, field) in fields.iter_mut() {
                if key == "id"
                    && let Some(new) = field.as_u64().and_then(|id| fresh.get(&id))
                {
                    *field = json!(new);
                } else {
                    renumbered(field, fresh);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| renumbered(item, fresh)),
        _ => {}
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Within {
    Instance,
    Import,
    ImportedBySpec,
    ImportedByImport,
}

impl Within {
    fn in_a_spec(self) -> bool {
        matches!(self, Self::Instance | Self::ImportedBySpec)
    }

    fn inner(self) -> Self {
        if self.in_a_spec() {
            Self::ImportedBySpec
        } else {
            Self::ImportedByImport
        }
    }

    fn takes(self, kind: &str) -> bool {
        let kinds: &[&str] = match self {
            Self::Instance => &["var", "def", "const", "typedef", "assume"],
            Self::Import | Self::ImportedBySpec | Self::ImportedByImport => {
                &["var", "def", "typedef", "assume"]
            }
        };
        kinds.contains(&kind)
    }
}

struct Instance<'t> {
    declared: Option<(u64, &'t str)>,
    alias: Option<&'t str>,
    namespace: String,
    visible: bool,
    declarations: HashMap<u64, &'t Value>,
    exported: HashMap<u64, String>,
    constants: HashMap<u64, Constant<'t>>,
    typedefs: HashMap<String, &'t Value>,
    fresh_ids: bool,
    prefixes: HashMap<u64, String>,
    imported: HashSet<u64>,
    imported_modules: Vec<&'t str>,
    shared: HashSet<u64>,
}

impl Instance<'_> {
    fn refreshes(&self, id: u64) -> bool {
        self.fresh_ids || self.shared.contains(&id)
    }

    fn prefix(&self, id: u64) -> &str {
        self.prefixes.get(&id).map_or("", String::as_str)
    }
}

type Target = (Option<usize>, u64, String, &'static str);

struct Filler<'t> {
    typechecked: &'t Typechecked,
    main: &'t Value,
    instances: Vec<Instance<'t>>,
    by_declaration: HashMap<u64, usize>,
    by_instance: HashMap<u64, usize>,
    own: HashMap<u64, &'t Value>,
    own_prefixes: HashMap<u64, String>,
    own_typedefs: HashMap<String, &'t Value>,
    hidden: HashSet<u64>,
    renamed: HashMap<(Option<usize>, u64), String>,
    refreshed: HashMap<(usize, u64), u64>,
    pushed: Vec<Value>,
    names: HashSet<String>,
    visiting: HashSet<(Option<usize>, u64)>,
    entries: Map<String, Value>,
    types: Map<String, Value>,
    next: u64,
}

struct PlainImport<'t> {
    definitions: Vec<&'t Value>,
    nested: Vec<(&'t Value, &'t str, String)>,
    exported: HashMap<u64, String>,
    typedefs: Vec<(&'t Value, String)>,
    modules: Vec<&'t str>,
}

fn plain_import<'t>(
    typechecked: &'t Typechecked,
    declaration: &'t Value,
    kept: &[&str],
) -> Fill<PlainImport<'t>> {
    if whole(declaration) {
        plain_module(typechecked, text(declaration, "protoName")?, kept)
    } else {
        None
    }
}

fn named_from<'t>(main: &'t Value, proto: &str) -> Vec<&'t str> {
    list(main, "declarations")
        .iter()
        .filter(|each| {
            text(each, "kind") == Some("import")
                && named_alone(each)
                && text(each, "protoName") == Some(proto)
        })
        .filter_map(|each| text(each, "defName"))
        .collect()
}

fn imported_by_name(typechecked: &Typechecked, declaration: &Value) -> bool {
    named_alone(declaration)
        && text(declaration, "protoName")
            .is_some_and(|proto| !typechecked.reaches_an_instance(proto))
}

fn exported_prefixes(module: &Value) -> Fill<Vec<(&str, String)>> {
    list(module, "declarations")
        .iter()
        .filter(|each| text(each, "kind") == Some("export") && !named_alone(each))
        .map(|each| {
            let space = exported_space(module, each)?;
            let prefix =
                import_alias(each).map_or_else(String::new, |alias| format!("{alias}{SEPARATOR}"));
            Some((space, prefix))
        })
        .collect()
}

fn plain_module<'t>(
    typechecked: &'t Typechecked,
    proto: &'t str,
    kept: &[&str],
) -> Fill<PlainImport<'t>> {
    let module = typechecked.module(proto)?;
    let exported_whole = exported_prefixes(module)?;
    let exported_alone: Vec<(&str, &str)> = list(module, "declarations")
        .iter()
        .filter(|each| text(each, "kind") == Some("export") && named_alone(each))
        .filter_map(|each| Some((text(each, "protoName")?, text(each, "defName")?)))
        .collect();
    let mut found = PlainImport {
        definitions: Vec::new(),
        nested: Vec::new(),
        exported: HashMap::new(),
        typedefs: Vec::new(),
        modules: vec![proto],
    };
    let mut inner = Imported::default();
    for each in list(module, "declarations") {
        match text(each, "kind")? {
            "typedef" => found.typedefs.push((each, String::new())),
            "assume" | "export" => {}
            "import" if whole(each) || named_alone(each) => {
                let inner_proto = text(each, "protoName")?;
                if !inner.modules.contains(&inner_proto) {
                    inner.modules.push(inner_proto);
                }
                let alias = import_alias(each);
                let prefix = alias.map_or_else(String::new, |alias| format!("{alias}{SEPARATOR}"));
                let before = inner.definitions.len();
                imported_into(
                    typechecked,
                    typechecked.module(inner_proto)?,
                    &prefix,
                    1,
                    &mut inner,
                )?;
                let space = alias.unwrap_or(inner_proto);
                let whole_export = whole(each)
                    .then(|| {
                        exported_whole
                            .iter()
                            .find(|(each_space, _)| *each_space == space)
                    })
                    .flatten();
                let brought = inner.definitions.get(before..).unwrap_or_default();
                for (definition, owner, _) in brought {
                    if *owner != inner_proto {
                        continue;
                    }
                    let id = number(definition, "id")?;
                    let name = text(definition, "name").unwrap_or_default();
                    if let Some((_, export_prefix)) = whole_export {
                        found.exported.insert(id, export_prefix.clone());
                    } else if exported_alone.contains(&(space, name)) {
                        found.exported.insert(id, String::new());
                    }
                }
            }
            kind if kept.contains(&kind) => found.definitions.push(each),
            _ => return None,
        }
    }
    found.nested = inner.definitions;
    found.typedefs.extend(inner.typedefs);
    found.modules.extend(inner.modules);
    Some(found)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Given {
    ByTheCheck,
    InTheInstance,
}

#[derive(Clone, Copy)]
struct Constant<'t> {
    declaration: &'t Value,
    expression: &'t Value,
    given: Given,
}

#[derive(Default)]
struct Gathered<'t> {
    declarations: HashMap<u64, &'t Value>,
    constants: HashMap<u64, Constant<'t>>,
    typedefs: HashMap<String, &'t Value>,
    prefixes: HashMap<u64, String>,
    hidden: HashSet<u64>,
    shown: HashSet<u64>,
    imports: Imported<'t>,
}

impl<'t> Gathered<'t> {
    fn nested_typedef(&mut self, name: String, typedef: &'t Value) {
        let differs = self
            .typedefs
            .get(&name)
            .is_some_and(|before| without_ids(before) != without_ids(typedef));
        if !differs {
            self.typedefs.insert(name, typedef);
        }
    }

    fn module_seen(&mut self, proto: &'t str) {
        if !self.imports.modules.contains(&proto) {
            self.imports.modules.push(proto);
        }
    }
}

type Declared<'t> = HashMap<&'t str, (u64, &'t Value)>;

fn exported_space<'t>(module: &'t Value, export: &'t Value) -> Fill<&'t str> {
    let space = text(export, "protoName")?;
    let brought = list(module, "declarations").iter().any(|each| {
        let kind = text(each, "kind");
        (kind == Some("instance") || (kind == Some("import") && whole(each)))
            && text(each, "qualifiedName").or_else(|| text(each, "protoName")) == Some(space)
    });
    (brought && whole(export)).then_some(space)
}

fn exported_spaces(module: &Value) -> Fill<Vec<&str>> {
    list(module, "declarations")
        .iter()
        .filter(|each| text(each, "kind") == Some("export") && !named_alone(each))
        .map(|each| exported_space(module, each))
        .collect()
}

fn reaches_an_instance(typechecked: &Typechecked, module: &Value, depth: usize) -> bool {
    depth <= MOST_IMPORTS
        && list(module, "declarations")
            .iter()
            .any(|each| match text(each, "kind") {
                Some("instance") => true,
                Some("import") if whole(each) => text(each, "protoName")
                    .and_then(|proto| typechecked.module(proto))
                    .is_some_and(|inner| reaches_an_instance(typechecked, inner, depth + 1)),
                _ => false,
            })
}

fn gathered_into<'t>(
    typechecked: &'t Typechecked,
    module: &'t Value,
    (prefix, hidden): (&str, bool),
    depth: usize,
    into: &mut Gathered<'t>,
) -> Fill<Declared<'t>> {
    if depth > MOST_IMPORTS {
        return None;
    }
    let exported = exported_spaces(module)?;
    let exported_alone: Vec<(&str, &str)> = list(module, "declarations")
        .iter()
        .filter(|each| text(each, "kind") == Some("export") && named_alone(each))
        .filter_map(|each| Some((text(each, "protoName")?, text(each, "defName")?)))
        .collect();
    let mut declared = HashMap::new();
    for each in list(module, "declarations") {
        let id = number(each, "id");
        match text(each, "kind")? {
            "var" | "def" => {
                let id = id?;
                if into.declarations.insert(id, each).is_some() {
                    return None;
                }
                if !prefix.is_empty() {
                    into.prefixes.insert(id, prefix.to_owned());
                }
                if hidden {
                    into.hidden.insert(id);
                }
            }
            "const" => {
                declared.insert(text(each, "name")?, (id?, each));
            }
            "typedef" if depth == 0 => {
                into.typedefs.insert(text(each, "name")?.to_owned(), each);
            }
            "typedef" => {
                let name = text(each, "name")?;
                into.nested_typedef(name.to_owned(), each);
                into.nested_typedef(format!("{prefix}{name}"), each);
            }
            "assume" | "export" => {}
            "import" if whole(each) || named_alone(each) => {
                let proto = text(each, "protoName")?;
                into.module_seen(proto);
                let alias = import_alias(each);
                let inner = alias.map_or_else(
                    || prefix.to_owned(),
                    |alias| format!("{prefix}{alias}{SEPARATOR}"),
                );
                let imported = typechecked.module(proto)?;
                if whole(each) && reaches_an_instance(typechecked, imported, depth) {
                    let shown = !hidden && exported.contains(&alias.unwrap_or(proto));
                    let constants =
                        gathered_into(typechecked, imported, (&inner, !shown), depth + 1, into)?;
                    if !constants.is_empty() {
                        return None;
                    }
                    continue;
                }
                let before = into.imports.definitions.len();
                imported_into(
                    typechecked,
                    typechecked.module(proto)?,
                    &inner,
                    1,
                    &mut into.imports,
                )?;
                let space = alias.unwrap_or(proto);
                let whole_shown = whole(each) && exported.contains(&space);
                let brought = into.imports.definitions.get(before..).unwrap_or_default();
                for (definition, _, _) in brought.iter().filter(|_| !hidden) {
                    let name = text(definition, "name");
                    if whole_shown || exported_alone.contains(&(space, name.unwrap_or_default())) {
                        into.shown.insert(number(definition, "id")?);
                    }
                }
            }
            "instance" => {
                let proto = text(each, "protoName")?;
                let space = text(each, "qualifiedName").unwrap_or(proto);
                into.module_seen(proto);
                let inner = format!(
                    "{prefix}{}{SEPARATOR}{space}{SEPARATOR}",
                    text(module, "name")?
                );
                let shown = !hidden && exported.contains(&space);
                let constants = gathered_into(
                    typechecked,
                    typechecked.module(proto)?,
                    (&inner, !shown),
                    depth + 1,
                    into,
                )?;
                let given = given_constants(each, &constants, Given::InTheInstance, into)?;
                for id in given {
                    into.prefixes.insert(id, inner.clone());
                }
            }
            _ => return None,
        }
    }
    Some(declared)
}

fn given_constants<'t>(
    declaration: &'t Value,
    declared: &Declared<'t>,
    given: Given,
    into: &mut Gathered<'t>,
) -> Fill<Vec<u64>> {
    let mut ids = Vec::new();
    for pair in list(declaration, "overrides") {
        let [parameter, expression] = pair.as_array()?.as_slice() else {
            return None;
        };
        let (id, constant) = declared.get(text(parameter, "name")?)?;
        let constant = Constant {
            declaration: constant,
            expression,
            given,
        };
        if into.constants.insert(*id, constant).is_some() {
            return None;
        }
        ids.push(*id);
    }
    (ids.len() == declared.len()).then_some(ids)
}

fn built_instance<'t>(
    gathered: Gathered<'t>,
    main_name: &str,
    (declared, proto, alias): (Option<u64>, &'t str, Option<&'t str>),
) -> Fill<Instance<'t>> {
    let Gathered {
        mut declarations,
        constants,
        mut typedefs,
        mut prefixes,
        hidden,
        shown,
        imports,
    } = gathered;
    let mut imported = HashSet::new();
    for (each, _, prefix) in imports.definitions {
        let id = number(each, "id")?;
        if declarations.contains_key(&id) && !imported.contains(&id) {
            return None;
        }
        match prefixes.get(&id) {
            Some(before) if *before != prefix && text(each, "kind") == Some("var") => return None,
            Some(before) if before.len() <= prefix.len() => {}
            _ => {
                prefixes.insert(id, prefix);
            }
        }
        imported.insert(id);
        declarations.insert(id, each);
    }
    for (each, prefix) in imports.typedefs {
        typedefs.insert(format!("{prefix}{}", text(each, "name")?), each);
    }
    imported.retain(|id| !shown.contains(id));
    imported.extend(hidden);
    let mut names = HashSet::new();
    for (id, declaration) in declarations
        .iter()
        .map(|(id, each)| (id, *each))
        .chain(constants.iter().map(|(id, each)| (id, each.declaration)))
    {
        let prefix = prefixes.get(id).map_or("", String::as_str);
        if !names.insert(format!("{prefix}{}", text(declaration, "name")?)) {
            return None;
        }
    }
    Some(Instance {
        declared: declared.map(|id| (id, proto)),
        alias,
        namespace: format!("{main_name}{SEPARATOR}{}", alias.unwrap_or(proto)),
        visible: alias.is_none(),
        declarations,
        exported: HashMap::new(),
        constants,
        typedefs,
        fresh_ids: false,
        prefixes,
        imported,
        imported_modules: imports.modules,
        shared: HashSet::new(),
    })
}

fn instance<'t>(
    typechecked: &'t Typechecked,
    main_name: &str,
    declaration: &'t Value,
) -> Fill<Instance<'t>> {
    let alias = text(declaration, "qualifiedName");
    let proto = text(declaration, "protoName")?;
    let mut gathered = Gathered::default();
    let declared = gathered_into(
        typechecked,
        typechecked.module(proto)?,
        ("", false),
        0,
        &mut gathered,
    )?;
    given_constants(declaration, &declared, Given::ByTheCheck, &mut gathered)?;
    built_instance(
        gathered,
        main_name,
        (Some(number(declaration, "id")?), proto, alias),
    )
}

fn imported_setup<'t>(
    typechecked: &'t Typechecked,
    main_name: &str,
    declaration: &'t Value,
) -> Fill<Instance<'t>> {
    let alone = named_alone(declaration);
    if !whole(declaration) && !alone {
        return None;
    }
    let alias = import_alias(declaration);
    let proto = text(declaration, "protoName")?;
    let module = typechecked.module(proto)?;
    let mut gathered = Gathered::default();
    gathered.module_seen(proto);
    let declared = gathered_into(typechecked, module, ("", alone), 0, &mut gathered)?;
    if !declared.is_empty() {
        return None;
    }
    if alone {
        let name = text(declaration, "defName");
        let named = list(module, "declarations")
            .iter()
            .find(|each| text(each, "kind") == Some("def") && text(each, "name") == name)?;
        gathered.hidden.remove(&number(named, "id")?);
    }
    built_instance(gathered, main_name, (None, proto, alias))
}

fn insert_typedef<'t>(typedefs: &mut HashMap<String, &'t Value>, name: String, typedef: &'t Value) {
    let differs = typedefs
        .get(&name)
        .is_some_and(|before| without_ids(before) != without_ids(typedef));
    if !differs {
        typedefs.insert(name, typedef);
    }
}

fn aliased_import<'t>(
    alias: &'t str,
    found: PlainImport<'t>,
    shared: &mut Unqualified<'t>,
) -> Fill<Instance<'t>> {
    let mut typedefs = HashMap::new();
    for (each, prefix) in &found.typedefs {
        let name = format!("{prefix}{}", text(each, "name")?);
        insert_typedef(&mut typedefs, name.clone(), each);
        insert_typedef(&mut shared.typedefs, name, each);
    }
    for (definition, owner, _) in found.nested {
        let id = number(definition, "id")?;
        if let std::collections::hash_map::Entry::Vacant(entry) = shared.own.entry(id) {
            entry.insert(definition);
            shared.hidden.insert(id);
            shared.prefixes.insert(id, format!("{owner}{SEPARATOR}"));
        }
    }
    Some(Instance {
        declared: None,
        alias: Some(alias),
        namespace: alias.to_owned(),
        visible: false,
        declarations: found
            .definitions
            .into_iter()
            .map(|definition| Some((number(definition, "id")?, definition)))
            .collect::<Fill<HashMap<u64, &Value>>>()?,
        exported: found.exported,
        constants: HashMap::new(),
        typedefs,
        fresh_ids: false,
        prefixes: HashMap::new(),
        imported: HashSet::new(),
        imported_modules: Vec::new(),
        shared: HashSet::new(),
    })
}

#[derive(Default)]
struct Unqualified<'t> {
    own: HashMap<u64, &'t Value>,
    prefixes: HashMap<u64, String>,
    typedefs: HashMap<String, &'t Value>,
    hidden: HashSet<u64>,
}

impl<'t> Unqualified<'t> {
    fn has_plain_name(&self, name: &str) -> bool {
        self.own
            .iter()
            .any(|(id, each)| !self.prefixes.contains_key(id) && text(each, "name") == Some(name))
    }

    fn take(&mut self, found: PlainImport<'t>, names: Option<&[&str]>) -> Fill<()> {
        for definition in found.definitions {
            let id = number(definition, "id")?;
            self.own.insert(id, definition);
            self.prefixes.remove(&id);
            let name = text(definition, "name").unwrap_or_default();
            if names.is_some_and(|names| !names.contains(&name)) {
                self.hidden.insert(id);
            } else {
                self.hidden.remove(&id);
            }
        }
        for (definition, owner, prefix) in found.nested {
            let id = number(definition, "id")?;
            let name = text(definition, "name").unwrap_or_default();
            if let Some(export_prefix) = found.exported.get(&id)
                && names.is_none_or(|names| names.contains(&name))
            {
                self.own.insert(id, definition);
                self.hidden.remove(&id);
                if export_prefix.is_empty() {
                    self.prefixes.remove(&id);
                } else {
                    self.prefixes.insert(id, export_prefix.clone());
                }
            } else if !self.own.contains_key(&id) {
                let clashes = prefix.is_empty() && self.has_plain_name(name);
                self.own.insert(id, definition);
                self.hidden.insert(id);
                if !prefix.is_empty() {
                    self.prefixes.insert(id, prefix);
                } else if clashes {
                    self.prefixes.insert(id, format!("{owner}{SEPARATOR}"));
                }
            }
        }
        for (typedef, prefix) in found.typedefs {
            let name = format!("{prefix}{}", text(typedef, "name")?);
            insert_typedef(&mut self.typedefs, name, typedef);
        }
        Some(())
    }
}

type Indexes = (HashMap<u64, usize>, HashMap<u64, usize>);

fn indexed<'t>(
    typechecked: &'t Typechecked,
    instances: &mut [Instance<'t>],
    protos: &HashMap<&str, usize>,
    copies: &mut HashMap<&'t str, usize>,
) -> Indexes {
    for each in instances.iter() {
        for module in &each.imported_modules {
            *copies.entry(module).or_insert(0) += 1;
        }
        if let Some((_, proto)) = each.declared {
            *copies.entry(proto).or_insert(0) += 1;
        }
    }
    let mut by_declaration = HashMap::new();
    let mut by_instance = HashMap::new();
    for (position, each) in instances.iter_mut().enumerate() {
        if let Some((id, proto)) = each.declared {
            each.fresh_ids = protos.get(proto).copied().unwrap_or(0) > 1;
            by_instance.insert(id, position);
        }
        let shared_modules: Vec<&Value> = each
            .imported_modules
            .iter()
            .filter(|module| copies.get(*module).copied().unwrap_or(0) > 1)
            .filter_map(|module| typechecked.module(module))
            .collect();
        for module in shared_modules {
            ids_in(module, &mut each.shared);
        }
        if !each.fresh_ids {
            for id in each.declarations.keys().chain(each.constants.keys()) {
                if !each.imported.contains(id) && !each.shared.contains(id) {
                    by_declaration.insert(*id, position);
                }
            }
        }
    }
    (by_declaration, by_instance)
}

impl<'t> Filler<'t> {
    fn new(typechecked: &'t Typechecked, check: &Setup<'_>) -> Fill<Self> {
        let main_name = check.main;
        let main = typechecked.module(main_name)?;
        let mut instances: Vec<Instance<'t>> = Vec::new();
        let mut taken = Unqualified::default();
        let mut copies: HashMap<&str, usize> = HashMap::new();
        let mut exports = Vec::new();
        let mut protos: HashMap<&str, usize> = HashMap::new();
        for declaration in list(main, "declarations") {
            match text(declaration, "kind")? {
                "instance" => {
                    *protos.entry(text(declaration, "protoName")?).or_insert(0) += 1;
                    instances.push(instance(typechecked, main_name, declaration)?);
                }
                "import" => {
                    let proto = text(declaration, "protoName")?;
                    let by_name = imported_by_name(typechecked, declaration);
                    if by_name && protos.contains_key(proto) {
                        continue;
                    }
                    let again = protos.contains_key(proto);
                    if again && !typechecked.only_definitions(proto) {
                        return None;
                    }
                    *protos.entry(proto).or_insert(0) += 1;
                    if typechecked.reaches_an_instance(proto) {
                        instances.push(imported_setup(typechecked, main_name, declaration)?);
                        continue;
                    }
                    let kept = ["def", "var"];
                    let found = if by_name {
                        plain_module(typechecked, proto, &kept)?
                    } else {
                        plain_import(typechecked, declaration, &kept)?
                    };
                    let names = by_name.then(|| named_from(main, proto));
                    for module in &found.modules {
                        *copies.entry(module).or_insert(0) += 1;
                    }
                    match import_alias(declaration) {
                        None => taken.take(found, names.as_deref())?,
                        Some(alias) => instances.push(aliased_import(alias, found, &mut taken)?),
                    }
                }
                "export" => exports.push(declaration),
                "def" | "var" => {
                    let id = number(declaration, "id")?;
                    taken.own.insert(id, declaration);
                    taken.hidden.remove(&id);
                    taken.prefixes.remove(&id);
                }
                "typedef" => {
                    taken
                        .typedefs
                        .insert(text(declaration, "name")?.to_owned(), declaration);
                }
                "assume" => {}
                _ => return None,
            }
        }
        for export in exports {
            let alias = text(export, "protoName")?;
            let exported = instances
                .iter_mut()
                .find(|each| each.alias == Some(alias))
                .filter(|_| {
                    text(export, "defName") == Some("*") && export.get("qualifiedName").is_none()
                })?;
            exported.visible = true;
        }
        let (by_declaration, by_instance) =
            indexed(typechecked, &mut instances, &protos, &mut copies);
        Some(Self {
            typechecked,
            main,
            instances,
            by_declaration,
            by_instance,
            own: taken.own,
            own_prefixes: taken.prefixes,
            own_typedefs: taken.typedefs,
            hidden: taken.hidden,
            renamed: HashMap::new(),
            refreshed: HashMap::new(),
            pushed: Vec::new(),
            names: HashSet::new(),
            visiting: HashSet::new(),
            entries: Map::new(),
            types: Map::new(),
            next: typechecked.next,
        })
    }

    fn entry(&self, id: u64) -> Option<&'t Value> {
        self.typechecked.table.get(&id.to_string())
    }

    fn fresh(&mut self) -> u64 {
        let id = self.next;
        self.next = self.next.saturating_add(1);
        id
    }

    fn id_in(&mut self, within: Option<usize>, id: u64) -> u64 {
        let Some(position) = within.filter(|position| {
            self.instances
                .get(*position)
                .is_some_and(|each| each.refreshes(id))
        }) else {
            return id;
        };
        if let Some(found) = self.refreshed.get(&(position, id)) {
            return *found;
        }
        let new = self.fresh();
        self.refreshed.insert((position, id), new);
        new
    }

    fn push(&mut self, declaration: Value) {
        if let Some(name) = text(&declaration, "name")
            && self.names.insert(name.to_owned())
        {
            self.pushed.push(declaration);
        }
    }

    fn namespace_of(&self, within: Option<usize>) -> Option<String> {
        within
            .and_then(|position| self.instances.get(position))
            .map(|each| each.namespace.clone())
    }

    fn inlined(&self, (within, target): (Option<usize>, u64), annotation: &Value) -> Fill<Value> {
        let (typedefs, prefix) = match within {
            Some(position) => {
                let instance = self.instances.get(position)?;
                (&instance.typedefs, instance.prefix(target))
            }
            None => (
                &self.own_typedefs,
                self.own_prefixes.get(&target).map_or("", String::as_str),
            ),
        };
        let mut annotation = annotation.clone();
        for _ in 0..MOST_ALIASES {
            if text(&annotation, "kind") != Some("const") {
                return Some(annotation);
            }
            let name = text(&annotation, "name")?;
            let alias = typedefs
                .get(&format!("{prefix}{name}"))
                .or_else(|| typedefs.get(name))
                .copied()
                .or_else(|| self.typedef_named_by(&annotation, typedefs))?;
            annotation = alias.get("type")?.clone();
        }
        None
    }

    fn typedef_named_by(
        &self,
        annotation: &Value,
        typedefs: &HashMap<String, &'t Value>,
    ) -> Option<&'t Value> {
        let entry = self.entry(number(annotation, "id")?)?;
        let id = number(entry, "id").filter(|_| text(entry, "kind") == Some("typedef"))?;
        typedefs
            .values()
            .find(|typedef| number(typedef, "id") == Some(id))
            .copied()
    }

    fn keep_type(&mut self, within: Option<usize>, id: u64) -> Fill<()> {
        if let Some(scheme) = self.typechecked.types.get(&id.to_string()) {
            let mut scheme = scheme.clone();
            let shape = scheme.get("type")?;
            scheme["type"] = self.inlined((within, id), shape)?;
            let key = self.id_in(within, id).to_string();
            self.types.insert(key, scheme);
        }
        Some(())
    }

    fn reach(&mut self, target: u64, within: Option<usize>) -> Fill<()> {
        if !self.visiting.insert((within, target)) {
            return Some(());
        }
        if let Some(position) = within
            && let Some(Constant {
                declaration,
                expression,
                given,
            }) = self
                .instances
                .get(position)?
                .constants
                .get(&target)
                .copied()
        {
            let space = self.namespace_of(within)?;
            let id = self.id_in(within, target);
            let context = match given {
                Given::ByTheCheck => None,
                Given::InTheInstance => within,
            };
            let expression = self.expression(expression, context)?;
            let name = self.prefixed(within, target, text(declaration, "name")?);
            let mut constant = json!({
                "kind": "def",
                "qualifier": "pureval",
                "expr": expression,
                "id": id,
                "name": namespaced(&space, &name),
                "depth": 0,
            });
            if let Some(annotation) = declaration.get("typeAnnotation") {
                constant["typeAnnotation"] = annotation.clone();
            }
            self.push(constant);
            return Some(());
        }
        let declaration = self.declaration(within, target)?;
        let shown = self.shown_name(within, target)?;
        if self.names.contains(&shown) {
            return Some(());
        }
        let mut copy = declaration.clone();
        copy["name"] = Value::String(shown);
        copy["id"] = json!(self.id_in(within, target));
        if text(declaration, "kind") == Some("var") {
            let annotation = declaration.get("typeAnnotation")?;
            copy["typeAnnotation"] = self.inlined((within, target), annotation)?;
            self.keep_type(within, target)?;
        } else {
            copy["expr"] = self.expression(declaration.get("expr")?, within)?;
        }
        if let Value::Object(fields) = &mut copy {
            fields.remove("importedFrom");
            fields.remove("hidden");
        }
        self.push(copy);
        Some(())
    }

    fn declaration(&self, within: Option<usize>, target: u64) -> Option<&'t Value> {
        match within {
            Some(position) => self
                .instances
                .get(position)?
                .declarations
                .get(&target)
                .copied(),
            None => self.own.get(&target).copied(),
        }
    }

    fn shown_name(&self, within: Option<usize>, target: u64) -> Option<String> {
        let declaration = self.declaration(within, target)?;
        let name = self.prefixed(within, target, text(declaration, "name")?);
        Some(
            self.namespace_of(within)
                .map_or_else(|| name.clone(), |space| namespaced(&space, &name)),
        )
    }

    fn prefixed(&self, within: Option<usize>, target: u64, name: &str) -> String {
        let prefix = match within {
            Some(position) => self
                .instances
                .get(position)
                .map_or("", |each| each.prefix(target)),
            None => self.own_prefixes.get(&target).map_or("", String::as_str),
        };
        format!("{prefix}{name}")
    }

    fn plain_owner(&self, target: u64) -> Option<usize> {
        let position = *self.by_declaration.get(&target)?;
        let each = self.instances.get(position)?;
        (each.declared.is_none() && !each.fresh_ids).then_some(position)
    }

    fn owner(&self, entry: &Value, target: u64, within: Option<usize>) -> Option<usize> {
        if let Some(position) = within {
            if self.instances.get(position).is_some_and(|each| {
                each.declarations.contains_key(&target) || each.constants.contains_key(&target)
            }) {
                return Some(position);
            }
            return self.plain_owner(target);
        }
        if self.own.contains_key(&target) && !self.hidden.contains(&target) {
            return None;
        }
        entry
            .get("importedFrom")
            .filter(|imported| text(imported, "kind") == Some("instance"))
            .and_then(|imported| number(imported, "id"))
            .and_then(|instance| self.by_instance.get(&instance).copied())
            .or_else(|| self.by_declaration.get(&target).copied())
    }

    fn used(&mut self, id: u64, written: &str, within: Option<usize>) -> Fill<String> {
        let Some(entry) = self.entry(id) else {
            return Some(written.to_owned());
        };
        let target = number(entry, "id")?;
        let kind = text(entry, "kind")?;
        let top = number(entry, "depth").unwrap_or(0) == 0 && kind != "param";
        let owner = self.owner(entry, target, within);
        let local = if top { owner } else { within };
        if top {
            if owner.is_none() && !self.own.contains_key(&target) {
                return None;
            }
            self.reach(target, owner)?;
        }
        let new_target = self.id_in(local, target);
        let node = self.id_in(within, id);
        if new_target != target || node != id {
            let new_kind = if kind == "const" { "def" } else { kind };
            self.entries.insert(
                node.to_string(),
                json!({ "kind": new_kind, "id": new_target }),
            );
        }
        let base = self
            .renamed
            .get(&(local, target))
            .cloned()
            .unwrap_or_else(|| written.to_owned());
        Some(match (top, owner) {
            (true, Some(_)) => namespaced(
                &self.namespace_of(owner)?,
                &self.prefixed(owner, target, text(entry, "name")?),
            ),
            (true, None) => self.prefixed(None, target, text(entry, "name")?),
            (false, _) => match self.namespace_of(within) {
                Some(space) => namespaced(&space, &base),
                None => base,
            },
        })
    }

    fn renamed_name(&self, written: &str, within: Option<usize>) -> String {
        match self.namespace_of(within) {
            Some(space) => namespaced(&space, written),
            None => written.to_owned(),
        }
    }

    fn expression(&mut self, expression: &Value, within: Option<usize>) -> Fill<Value> {
        let mut copy = expression.clone();
        if let Some(id) = number(expression, "id") {
            copy["id"] = json!(self.id_in(within, id));
        }
        match text(expression, "kind")? {
            "name" => {
                let id = number(expression, "id")?;
                copy["name"] = Value::String(self.used(id, text(expression, "name")?, within)?);
            }
            "app" => {
                let id = number(expression, "id")?;
                if text(expression, "opcode") == Some(FIELD_NAMES) {
                    for argument in list(expression, "args") {
                        if let Some(argument) = number(argument, "id") {
                            self.keep_type(within, argument)?;
                        }
                    }
                }
                copy["opcode"] =
                    Value::String(self.used(id, text(expression, "opcode")?, within)?);
                copy["args"] = Value::Array(
                    list(expression, "args")
                        .iter()
                        .map(|argument| self.expression(argument, within))
                        .collect::<Fill<Vec<Value>>>()?,
                );
            }
            "lambda" => {
                let lambda = number(expression, "id")?;
                let mut parameters = Vec::new();
                for parameter in list(expression, "params") {
                    let id = number(parameter, "id")?;
                    let unshadowed = format!("{}_{lambda}", text(parameter, "name")?);
                    self.renamed.insert((within, id), unshadowed.clone());
                    let mut renamed = parameter.clone();
                    renamed["id"] = json!(self.id_in(within, id));
                    renamed["name"] = Value::String(self.renamed_name(&unshadowed, within));
                    parameters.push(renamed);
                }
                copy["params"] = Value::Array(parameters);
                copy["expr"] = self.expression(expression.get("expr")?, within)?;
            }
            "let" => {
                let opdef = expression.get("opdef")?;
                let definition = number(opdef, "id")?;
                let shadowing = self
                    .entry(definition)
                    .and_then(|entry| entry.get("shadowing"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let written = text(opdef, "name")?;
                let unshadowed = if shadowing {
                    format!("{written}_{}", number(expression, "id")?)
                } else {
                    written.to_owned()
                };
                if shadowing {
                    self.renamed
                        .insert((within, definition), unshadowed.clone());
                }
                let mut renamed = opdef.clone();
                renamed["id"] = json!(self.id_in(within, definition));
                renamed["name"] = Value::String(self.renamed_name(&unshadowed, within));
                renamed["expr"] = self.expression(opdef.get("expr")?, within)?;
                copy["opdef"] = renamed;
                copy["expr"] = self.expression(expression.get("expr")?, within)?;
            }
            _ => {}
        }
        Some(copy)
    }

    fn named(&self, name: &str, qualifiers: &[&str]) -> Fill<Target> {
        let fits_kind = |declaration: &Value| {
            declaration
                .get("expr")
                .is_none_or(|expression| text(expression, "kind") != Some("lambda"))
                && match text(declaration, "kind") {
                    Some("var") => qualifiers.contains(&"var"),
                    Some("def") => text(declaration, "qualifier")
                        .is_some_and(|qualifier| qualifiers.contains(&qualifier)),
                    _ => false,
                }
        };
        let fits = |declaration: &Value, wanted: &str| {
            text(declaration, "name") == Some(wanted) && fits_kind(declaration)
        };
        let mut found: Vec<(Option<usize>, u64)> = Vec::new();
        let (alias, wanted) = name
            .split_once(SEPARATOR)
            .map_or((None, name), |(alias, rest)| (Some(alias), rest));
        found.extend(
            self.own
                .iter()
                .filter(|(id, _)| !self.hidden.contains(id))
                .filter(|(id, declaration)| {
                    fits_kind(declaration)
                        && text(declaration, "name")
                            .is_some_and(|decl_name| self.prefixed(None, **id, decl_name) == name)
                })
                .map(|(id, _)| (None, *id)),
        );
        for (position, each) in self.instances.iter().enumerate() {
            let seen = match alias {
                Some(_) => each.alias == alias,
                None => each.visible,
            };
            if seen {
                found.extend(
                    each.declarations
                        .iter()
                        .filter(|(id, _)| !each.imported.contains(id))
                        .filter(|(_, declaration)| fits(declaration, wanted))
                        .map(|(id, _)| (Some(position), *id)),
                );
                found.extend(each.exported.iter().filter_map(|(id, prefix)| {
                    let declaration = self.own.get(id)?;
                    let decl_name = text(declaration, "name")?;
                    (fits_kind(declaration) && format!("{prefix}{decl_name}") == wanted)
                        .then_some((None, *id))
                }));
            }
        }
        let [(within, target)] = found.as_slice() else {
            return None;
        };
        let (within, target) = (*within, *target);
        let declaration = self.declaration(within, target)?;
        let shown = self.shown_name(within, target)?;
        Some((within, target, shown, kind_of(declaration)))
    }

    fn special(&mut self, (name, qualifier): (&str, &str), listed: &[Target]) -> Fill<()> {
        let mut arguments = Vec::with_capacity(listed.len());
        for (within, raw, shown, kind) in listed {
            self.reach(*raw, *within)?;
            let target = self.id_in(*within, *raw);
            let id = self.fresh();
            self.entries
                .insert(id.to_string(), json!({ "kind": kind, "id": target }));
            arguments.push(json!({ "id": id, "kind": "name", "name": shown }));
        }
        let expression = if qualifier == "action" {
            arguments.pop()?
        } else {
            json!({ "id": self.fresh(), "kind": "app", "opcode": "and", "args": arguments })
        };
        let id = self.fresh();
        self.push(
            json!({ "id": id, "kind": "def", "name": name, "qualifier": qualifier, "expr": expression }),
        );
        Some(())
    }

    fn name_of(&mut self, (within, raw, shown, kind): &Target) -> Fill<Value> {
        self.reach(*raw, *within)?;
        let target = self.id_in(*within, *raw);
        let id = self.fresh();
        self.entries
            .insert(id.to_string(), json!({ "kind": kind, "id": target }));
        Some(json!({ "id": id, "kind": "name", "name": shown }))
    }

    fn labelled_invariants(&mut self, listed: &[Target], labels: &[Target]) -> Fill<()> {
        let mut arguments = Vec::with_capacity(listed.len().saturating_add(labels.len()));
        for each in listed {
            arguments.push(self.name_of(each)?);
        }
        for each in labels {
            let both = [self.name_of(each)?, self.name_of(each)?];
            arguments
                .push(json!({ "id": self.fresh(), "kind": "app", "opcode": "eq", "args": both }));
        }
        let expression =
            json!({ "id": self.fresh(), "kind": "app", "opcode": "and", "args": arguments });
        let id = self.fresh();
        self.push(
            json!({ "id": id, "kind": "def", "name": "q::inv", "qualifier": "val", "expr": expression }),
        );
        Some(())
    }

    fn played(&self, runs: &Runs) -> Vec<(Option<usize>, u64)> {
        let mut found = Vec::new();
        for (position, each) in self.instances.iter().enumerate() {
            let mut runs_here: Vec<(u64, Option<usize>)> = each
                .declarations
                .iter()
                .filter(|(id, _)| !each.imported.contains(id))
                .filter(|(_, declaration)| text(declaration, "qualifier") == Some("run"))
                .filter_map(|(id, declaration)| Some((*id, text(declaration, "name")?)))
                .filter(|(_, name)| runs.plays(name, each.alias))
                .map(|(id, _)| (id, Some(position)))
                .chain(each.exported.iter().filter_map(|(id, prefix)| {
                    let declaration = self.own.get(id)?;
                    let name = text(declaration, "name")?;
                    (text(declaration, "qualifier") == Some("run")
                        && runs.plays(&format!("{prefix}{name}"), each.alias))
                    .then_some((*id, None))
                }))
                .collect();
            runs_here.sort_unstable();
            found.extend(runs_here.into_iter().map(|(id, within)| (within, id)));
        }
        found
    }

    fn roots(&mut self) -> Fill<()> {
        let main = self.main;
        for declaration in list(main, "declarations") {
            match text(declaration, "kind") {
                Some("instance") => {
                    let overrides: Vec<&Value> = list(declaration, "overrides")
                        .iter()
                        .filter_map(|pair| pair.get(1))
                        .collect();
                    for expression in overrides {
                        self.expression(expression, None)?;
                    }
                }
                Some("def" | "var") => self.reach(number(declaration, "id")?, None)?,
                _ => {}
            }
        }
        Some(())
    }

    fn assumptions(&mut self) -> Fill<()> {
        let found: Vec<(Option<usize>, &'t Value)> = list(self.main, "declarations")
            .iter()
            .filter(|declaration| text(declaration, "kind") == Some("assume"))
            .map(|declaration| (None, declaration))
            .collect();
        for (within, declaration) in found {
            let mut copy = declaration.clone();
            copy["name"] = Value::String(self.renamed_name(text(declaration, "name")?, within));
            copy["id"] = json!(self.id_in(within, number(declaration, "id")?));
            copy["assumption"] = self.expression(declaration.get("assumption")?, within)?;
            self.pushed.push(copy);
        }
        Some(())
    }

    fn reach_runs(&mut self, runs: &Runs) -> Fill<Option<Runs>> {
        let mut played = Vec::new();
        for (within, run) in self.played(runs) {
            played.push(self.shown_name(within, run)?);
            self.reach(run, within)?;
        }
        let mut imported_runs: Vec<u64> = self
            .own
            .iter()
            .filter(|(id, _)| !self.hidden.contains(id))
            .filter(|(_, declaration)| text(declaration, "qualifier") == Some("run"))
            .filter(|(_, declaration)| {
                text(declaration, "name").is_some_and(|name| runs.plays(name, None))
            })
            .map(|(id, _)| *id)
            .collect();
        imported_runs.sort_unstable();
        for run in imported_runs {
            played.push(self.shown_name(None, run)?);
            self.reach(run, None)?;
        }
        let called_only = self.pushed.iter().any(|declaration| {
            text(declaration, "qualifier") == Some("run")
                && text(declaration, "name").is_some_and(|name| {
                    name.ends_with(TESTS_END_WITH) && !played.iter().any(|each| each == name)
                })
        });
        Some(
            (called_only && matches!(runs, Runs::Tests | Runs::TestsAnd(_)))
                .then_some(Runs::Named(played)),
        )
    }

    fn filled(mut self, check: &Setup<'_>) -> Fill<(String, Option<Runs>)> {
        self.roots()?;
        self.assumptions()?;
        let actions = ["action"];
        let runs_only = check.runs_only();
        let searched = match (
            self.named(check.init, &actions),
            self.named(check.step, &actions),
        ) {
            (Some(init), Some(step)) => Some((init, step)),
            _ if runs_only => None,
            _ => return None,
        };
        let invariants = check
            .invariants
            .iter()
            .map(|name| self.named(name, &["val", "pureval", "var"]))
            .collect::<Fill<Vec<_>>>()?;
        let temporal = check
            .temporal
            .iter()
            .map(|name| self.named(name, &["temporal"]))
            .collect::<Fill<Vec<_>>>()?;
        if let Some((init, step)) = searched {
            self.special(("q::init", "action"), &[init])?;
            self.special(("q::step", "action"), &[step])?;
        }
        let labels = check
            .labels
            .iter()
            .map(|name| self.named(name, &["val", "pureval", "def", "puredef"]))
            .collect::<Fill<Vec<_>>>()?;
        if !labels.is_empty() {
            self.labelled_invariants(&invariants, &labels)?;
        } else if !invariants.is_empty() {
            self.special(("q::inv", "val"), &invariants)?;
        }
        if !temporal.is_empty() {
            self.special(("q::temporalProps", "temporal"), &temporal)?;
        }
        let runs = self.reach_runs(check.runs)?;
        let mut table: BTreeMap<&str, TableEntry<'_>> = BTreeMap::new();
        for (key, entry) in &self.typechecked.table {
            let target = number(entry, "id")?;
            let constant = self
                .instances
                .iter()
                .any(|each| !each.fresh_ids && each.constants.contains_key(&target));
            let kind = if constant {
                "def"
            } else {
                text(entry, "kind")?
            };
            table.insert(key, TableEntry::Named { id: target, kind });
        }
        for (key, entry) in &self.entries {
            table.insert(key, TableEntry::Given(entry));
        }
        let compiled = Written {
            errors: &[],
            main: check.main,
            modules: [WrittenModule {
                declarations: &self.pushed,
                id: self.main.get("id"),
                name: check.main,
            }],
            stage: "compiling",
            table,
            types: &self.types,
            warnings: &[],
        };
        Some((serde_json::to_string(&compiled).ok()?, runs))
    }
}

#[derive(Serialize)]
struct Written<'a> {
    errors: &'a [Value],
    main: &'a str,
    modules: [WrittenModule<'a>; 1],
    stage: &'a str,
    table: BTreeMap<&'a str, TableEntry<'a>>,
    types: &'a Map<String, Value>,
    warnings: &'a [Value],
}

#[derive(Serialize)]
struct WrittenModule<'a> {
    declarations: &'a [Value],
    id: Option<&'a Value>,
    name: &'a str,
}

#[derive(Serialize)]
#[serde(untagged)]
enum TableEntry<'a> {
    Named { id: u64, kind: &'a str },
    Given(&'a Value),
}

fn kind_of(declaration: &Value) -> &'static str {
    if text(declaration, "kind") == Some("var") {
        "var"
    } else {
        "def"
    }
}

fn written(declaration: &Value) -> Option<(u64, String)> {
    let id = number(declaration, "id")?;
    let kind = text(declaration, "kind")?;
    let shown = match kind {
        "import" | "export" | "instance" => {
            let proto = text(declaration, "protoName")?;
            match (
                text(declaration, "defName"),
                text(declaration, "qualifiedName"),
            ) {
                (Some(name), _) if name != "*" => format!("{kind} {proto}.{name}"),
                (_, Some(alias)) => format!("{kind} {proto} as {alias}"),
                _ => format!("{kind} {proto}.*"),
            }
        }
        _ => format!("{kind} {}", text(declaration, "name").unwrap_or_default()),
    };
    Some((id, shown))
}
