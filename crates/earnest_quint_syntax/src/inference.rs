mod application;
mod generator;
mod printing;
mod signatures;
mod simplification;
mod solver;
mod special;
mod substitution;
#[cfg(test)]
mod tests;
mod value;

use crate::effects::{Schemes, TypePass};
use crate::files::Parsed;
use crate::ids::Ids;
use crate::inference::application::Resolver;
use crate::inference::generator::Inferrer;
use crate::inference::printing::{ErrorTree, error_text, scheme_text};
use crate::inference::signatures::Scheme;
use crate::inference::solver::{Context, Table};
use crate::inference::value::{Memo, Value};
use crate::json::Json;
use crate::names::{Entry, Raised};
use crate::problem::Problem;
use std::collections::BTreeMap;

const TYPE_ERROR: &str = "QNT000";

pub(crate) fn printed_type(written: &Json) -> String {
    printing::type_text(&Value::of(written))
}

/// A type as the checks after inference need it: whether it is `bool`, and the scheme as Quint's
/// `typeSchemeToString` prints it (`∀ t0, r0 . ...`, variables renamed in order).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Printed {
    pub(crate) boolean: bool,
    pub(crate) scheme: Scheme,
}

#[cfg(test)]
impl Printed {
    pub(crate) fn of_kind(kind: &str) -> Self {
        Self {
            boolean: kind == "bool",
            scheme: Scheme::plain(Value::object(vec![("kind", Value::text(kind))])),
        }
    }
}

impl Printed {
    /// The scheme as Quint's `typeSchemeToString` prints it, written when asked: few checks
    /// print a type, and a file's types can be large.
    pub(crate) fn text(&self) -> String {
        scheme_text(&self.scheme)
    }
}

/// What Quint's type passes leave, module by module in phase 2's order.
#[derive(Debug)]
pub(crate) struct TypeResults {
    /// The `types` table as `quint typecheck` writes it.
    pub(crate) table: Json,
    /// Each id inference gave a type, with that type printed.
    pub(crate) printed: BTreeMap<u64, Printed>,
    /// The type errors of each module, by its index, in the order Quint raised them; a module
    /// lists only the errors that are new in it (Quint's list repeats the earlier ones).
    pub(crate) errors: Vec<(usize, Raised)>,
    /// The type application errors, kept apart: Quint lists them after the module's effect
    /// errors. Those of the name table's own entries belong to the first module.
    pub(crate) application_errors: Vec<(usize, Raised)>,
    /// Each module's declarations with their type applications resolved, as `quint typecheck`
    /// writes them in `modules`.
    pub(crate) declarations: Vec<Vec<Json>>,
    /// The name table with its type applications resolved, as `quint typecheck` writes it.
    pub(crate) resolved_table: Vec<(u64, Json)>,
    /// The exception Quint's type checker throws, and the id it was working on when known.
    pub(crate) crash: Option<(String, Option<u64>)>,
    /// The most rounds one application of a substitution took to settle.
    pub(crate) rounds: usize,
    /// The deepest nesting of applications of a substitution.
    pub(crate) depth: usize,
    /// The most type nodes the types inference gave ids held at once, counted as the types
    /// table holds them.
    pub(crate) nodes: usize,
    /// The bound on type nodes, when inference stopped for passing it.
    pub(crate) too_large: Option<usize>,
}

/// The most type nodes the types of one file may hold, counted as the text the types table is
/// written as (a type held by many ids counts once for each): earnest's guard on memory, not a
/// rule of Quint's, which Quint 0.33.1 does not have. The front end stores each type once, so its
/// own memory follows the text it writes; the bound is set by what the CLI's readers need for
/// that text, the largest round count at which `earnest verify` stays under 4 GiB on a `match` of
/// n cases (6n² + 25n + 16 nodes): 910 cases are read, 911 refused.
pub(crate) const TYPE_NODE_LIMIT: usize = 5_000_000;

fn raised(id: u64, error: &ErrorTree) -> Raised {
    Raised {
        code: TYPE_ERROR,
        message: error_text(error),
        reference: Some(id),
    }
}

fn scheme_of(written: &Json, memo: &mut Memo) -> Scheme {
    let names = |key: &str| match written.get(key) {
        Some(Json::List(names)) => names
            .iter()
            .filter_map(|name| match name {
                Json::Text(name) => Some(name.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    Scheme {
        types: names("typeVariables"),
        rows: names("rowVariables"),
        value: written
            .get("type")
            .map_or(Value::Undefined, |written| Value::of_shared(written, memo)),
    }
}

fn crash_on_bounds(context: &Context, results: &TypeResults) {
    if substitution::too_deep_to_unify() {
        context.crash(format!(
            "Maximum call stack size exceeded: these types are nested more than {} deep, deeper than earnest reads",
            substitution::UNIFY_LIMIT
        ));
    }
    if results.depth > substitution::DEPTH_LIMIT {
        context.crash(format!(
            "Maximum call stack size exceeded: a type here is nested more than {} deep, deeper than earnest reads",
            substitution::DEPTH_LIMIT
        ));
    }
    if results.rounds > substitution::ROUND_LIMIT {
        context.crash(format!(
            "the types of this file could not be settled: a substitution was still changing after {} rounds, where Quint would run out of stack",
            substitution::ROUND_LIMIT
        ));
    }
}

fn analyze(
    table: Vec<(u64, Json)>,
    modules: &[&[Json]],
    previous: BTreeMap<u64, Scheme>,
) -> TypeResults {
    analyze_within(table, modules, previous, TYPE_NODE_LIMIT)
}

/// [`analyze`], stopping all type work once the types given ids hold more than `node_limit`
/// type nodes.
pub(crate) fn analyze_within(
    table: Vec<(u64, Json)>,
    modules: &[&[Json]],
    previous: BTreeMap<u64, Scheme>,
    node_limit: usize,
) -> TypeResults {
    substitution::start_counting_rounds();
    let mut lookup = Table::default();
    for (id, entry) in table {
        lookup.set(id, Value::of(&entry));
    }
    let mut context = Context::new(lookup);
    let mut resolver = Resolver::default();
    resolver.resolve_table(&mut context);
    let mut modules_resolved = Vec::new();
    for declarations in modules {
        let declarations: Vec<Value> = declarations
            .iter()
            .map(|declaration| resolver.declaration(&context, &Value::of(declaration)))
            .collect();
        modules_resolved.push((declarations, resolver.errors.entries.len()));
    }
    let mut inferrer = Inferrer::with_types(&context, previous);
    inferrer.node_limit = node_limit;
    let mut results = TypeResults {
        table: Json::Null,
        printed: BTreeMap::new(),
        errors: Vec::new(),
        application_errors: Vec::new(),
        declarations: Vec::new(),
        resolved_table: Vec::new(),
        crash: None,
        rounds: 0,
        depth: 0,
        nodes: 0,
        too_large: None,
    };
    let (mut seen_errors, mut seen_applications) = (0, 0);
    for (index, (declarations, applications)) in modules_resolved.iter().enumerate() {
        inferrer.infer(declarations);
        for (id, error) in &inferrer.errors.entries[seen_errors..] {
            results.errors.push((index, raised(*id, error)));
        }
        seen_errors = inferrer.errors.entries.len();
        for (id, error) in &resolver.errors.entries[seen_applications..*applications] {
            results.application_errors.push((index, raised(*id, error)));
        }
        seen_applications = *applications;
    }
    results.nodes = inferrer.most_nodes;
    if inferrer.most_nodes > node_limit {
        results.too_large = Some(node_limit);
        results.crash = Some((format!("more than {node_limit} type nodes"), None));
        results.table = Json::Object(Vec::new());
        drop(inferrer);
        written_resolved(&mut results, modules_resolved, context.table);
        return results;
    }
    results.rounds = substitution::most_rounds();
    results.depth = substitution::deepest();
    crash_on_bounds(&context, &results);
    results.crash = context
        .crashed()
        .map(|message| (message, inferrer.crash_place));
    results.printed = inferrer
        .types
        .iter()
        .map(|(id, scheme)| {
            (
                *id,
                Printed {
                    boolean: scheme.value.kind() == "bool",
                    scheme: scheme.clone(),
                },
            )
        })
        .collect();
    let mut memo = Memo::default();
    results.table = Json::Object(
        inferrer
            .types
            .iter()
            .map(|(id, scheme)| {
                let names = |names: &[String]| {
                    Json::List(names.iter().map(|name| Json::text(name)).collect())
                };
                (
                    id.to_string(),
                    Json::object(vec![
                        ("typeVariables", names(&scheme.types)),
                        ("rowVariables", names(&scheme.rows)),
                        ("type", scheme.value.to_shared_json(&mut memo)),
                    ]),
                )
            })
            .collect(),
    );
    drop(inferrer);
    written_resolved(&mut results, modules_resolved, context.table);
    results
}

fn written_resolved(
    results: &mut TypeResults,
    modules_resolved: Vec<(Vec<Value>, usize)>,
    table: Table,
) {
    results.declarations = modules_resolved
        .into_iter()
        .map(|(declarations, _)| {
            declarations
                .into_iter()
                .map(|declaration| declaration.to_json())
                .collect()
        })
        .collect();
    results.resolved_table = table
        .into_sorted()
        .into_iter()
        .map(|(id, entry)| (id, entry.to_json()))
        .collect();
}

pub(crate) fn types_of_added(
    table: Vec<(u64, Json)>,
    types: &Json,
    declarations: &[Json],
) -> TypeResults {
    let mut memo = Memo::default();
    let previous = match types {
        Json::Object(entries) => entries
            .iter()
            .filter_map(|(id, scheme)| id.parse().ok().map(|id| (id, scheme_of(scheme, &mut memo))))
            .collect(),
        _ => BTreeMap::new(),
    };
    analyze(table, &[declarations], previous)
}

pub(crate) fn declarations(module: &Json) -> &[Json] {
    match module.get("declarations") {
        Some(Json::List(declarations)) => declarations,
        _ => &[],
    }
}

/// Quint's type passes on every module of a file, as `quint typecheck` runs them.
pub(crate) fn types_of(parsed: &Parsed) -> TypeResults {
    let modules: Vec<&[Json]> = parsed.modules().iter().map(declarations).collect();
    analyze(parsed.table_in_order(), &modules, BTreeMap::new())
}

fn placed(ids: &Ids, code: &str, message: String, id: Option<u64>) -> Problem {
    match id.and_then(|id| ids.place(id)) {
        Some(place) => Problem::coded(
            code,
            message,
            place.start.line,
            usize::try_from(place.start.column).unwrap_or(0),
        )
        .in_source(ids.source_name(place.source)),
        None => Problem {
            code: code.to_owned(),
            message,
            source: ids.source_name(0).to_owned(),
            line: 0,
            column: 0,
        },
    }
}

impl Parsed {
    /// The `types` table `quint typecheck --out` writes: for the id of every expression, every
    /// parameter, every operator and every constant and variable of every module read, its type
    /// scheme, `typeVariables` and `rowVariables` before `type`, keys in numeric order. The
    /// names of type variables are Quint's own (`_t0`, `t_x_12`, `tail__t3`, ...).
    ///
    /// # Errors
    ///
    /// The first type error Quint reports, `QNT000` with its explanation, at the place of the
    /// id Quint names (`line` 0 when that id has no place in the source map). `unreadable` when
    /// Quint's type checker throws on this file, with the exception's message, at the place of
    /// the type it was simplifying when that is known and at `line` 0 otherwise.
    pub fn types(&self) -> Result<Json, Problem> {
        crate::stack::on_own_large_stack(|| self.types_here())?
    }

    fn types_here(&self) -> Result<Json, Problem> {
        let results = types_of(self);
        let ids = self.ids();
        first_problem(ids, &results).map_or(Ok(results.table), Err)
    }

    /// The types of definitions added to this file's modules after their types were checked, as
    /// `quint compile` checks the definitions its flattener adds (`analyzeInc`): Quint's type
    /// passes run on `declarations` alone, with a fresh type application resolver over `table`
    /// and an inferrer that starts from `types` with its own counter of fresh names (`_t0`
    /// again). `table` is the name table of the modules with the definitions added, its entries
    /// in the order Quint's name resolver inserts them (that order decides fresh names and which
    /// sum type a variant is found in); `types` is a `types` table as [`Parsed::types`] gives it.
    /// The result is `types` with the added definitions' types.
    ///
    /// # Errors
    ///
    /// As [`Parsed::types`], placed by this file's source map.
    pub fn types_of_added(
        &self,
        table: &[(u64, Json)],
        types: &Json,
        declarations: &[Json],
    ) -> Result<Json, Problem> {
        crate::stack::on_own_large_stack(|| {
            let results = types_of_added(table.to_vec(), types, declarations);
            first_problem(self.ids(), &results).map_or(Ok(results.table), Err)
        })?
    }
}

/// A `types` table with the id of each copy given the scheme of the id it was copied from, as
/// `quint compile`'s flattener gives the ids it copies: `copies` holds (new id, old id) pairs.
pub fn types_with_copies(types: &Json, copies: &[(u64, u64)]) -> Json {
    crate::effects::effects_with_copies(types, copies)
}

impl Parsed {
    /// The whole of what `quint typecheck --out` writes for a file it accepts: `stage`,
    /// `warnings`, the modules and the name table with type applications resolved, `types`,
    /// `effects` and `errors`, keys in Quint's order.
    ///
    /// # Errors
    ///
    /// Quint's first error across its type, effect, type application, mode, multiple update and
    /// nondet passes, in the order Quint lists them, at the place Quint gives; `unreadable` where
    /// Quint's type or effect passes throw.
    pub fn typecheck(&self) -> Result<Json, Problem> {
        crate::stack::on_own_large_stack(|| self.typecheck_here())?
    }

    pub(crate) fn typecheck_here(&self) -> Result<Json, Problem> {
        self.typecheck_with_schemes().map(|(output, _)| output)
    }

    pub(crate) fn typecheck_with_schemes(&self) -> Result<(Json, Schemes), Problem> {
        let results = types_of(self);
        if let Some(problem) = results
            .crash
            .as_ref()
            .and_then(|_| first_problem(self.ids(), &results))
        {
            return Err(problem);
        }
        let modules: Vec<Json> = self
            .modules()
            .iter()
            .zip(results.declarations)
            .map(|(module, mut declarations)| match module {
                Json::Object(fields) => Json::Object(
                    fields
                        .iter()
                        .map(|(key, value)| {
                            if key == "declarations" {
                                (key.clone(), Json::List(std::mem::take(&mut declarations)))
                            } else {
                                (key.clone(), value.clone())
                            }
                        })
                        .collect(),
                ),
                other => other.clone(),
            })
            .collect();
        let mut aside: BTreeMap<u64, Json> = BTreeMap::new();
        let mut pass = TypePass {
            types: results.printed.into_iter().collect(),
            errors: results.errors,
            application_errors: results.application_errors,
            modules: Some(modules),
            table: Some(
                results
                    .resolved_table
                    .into_iter()
                    .map(|(id, mut entry)| {
                        if let Json::Object(fields) = &mut entry {
                            return (id, Entry::of_fields(std::mem::take(fields)));
                        }
                        let read = Entry::of(&entry);
                        aside.insert(id, entry);
                        (id, read)
                    })
                    .collect(),
            ),
        };
        let (effects, schemes) = self.analyzed_with_schemes(&pass)?;
        let modules = pass.modules.take().unwrap_or_default();
        let table = pass.table.take().unwrap_or_default();
        drop(pass);
        let output = Json::object(vec![
            ("stage", Json::text("typechecking")),
            ("warnings", Json::List(Vec::new())),
            ("modules", Json::List(modules)),
            (
                "table",
                Json::Object(
                    table
                        .into_iter()
                        .map(|(id, entry)| {
                            let written = aside.remove(&id).unwrap_or_else(|| entry.into_written());
                            (id.to_string(), written)
                        })
                        .collect(),
                ),
            ),
            ("types", results.table),
            ("effects", effects),
            ("errors", Json::List(Vec::new())),
        ]);
        Ok((output, schemes))
    }
}

fn first_problem(ids: &Ids, results: &TypeResults) -> Option<Problem> {
    if let Some(limit) = results.too_large {
        return Some(placed(
            ids,
            "unreadable",
            format!(
                "the types of this file hold more than {limit} type nodes ({} counted when type work stopped), more than earnest keeps in memory: this is earnest's guard on memory, not a rule of Quint's",
                results.nodes
            ),
            None,
        ));
    }
    if let Some((message, id)) = &results.crash {
        return Some(placed(
            ids,
            "unreadable",
            format!(
                "Quint 0.33.1 stops with an internal error here when it typechecks the file: \
                 {message}"
            ),
            *id,
        ));
    }
    let first_module = |errors: &[(usize, Raised)]| errors.first().map(|(index, _)| *index);
    let first = match (
        first_module(&results.errors),
        first_module(&results.application_errors),
    ) {
        (Some(types), Some(applications)) if applications < types => {
            results.application_errors.first()
        }
        (Some(_), _) => results.errors.first(),
        (None, _) => results.application_errors.first(),
    };
    first.map(|(_, error)| placed(ids, error.code, error.message.clone(), error.reference))
}
