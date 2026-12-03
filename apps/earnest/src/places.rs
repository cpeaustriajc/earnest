use crate::changes_quint::meaning_of;
use crate::quint::shown_in_folder;
use earnest_diagnostics::Problem;
use earnest_quint::{Located, Runs};
use earnest_quint_syntax::{Json, Parsed, Spot};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

const QUALIFIED: &str = "::";
const RUN: &str = "run";
const TESTS_END_WITH: &str = "Test";
const EVERY_NAME: &str = "*";
const CONSTANT: &str = "const";
const DEEPEST: usize = 32;
const PARAMETERS: &str = "lambda";

#[derive(Debug, Default, PartialEq, Eq)]
struct Names {
    name: String,
    declared: Vec<(String, u64)>,
    instances: Vec<(String, String)>,
    has_an_instance: bool,
    seen: Vec<Seen>,
    links: Vec<Link>,
    constants: bool,
    file: Option<usize>,
    id: Option<u64>,
    doc: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Module<'a> {
    pub(crate) name: &'a str,
    pub(crate) doc: Option<&'a str>,
    pub(crate) constants: bool,
    pub(crate) id: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Marked<'a> {
    pub(crate) name: String,
    pub(crate) doc: &'a str,
    pub(crate) id: u64,
    pub(crate) spot: Option<(&'a str, u32, u32)>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Seen {
    proto: String,
    prefix: String,
    only: Option<String>,
    id: Option<u64>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Link {
    kind: String,
    proto: String,
    alias: Option<String>,
    only: Option<String>,
    id: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Visible {
    pub(crate) name: String,
    pub(crate) id: u64,
    origin: Vec<u64>,
    tested: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Imported<'a> {
    pub(crate) proto: &'a str,
    pub(crate) prefix: &'a str,
    pub(crate) written: Option<(&'a str, usize, usize)>,
}

pub(crate) type Written<'a> = (&'a str, usize, usize);

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Places {
    files: Vec<String>,
    at: Spotted,
    modules: Vec<Names>,
    qualifiers: HashMap<u64, String>,
    docs: HashMap<u64, String>,
    spans: HashMap<u64, (usize, usize)>,
    kinds: HashMap<u64, String>,
    parameters: BTreeSet<u64>,
    meanings: HashMap<u64, (u64, u64)>,
}

/// Whether reading a file's places also keeps what each definition means, which only a
/// comparison with an earlier commit needs, and which costs a pass over every expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Meanings {
    Kept,
    Skipped,
}

fn text<'a>(value: &'a Json, key: &str) -> Option<&'a str> {
    text_of(value.get(key)?)
}

fn text_of(value: &Json) -> Option<&str> {
    match value.unshared() {
        Json::Text(found) => Some(found),
        _ => None,
    }
}

fn whole_number(value: &Json) -> Option<u64> {
    match value.unshared() {
        Json::Number(digits) => digits.parse().ok(),
        _ => None,
    }
}

fn id_of(value: &Json) -> Option<u64> {
    value.get("id").and_then(whole_number)
}

fn list(value: &Json) -> Option<&[Json]> {
    match value.unshared() {
        Json::List(items) => Some(items),
        _ => None,
    }
}

#[cfg(test)]
fn fields(value: &Json) -> Option<&[(String, Json)]> {
    match value.unshared() {
        Json::Object(fields) => Some(fields),
        _ => None,
    }
}

fn as_value(value: &Json) -> Value {
    match value.unshared() {
        Json::Bool(truth) => Value::Bool(*truth),
        Json::Number(digits) => digits
            .parse::<u64>()
            .map(Value::from)
            .or_else(|_| digits.parse::<i64>().map(Value::from))
            .or_else(|_| digits.parse::<f64>().map(Value::from))
            .unwrap_or(Value::Null),
        Json::Text(found) => Value::String(found.clone()),
        Json::List(items) => Value::Array(items.iter().map(as_value).collect()),
        Json::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, inner)| (key.clone(), as_value(inner)))
                .collect(),
        ),
        _ => Value::Null,
    }
}

fn seen_of(kind: &str, declaration: &Json, proto: &str) -> Seen {
    let alias = text(declaration, "qualifiedName");
    let all = text(declaration, "defName");
    let prefix = match (kind, alias, all) {
        (_, Some(alias), _) => format!("{alias}{QUALIFIED}"),
        ("instance", None, _) | (_, None, Some(_)) => String::new(),
        _ => format!("{proto}{QUALIFIED}"),
    };
    Seen {
        proto: proto.to_owned(),
        prefix,
        only: all.filter(|name| *name != EVERY_NAME).map(str::to_owned),
        id: id_of(declaration),
    }
}

fn names_of(module: &Json, at: &Spotted) -> Option<Names> {
    let mut names = Names {
        name: text(module, "name")?.to_owned(),
        id: id_of(module),
        doc: text(module, "doc").map(str::to_owned),
        file: id_of(module).and_then(|id| at.get(&id)).map(|spot| spot.0),
        ..Names::default()
    };
    for declaration in list(module.get("declarations")?)? {
        let id = id_of(declaration);
        if let (Some(kind @ ("instance" | "import" | "export")), Some(proto)) =
            (text(declaration, "kind"), text(declaration, "protoName"))
        {
            names.links.push(Link {
                kind: kind.to_owned(),
                proto: proto.to_owned(),
                alias: text(declaration, "qualifiedName").map(str::to_owned),
                only: text(declaration, "defName").map(str::to_owned),
                id,
            });
        }
        match (text(declaration, "kind"), text(declaration, "name"), id) {
            (Some(kind @ ("instance" | "import" | "export")), _, _) => {
                if kind == "instance" {
                    names.has_an_instance = true;
                }
                if let Some(proto) = text(declaration, "protoName") {
                    let alias = text(declaration, "qualifiedName").unwrap_or(proto);
                    if kind != "export" {
                        names.instances.push((alias.to_owned(), proto.to_owned()));
                    }
                    names.seen.push(seen_of(kind, declaration, proto));
                }
            }
            (Some(CONSTANT), Some(name), Some(id)) => {
                names.constants = true;
                names.declared.push((name.to_owned(), id));
            }
            (Some(_), Some(name), Some(id)) => names.declared.push((name.to_owned(), id)),
            _ => {}
        }
    }
    Some(names)
}

type Spotted = HashMap<u64, (usize, u32, u32)>;

#[derive(Default)]
struct Mapped {
    files: Vec<String>,
    at: Spotted,
    spans: HashMap<u64, (usize, usize)>,
}

impl Mapped {
    fn of_spots<'a>(spots: impl Iterator<Item = Spot<'a>>) -> Self {
        let mut mapped = Self::default();
        let mut indexes: HashMap<&str, usize> = HashMap::new();
        for spot in spots {
            let file = *indexes.entry(spot.source).or_insert_with(|| {
                mapped.files.push(spot.source.to_owned());
                mapped.files.len().saturating_sub(1)
            });
            if let (Ok(line), Ok(column)) = (u32::try_from(spot.line), u32::try_from(spot.column)) {
                mapped.at.insert(spot.id, (file, line, column));
            }
            let start = usize::try_from(spot.start).ok();
            let end = spot.end.and_then(|end| usize::try_from(end).ok());
            if let (Some(start), Some(end)) = (start, end) {
                mapped.spans.insert(spot.id, (start, end));
            }
        }
        mapped
    }

    #[cfg(test)]
    fn of_map(map: &Json) -> Option<Self> {
        let named = fields(map.get("sourceIndex")?)?;
        let files: Vec<String> = named
            .iter()
            .filter_map(|(_, path)| text_of(path).map(str::to_owned))
            .collect();
        let index_of = |key: &str| {
            named
                .iter()
                .filter(|(_, path)| text_of(path).is_some())
                .position(|(each, _)| each == key)
                .unwrap_or(usize::MAX)
        };
        let number = |value: Option<&Json>| value.and_then(whole_number);
        let mut mapped = Self {
            files,
            ..Self::default()
        };
        for (id, entry) in fields(map.get("map")?)? {
            let (Ok(id), Some(entry)) = (id.parse::<u64>(), list(entry)) else {
                continue;
            };
            let start = entry.get(1);
            let file = entry.first().map(Json::unshared).and_then(|key| match key {
                Json::Number(digits) | Json::Text(digits) => Some(index_of(digits)),
                _ => None,
            });
            let line = number(start.and_then(|start| start.get("line")));
            let column = number(start.and_then(|start| start.get("col")));
            if let (Some(file), Some(Ok(line)), Some(Ok(column))) =
                (file, line.map(u32::try_from), column.map(u32::try_from))
            {
                mapped.at.insert(id, (file, line, column));
            }
            let index = |point: Option<&Json>| {
                usize::try_from(number(point.and_then(|point| point.get("index")))?).ok()
            };
            if let (Some(first), Some(last)) = (index(start), index(entry.get(2))) {
                mapped.spans.insert(id, (first, last));
            }
        }
        Some(mapped)
    }
}

impl Places {
    /// The places of a file the front end read: its modules, where each name is written, and
    /// what the marks and the checks of the file need to know of each definition.
    pub(crate) fn from_parsed(parsed: &Parsed, meanings: Meanings) -> Self {
        Self::read(parsed.modules(), Mapped::of_spots(parsed.spots()), meanings)
    }

    #[cfg(test)]
    pub(crate) fn from_quint(parsed: &str, map: &str) -> Option<Self> {
        let parsed = Json::parse(parsed).ok()?;
        let map = Json::parse(map).ok()?;
        Some(Self::read(
            list(parsed.get("modules")?)?,
            Mapped::of_map(&map)?,
            Meanings::Kept,
        ))
    }

    fn read(listed: &[Json], mapped: Mapped, meanings: Meanings) -> Self {
        let Mapped { files, at, spans } = mapped;
        let modules = listed
            .iter()
            .filter_map(|module| names_of(module, &at))
            .collect();
        let declarations: Vec<&Json> = listed
            .iter()
            .filter_map(|module| list(module.get("declarations")?))
            .flatten()
            .collect();
        let kept = |key: &str| -> HashMap<u64, String> {
            declarations
                .iter()
                .filter_map(|declaration| {
                    Some((id_of(declaration)?, text(declaration, key)?.to_owned()))
                })
                .collect()
        };
        let parameters = declarations
            .iter()
            .filter(|declaration| {
                declaration.get("expr").and_then(|expr| text(expr, "kind")) == Some(PARAMETERS)
            })
            .filter_map(|declaration| id_of(declaration))
            .collect();
        let meanings = match meanings {
            Meanings::Skipped => HashMap::new(),
            Meanings::Kept => declarations
                .iter()
                .filter_map(|declaration| {
                    let id = id_of(declaration)?;
                    let expr = declaration.get("expr")?;
                    let written = id_of(expr)?;
                    Some((id, (written, meaning_of(&as_value(expr)))))
                })
                .collect(),
        };
        Self {
            files,
            at,
            modules,
            qualifiers: kept("qualifier"),
            docs: kept("doc"),
            spans,
            kinds: kept("kind"),
            parameters,
            meanings,
        }
    }

    pub(crate) fn definition_of(&self, id: u64) -> Option<(u64, Option<Written<'_>>)> {
        let (written, meaning) = self.meanings.get(&id)?;
        let span = self.spans.get(written).and_then(|(start, end)| {
            let file = self.files.get(self.at.get(written)?.0)?;
            Some((file.as_str(), *start, *end))
        });
        Some((*meaning, span))
    }

    pub(crate) fn files_read(&self) -> Vec<&str> {
        self.files.iter().map(String::as_str).collect()
    }

    pub(crate) fn runs_not_played(&self, main: &str, compiled: &str) -> Vec<String> {
        let held = runs_held(main, compiled);
        let mut found: Vec<String> = self
            .runs_quint_tests(main)
            .into_iter()
            .filter(|name| !held.contains(name))
            .collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    /// The runs whose name ends in `Test` that the compiled module holds, less those another
    /// module of the file declares and `quint test --main` does not play; `None` when none is
    /// left out.
    pub(crate) fn runs_played(&self, main: &str, compiled: &str) -> Option<Vec<String>> {
        let tested = self.runs_quint_tests(main);
        let held: Vec<String> = runs_held(main, compiled)
            .into_iter()
            .filter(|name| name.ends_with(TESTS_END_WITH))
            .collect();
        let own = self.module(main);
        let (left, played): (Vec<String>, Vec<String>) = held.into_iter().partition(|name| {
            let last = name
                .rsplit_once(QUALIFIED)
                .map_or(name.as_str(), |(_, last)| last);
            !tested.contains(name)
                && own.is_some_and(|module| in_module(module, name).is_none())
                && self
                    .modules
                    .iter()
                    .any(|module| module.name != main && in_module(module, last).is_some())
        });
        (!left.is_empty()).then_some(played)
    }

    pub(crate) fn runs_held(&self, main: &str, compiled: &str) -> Vec<String> {
        self.module(main)
            .map_or_else(Vec::new, |_| runs_held(main, compiled))
    }

    pub(crate) fn runs_quint_tests(&self, main: &str) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        for each in self.reached(main) {
            let tested = each.tested;
            if self.qualifier_of(each.id) == Some(RUN)
                && tested.ends_with(TESTS_END_WITH)
                && !found.contains(&tested)
            {
                found.push(tested);
            }
        }
        found
    }

    pub(crate) fn declares(&self, main: &str, name: &str) -> bool {
        self.module(main)
            .is_some_and(|module| module.declared.iter().any(|(each, _)| each == name))
    }

    pub(crate) fn sees(&self, main: &str, name: &str) -> bool {
        self.visible(main).iter().any(|each| each.name == name)
    }

    fn own(module: &Names, origin: &[u64]) -> Vec<Visible> {
        module
            .declared
            .iter()
            .map(|(name, id)| Visible {
                name: name.clone(),
                id: *id,
                origin: origin.to_vec(),
                tested: name.clone(),
            })
            .collect()
    }

    fn exported(&self, module: &Names, origin: &[u64], depth: usize) -> Vec<Visible> {
        let mut found = Self::own(module, origin);
        for link in module.links.iter().filter(|link| link.kind == "export") {
            found.extend(Self::tested_by(
                module,
                link,
                self.exported_by(module, link, origin, depth),
            ));
        }
        found
    }

    fn exported_by(
        &self,
        module: &Names,
        link: &Link,
        origin: &[u64],
        depth: usize,
    ) -> Vec<Visible> {
        if depth > DEEPEST {
            return Vec::new();
        }
        let imported = module.links.iter().find(|each| {
            each.kind != "export" && each.alias.as_deref() == Some(link.proto.as_str())
        });
        let brought = match imported {
            Some(each) => self.brought(each, origin, depth.saturating_add(1)),
            None => self.module(&link.proto).map_or_else(Vec::new, |target| {
                self.exported(target, origin, depth.saturating_add(1))
            }),
        };
        Self::only(brought, link.only.as_deref())
    }

    fn only(found: Vec<Visible>, only: Option<&str>) -> Vec<Visible> {
        match only {
            Some(name) if name != EVERY_NAME => {
                found.into_iter().filter(|each| each.name == name).collect()
            }
            _ => found,
        }
    }

    fn brought(&self, link: &Link, origin: &[u64], depth: usize) -> Vec<Visible> {
        let Some(target) = self.module(&link.proto) else {
            return Vec::new();
        };
        if depth > DEEPEST {
            return Vec::new();
        }
        let mut deeper = origin.to_vec();
        if link.kind == "instance" {
            deeper.extend(link.id);
        }
        Self::only(self.exported(target, &deeper, depth), link.only.as_deref())
    }

    fn tested_by(owner: &Names, link: &Link, found: Vec<Visible>) -> Vec<Visible> {
        let prefix = match (link.kind.as_str(), &link.alias, link.only.as_deref()) {
            ("instance", alias, _) => format!(
                "{}{QUALIFIED}{}{QUALIFIED}",
                owner.name,
                alias.as_deref().unwrap_or(&link.proto)
            ),
            (_, Some(alias), _) => format!("{alias}{QUALIFIED}"),
            ("import" | "export", None, None) => format!("{}{QUALIFIED}", link.proto),
            (_, None, _) => String::new(),
        };
        found
            .into_iter()
            .map(|each| Visible {
                tested: format!("{prefix}{}", each.tested),
                ..each
            })
            .collect()
    }

    fn named_by(link: &Link, found: Vec<Visible>) -> Vec<Visible> {
        let prefix = match (&link.alias, link.only.as_deref(), link.kind.as_str()) {
            (Some(alias), _, _) => Some(alias.clone()),
            (None, None, "import") => Some(link.proto.clone()),
            _ => None,
        };
        match prefix {
            Some(prefix) => found
                .into_iter()
                .map(|each| Visible {
                    name: format!("{prefix}{QUALIFIED}{}", each.name),
                    ..each
                })
                .collect(),
            None => found,
        }
    }

    pub(crate) fn visible(&self, main: &str) -> Vec<Visible> {
        let mut kept: Vec<Visible> = Vec::new();
        for each in self.reached(main) {
            let segments = |name: &str| name.matches(QUALIFIED).count();
            match kept
                .iter_mut()
                .find(|other| other.id == each.id && other.origin == each.origin)
            {
                Some(other) if segments(&each.name) < segments(&other.name) => *other = each,
                Some(_) => {}
                None => kept.push(each),
            }
        }
        kept
    }

    fn reached(&self, main: &str) -> Vec<Visible> {
        let Some(module) = self.module(main) else {
            return Vec::new();
        };
        let mut found = Self::own(module, &[]);
        for link in &module.links {
            let brought = if link.kind == "export" {
                self.exported_by(module, link, &[], 0)
            } else {
                Self::named_by(link, self.brought(link, &[], 0))
            };
            found.extend(Self::tested_by(module, link, brought));
        }
        found
    }

    pub(crate) fn own_actions(&self, main: &str) -> Vec<&str> {
        self.module(main).map_or_else(Vec::new, |module| {
            let mut actions: Vec<(u64, &str)> = module
                .declared
                .iter()
                .filter(|(_, id)| self.qualifier_of(*id) == Some("action"))
                .map(|(name, id)| (*id, name.as_str()))
                .collect();
            actions.sort_unstable();
            actions.into_iter().map(|(_, name)| name).collect()
        })
    }

    pub(crate) fn kind_of(&self, id: u64) -> Option<&str> {
        self.kinds.get(&id).map(String::as_str)
    }

    pub(crate) fn qualifier_of(&self, id: u64) -> Option<&str> {
        self.qualifiers.get(&id).map(String::as_str)
    }

    pub(crate) fn takes_parameters(&self, id: u64) -> bool {
        self.parameters.contains(&id)
    }

    pub(crate) fn doc_of(&self, id: u64) -> Option<&str> {
        self.docs.get(&id).map(String::as_str)
    }

    pub(crate) fn imported_init_and_step(&self, main: &str) -> Vec<(String, String)> {
        let Some(module) = self.module(main) else {
            return Vec::new();
        };
        module
            .instances
            .iter()
            .filter(|(_, proto)| {
                self.module(proto).is_some_and(|spec| {
                    in_module(spec, "init").is_some() && in_module(spec, "step").is_some()
                })
            })
            .map(|(alias, proto)| {
                if alias == proto {
                    ("init".to_owned(), "step".to_owned())
                } else {
                    (
                        format!("{alias}{QUALIFIED}init"),
                        format!("{alias}{QUALIFIED}step"),
                    )
                }
            })
            .collect()
    }

    pub(crate) fn seen_init_and_step(&self, main: &str) -> Vec<(String, String)> {
        let visible = self.visible(main);
        let action = |name: &str| {
            visible
                .iter()
                .find(|each| each.name == name)
                .is_some_and(|each| {
                    self.qualifier_of(each.id) == Some("action") && !self.takes_parameters(each.id)
                })
        };
        visible
            .iter()
            .filter_map(|each| each.name.strip_suffix(&format!("{QUALIFIED}init")))
            .map(|prefix| {
                (
                    format!("{prefix}{QUALIFIED}init"),
                    format!("{prefix}{QUALIFIED}step"),
                )
            })
            .filter(|(init, step)| action(init) && action(step))
            .collect()
    }

    pub(crate) fn imported_with_init_and_step(
        &self,
        main: &str,
        blocking: Option<&str>,
    ) -> Option<(&str, String, String)> {
        let links = &self.module(main)?.links;
        let blocking_first = links
            .iter()
            .filter(|link| Some(link.proto.as_str()) == blocking)
            .chain(
                links
                    .iter()
                    .filter(|link| Some(link.proto.as_str()) != blocking),
            );
        blocking_first
            .filter(|link| link.kind != "instance")
            .find_map(|link| {
                let module = self.module(&link.proto)?;
                let pair =
                    if in_module(module, "init").is_some() && in_module(module, "step").is_some() {
                        ("init".to_owned(), "step".to_owned())
                    } else {
                        self.imported_init_and_step(&link.proto)
                            .into_iter()
                            .next()?
                    };
                Some((module.name.as_str(), pair.0, pair.1))
            })
    }

    pub(crate) fn module_spot(&self, module: &str) -> Option<(&str, u32, u32)> {
        let (file, line, column) = self.spot_of(self.module(module)?.id?)?;
        Some((file, line.saturating_add(1), column.saturating_add(1)))
    }

    fn of_file<'a>(&'a self, file: &Path) -> impl Iterator<Item = &'a Names> + 'a {
        let wanted = std::fs::canonicalize(file).ok();
        self.modules.iter().filter(move |module| {
            module
                .file
                .and_then(|index| self.files.get(index))
                .is_some_and(|path| std::fs::canonicalize(path).ok() == wanted)
        })
    }

    pub(crate) fn modules_in(&self, file: &Path) -> Vec<Module<'_>> {
        self.of_file(file)
            .map(|module| Module {
                name: &module.name,
                doc: module.doc.as_deref(),
                constants: module.constants,
                id: module.id,
            })
            .collect()
    }

    pub(crate) fn marks_in(&self, file: &Path) -> Vec<Marked<'_>> {
        let mut found = Vec::new();
        for module in self.of_file(file) {
            let links = module.links.iter().filter_map(|link| {
                Some((
                    link.alias.clone().unwrap_or_else(|| link.proto.clone()),
                    link.id?,
                ))
            });
            let every: Vec<(String, u64)> = module.declared.iter().cloned().chain(links).collect();
            for (name, id) in &every {
                let Some(doc) = self.docs.get(id) else {
                    continue;
                };
                found.push(Marked {
                    name: name.clone(),
                    doc,
                    id: *id,
                    spot: self.spot_of(*id),
                });
            }
        }
        found
    }

    pub(crate) fn spot_of(&self, id: u64) -> Option<(&str, u32, u32)> {
        let (file, line, column) = self.at.get(&id)?;
        Some((self.files.get(*file)?.as_str(), *line, *column))
    }

    pub(crate) fn test_runs(&self, main: &str) -> Vec<String> {
        self.visible(main)
            .into_iter()
            .filter(|each| self.qualifier_of(each.id) == Some(RUN))
            .filter(|each| {
                each.name
                    .rsplit(QUALIFIED)
                    .next()
                    .is_some_and(|last| last.ends_with(TESTS_END_WITH))
            })
            .map(|each| each.name)
            .collect()
    }

    /// A module that `main` imports and that sees a run whose name ends in `Test` through an
    /// import of its own, which `quint test --main` does not play for `main`: the module, then
    /// the run as it writes it.
    pub(crate) fn deeper_test(&self, main: &str) -> Option<(&str, String)> {
        self.module(main)?
            .links
            .iter()
            .filter(|link| link.kind == "import")
            .find_map(|link| {
                let module = self.module(&link.proto)?;
                let run = self.test_runs(&link.proto).into_iter().next()?;
                Some((module.name.as_str(), run))
            })
    }

    pub(crate) fn imported(&self, main: &str) -> Vec<Imported<'_>> {
        self.module(main).map_or_else(Vec::new, |module| {
            module
                .seen
                .iter()
                .map(|seen| Imported {
                    proto: &seen.proto,
                    prefix: &seen.prefix,
                    written: seen.id.and_then(|id| {
                        let (start, end) = self.spans.get(&id)?;
                        let file = self.files.get(self.at.get(&id)?.0)?;
                        Some((file.as_str(), *start, *end))
                    }),
                })
                .collect()
        })
    }

    pub(crate) fn declares_any(&self, main: &str) -> bool {
        self.module(main)
            .is_some_and(|module| !module.declared.is_empty())
    }

    pub(crate) fn defined_in(&self, name: &str, main: &str) -> Option<(&str, &str)> {
        let id = self.seen_definition(name, main)?;
        self.modules.iter().find_map(|module| {
            module
                .declared
                .iter()
                .find(|(_, each)| *each == id)
                .map(|(declared, _)| (module.name.as_str(), declared.as_str()))
        })
    }

    fn seen_definition(&self, name: &str, main: &str) -> Option<u64> {
        self.visible(main)
            .into_iter()
            .find(|each| each.name == name)
            .map(|each| each.id)
            .or_else(|| self.definition(name, main))
    }

    pub(crate) fn sees_a_test(&self, main: &str) -> bool {
        !self.test_runs(main).is_empty()
    }

    pub(crate) fn may_be_a_setup(&self, main: &str) -> bool {
        self.module(main)
            .is_some_and(|module| module.has_an_instance)
    }

    /// Whether `main` imports a module whole by its own name, `import Spec.*`.
    pub(crate) fn imports_whole(&self, main: &str) -> bool {
        self.module(main).is_some_and(|module| {
            module.links.iter().any(|link| {
                link.kind == "import"
                    && link.alias.is_none()
                    && link.only.as_deref() == Some(EVERY_NAME)
            })
        })
    }

    /// Whether the check of `main` plays a run that a module it imports declares, which
    /// `quint compile` drops: one whose name ends in `Test`, or one `runs` names.
    pub(crate) fn plays_an_imported_run(&self, main: &str, runs: &Runs) -> bool {
        let Some(module) = self.module(main) else {
            return false;
        };
        self.visible(main).iter().any(|each| {
            self.qualifier_of(each.id) == Some(RUN)
                && !module.declared.iter().any(|(_, id)| *id == each.id)
                && runs.plays(&each.name, None)
        })
    }

    fn module(&self, name: &str) -> Option<&Names> {
        self.modules.iter().find(|module| module.name == name)
    }

    fn only_one(&self, name: &str) -> Option<u64> {
        let mut found = self
            .modules
            .iter()
            .filter_map(|module| in_module(module, name));
        let first = found.next()?;
        found.next().is_none().then_some(first)
    }

    fn definition(&self, definition: &str, main: &str) -> Option<u64> {
        let segments: Vec<&str> = definition.split(QUALIFIED).collect();
        let (name, qualifiers) = segments.split_last()?;
        let Some(qualifier) = qualifiers.last() else {
            return self
                .module(main)
                .and_then(|module| in_module(module, name))
                .or_else(|| self.only_one(name));
        };
        let named = self.module(qualifier).or_else(|| {
            let proto = self
                .modules
                .iter()
                .flat_map(|module| &module.instances)
                .find(|(alias, _)| alias == qualifier)
                .map(|(_, proto)| proto.as_str())?;
            self.module(proto)
        });
        named
            .and_then(|module| in_module(module, name))
            .or_else(|| self.only_one(name))
    }

    fn place(&self, located: &Located, main: &str) -> Option<(&str, u32, u32)> {
        let by_id = located.id.and_then(|id| self.at.get(&id));
        let spot = by_id.or_else(|| {
            let id = self.definition(located.definition.as_deref()?, main)?;
            self.at.get(&id)
        })?;
        let file = self.files.get(spot.0)?;
        Some((file, spot.1.saturating_add(1), spot.2.saturating_add(1)))
    }
}

#[derive(Deserialize)]
struct CompiledModules {
    #[serde(default)]
    modules: Vec<HeldModule>,
}

#[derive(Deserialize)]
struct HeldModule {
    #[serde(default)]
    name: Value,
    #[serde(default)]
    declarations: Vec<HeldDeclaration>,
}

#[derive(Deserialize)]
struct HeldDeclaration {
    #[serde(default)]
    name: Value,
    #[serde(default)]
    qualifier: Value,
}

fn runs_held(main: &str, compiled: &str) -> Vec<String> {
    let mut reader = serde_json::Deserializer::from_str(compiled);
    reader.disable_recursion_limit();
    let Ok(compiled) = CompiledModules::deserialize(&mut reader) else {
        return Vec::new();
    };
    if reader.end().is_err() {
        return Vec::new();
    }
    compiled
        .modules
        .iter()
        .filter(|each| each.name.as_str() == Some(main))
        .flat_map(|each| &each.declarations)
        .filter(|declaration| declaration.qualifier.as_str() == Some(RUN))
        .filter_map(|declaration| declaration.name.as_str())
        .map(str::to_owned)
        .collect()
}

fn in_module(module: &Names, name: &str) -> Option<u64> {
    module
        .declared
        .iter()
        .find(|(declared, _)| declared == name)
        .map(|(_, id)| *id)
}

pub(crate) fn place_all(
    located: Vec<Located>,
    places: &Places,
    main: &str,
    check: &Path,
    shown: &str,
) -> Vec<Problem> {
    let mut problems: Vec<Problem> = located
        .into_iter()
        .map(|each| {
            let mut problem = each.problem.clone();
            if let Some((file, line, column)) = places.place(&each, main) {
                problem.file = shown_in_folder(Path::new(file), check, shown);
                problem.line = line;
                problem.column = column;
            }
            problem
        })
        .collect();
    problems.sort_by(|first, second| {
        (first.file != shown, &first.file, first.place()).cmp(&(
            second.file != shown,
            &second.file,
            second.place(),
        ))
    });
    problems
}

#[cfg(test)]
mod tests {
    use super::Places;
    use earnest_diagnostics::{Place, Problem};
    use earnest_quint::Located;

    const PARSED: &str = r#"{"modules": [
        {"name": "Clock", "declarations": [
            {"kind": "var", "name": "time", "id": 1},
            {"kind": "def", "name": "step", "id": 2}]},
        {"name": "Large", "declarations": [
            {"kind": "instance", "qualifiedName": "C", "protoName": "Clock", "id": 3},
            {"kind": "def", "name": "step", "id": 4}]}]}"#;
    const MAP: &str = r#"{"sourceIndex": {"0": "clock.qnt"}, "map": {
        "1": [0, {"line": 2, "col": 2, "index": 0}, {"line": 2, "col": 9, "index": 0}],
        "2": [0, {"line": 4, "col": 2, "index": 0}, {"line": 4, "col": 9, "index": 0}],
        "4": [0, {"line": 9, "col": 2, "index": 0}, {"line": 9, "col": 9, "index": 0}],
        "7": [0, {"line": 5, "col": 20, "index": 0}, {"line": 5, "col": 29, "index": 0}]}}"#;

    fn located(id: Option<u64>, definition: Option<&str>) -> Located {
        Located::new(
            Problem::new("clock.qnt", Place { line: 1, column: 1 }, "`Rec`", "no"),
            id,
            definition,
        )
    }

    fn shapes(name: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tasks/quint/shapes/fixtures")
            .join(name);
        std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("{} can't be read: {error}", path.display()))
    }

    #[test]
    fn the_import_named_as_blocking_the_build_comes_before_the_others_that_hold_an_init() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tasks/quint/nested/other.qnt");
        let shown = path.to_string_lossy().into_owned();
        let places = crate::quint::parsed(&path, &shown).expect("the sample is read");
        let module = |blocking| {
            places
                .imported_with_init_and_step("CounterWitnesses", blocking)
                .map(|(module, init, step)| (module.to_owned(), init, step))
        };
        let pair = |module: &str, space: &str| {
            Some((
                module.to_owned(),
                format!("{space}::init"),
                format!("{space}::step"),
            ))
        };
        assert_eq!(module(None), pair("CounterOther", "D"), "the first import");
        assert_eq!(
            module(Some("CounterTest")),
            pair("CounterTest", "C"),
            "the import that blocks the build, though imported second"
        );
    }

    #[test]
    fn a_module_sees_exactly_the_values_quint_compile_accepts_for_every_import_shape() {
        let table: serde_json::Value =
            serde_json::from_str(&shapes("accepted.json")).expect("the table is JSON");
        let shapes_tried = table.as_object().expect("the table maps each shape");
        assert_eq!(shapes_tried.len(), 17, "every shape is tried");
        for (shape, quint) in shapes_tried {
            let places = Places::from_quint(
                &shapes(&format!("{shape}.parse.json")),
                &shapes(&format!("{shape}.sourcemap.json")),
            )
            .expect("the parse and the map are read");
            let mut seen: Vec<String> = places
                .visible("U")
                .into_iter()
                .filter(|each| places.qualifier_of(each.id) == Some("val"))
                .map(|each| each.name)
                .collect();
            seen.sort();
            let accepted: Vec<String> = quint["accepted"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|name| name.as_str().map(str::to_owned))
                .collect();
            if quint["compiles"] == true {
                assert_eq!(seen, accepted, "{shape}");
            } else {
                assert!(
                    accepted.is_empty(),
                    "{shape}: Quint compiles nothing, so its own error makes the check unreadable"
                );
            }
        }
    }

    #[test]
    fn a_problem_goes_to_its_id_else_to_the_definition_it_names_else_nowhere() {
        let places = Places::from_quint(PARSED, MAP).expect("the parse and the map are read");
        let cases = [
            (located(Some(7), Some("step")), Some(("clock.qnt", 6, 21))),
            (located(Some(900), Some("step")), Some(("clock.qnt", 10, 3))),
            (
                located(Some(900), Some("Large::C::step")),
                Some(("clock.qnt", 5, 3)),
            ),
            (
                located(None, Some("Small::Clock::time")),
                Some(("clock.qnt", 3, 3)),
            ),
            (located(None, Some("time")), Some(("clock.qnt", 3, 3))),
            (located(None, Some("nowhere")), None),
            (located(None, None), None),
        ];
        for (each, expected) in cases {
            assert_eq!(
                places.place(&each, "Large"),
                expected,
                "{:?} {:?}",
                each.id,
                each.definition
            );
        }
    }

    const SHAPES: &str = r#"{"modules": [
        {"name": "Spec", "declarations": [
            {"kind": "def", "qualifier": "run", "name": "specTest", "id": 1},
            {"kind": "def", "qualifier": "run", "name": "specOverTest", "id": 2},
            {"kind": "def", "qualifier": "action", "name": "stepTest", "id": 3}]},
        {"name": "OneName", "declarations": [
            {"kind": "import", "defName": "specTest", "protoName": "Spec", "id": 10}]},
        {"name": "TwiceAs", "declarations": [
            {"kind": "import", "defName": "specTest", "protoName": "Spec", "id": 20},
            {"kind": "import", "qualifiedName": "A", "protoName": "Spec", "id": 21}]},
        {"name": "Exporter", "declarations": [
            {"kind": "import", "qualifiedName": "S", "protoName": "Spec", "id": 30},
            {"kind": "export", "defName": "specTest", "protoName": "S", "id": 31}]},
        {"name": "ViaExport", "declarations": [
            {"kind": "import", "defName": "*", "protoName": "Exporter", "id": 40}]},
        {"name": "Deep", "declarations": [
            {"kind": "import", "defName": "*", "protoName": "OneName", "id": 50}]}]}"#;

    #[test]
    fn the_runs_not_played_are_those_quint_test_plays_through_each_import() {
        let places = Places::from_quint(SHAPES, r#"{"sourceIndex": {}, "map": {}}"#)
            .expect("the parse and the map are read");
        let compiled =
            |main: &str| format!(r#"{{"modules": [{{"name": "{main}", "declarations": []}}]}}"#);
        let cases = [
            ("OneName", vec!["specTest"]),
            (
                "TwiceAs",
                vec!["A::specOverTest", "A::specTest", "specTest"],
            ),
            (
                "Exporter",
                vec!["S::specOverTest", "S::specTest", "specTest"],
            ),
            ("ViaExport", vec!["specTest"]),
            ("Deep", vec![]),
        ];
        for (main, expected) in cases {
            assert_eq!(
                places.runs_not_played(main, &compiled(main)),
                expected,
                "{main}"
            );
        }
        let played = r#"{"modules": [{"name": "OneName", "declarations": [
            {"kind": "def", "qualifier": "run", "name": "specTest", "id": 1}]}]}"#;
        assert_eq!(
            places.runs_not_played("OneName", played),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_compiled_module_plays_the_runs_it_holds_that_quint_test_plays() {
        let places = Places::from_quint(SHAPES, r#"{"sourceIndex": {}, "map": {}}"#)
            .expect("the parse and the map are read");
        let holding = |main: &str| {
            format!(
                r#"{{"modules": [{{"name": "{main}", "declarations": [
                    {{"kind": "def", "qualifier": "run", "name": "specTest", "id": 1}},
                    {{"kind": "def", "qualifier": "run", "name": "specOverTest", "id": 2}}]}}]}}"#
            )
        };
        let only_spec_test = Some(vec!["specTest".to_owned()]);
        for main in ["OneName", "Exporter", "TwiceAs"] {
            assert_eq!(
                places.runs_played(main, &holding(main)),
                only_spec_test,
                "{main}"
            );
        }
        assert_eq!(places.runs_played("Spec", &holding("Spec")), None);
    }
}
