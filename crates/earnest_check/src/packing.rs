use crate::expand::{FromRows, Move};
use crate::store::{Lookup, Store};
use earnest_ir::{Expression, MapOperator, Math, Model, Operator, SequenceOperator, SetOperator};
use earnest_value::{Domain, Symbols, Value};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

/// How one field of a state is stored inside a packed state row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum FieldStorage {
    /// Stored directly as an offset whole number in fixed bits.
    PackedInt,
    /// Stored directly as a single bit.
    PackedBool,
    /// Stored as an index into a fixed table of every value in the domain.
    Listed,
    /// Stored inline in fixed bits using a flat structural layout.
    Flat,
    /// Stored as an exact combinatorial rank over a finite collection domain.
    Ranked,
    /// Stored as a 32-bit handle into an interned fixed-shape bag table.
    Bag,
    /// Stored as a 32-bit handle into a growing dictionary on the general path.
    Grown,
}

impl FieldStorage {
    /// The short lowercase name printed for this storage kind in text reports.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::PackedInt => "packed-int",
            Self::PackedBool => "packed-bool",
            Self::Listed => "listed",
            Self::Flat => "flat",
            Self::Ranked => "ranked",
            Self::Bag => "bag",
            Self::Grown => "grown",
        }
    }
}

/// How many actions of a model run directly on packed rows, on the flat machine, or on decoded values.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionPacking {
    /// Total actions compiled for the model.
    pub total: usize,
    /// Actions whose guards and updates run directly on packed row words.
    pub packed: usize,
    /// Actions whose guards and updates run on the flat bytecode machine over packed rows.
    pub flat: usize,
    /// Actions that decode state values on the general path.
    pub general: usize,
}

/// The inferred or declared domain and row storage of a single state field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldPacking {
    /// Field name as written in the model.
    pub name: String,
    /// Compact description of the domain the field's values are stored in, which starts with
    /// `guessed` when the reader proved no bound and the search stores them in a guessed range.
    pub domain: String,
    /// How the state store encodes values of this field.
    pub storage: FieldStorage,
    /// Number of bits the field occupies in a packed state row.
    pub bits: u32,
    /// Why a finite bound or packed layout is missing: the field falls back to open or grown
    /// storage, or its `domain` starts with `guessed` and the reason names the update with no bound.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Summary of every field's domain, storage encoding, and whether actions run on packed rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Packing {
    /// Whether every state field uses fixed packed storage without a growing dictionary.
    #[serde(rename = "packedStorage")]
    pub packed_storage: bool,
    /// Number of 64-bit words per packed state row.
    #[serde(rename = "rowWords")]
    pub row_words: usize,
    /// Whether every action runs on packed rows or the flat machine rather than decoding values.
    #[serde(rename = "packedActions")]
    pub packed_actions: bool,
    /// Breakdown of actions across packed-row, flat-machine, and general execution paths.
    pub actions: ActionPacking,
    /// Per-field domain and storage details in declaration order.
    pub fields: Vec<FieldPacking>,
}

/// Reports the inferred domains, storage encoding, and packed-row action coverage for `model`.
#[must_use]
pub fn packing(model: &Model) -> Packing {
    let store = Store::new(&model.fields, 1, Lookup::Presence);
    let field_slots = store.slots();
    let moves = Move::all(model, store.layout(), &field_slots);
    let from_rows = FromRows::of(model, &store, &field_slots, &moves);
    let mut packed = 0_usize;
    let mut flat = 0_usize;
    let mut general = 0_usize;
    for (position, planned) in moves.iter().enumerate() {
        if planned.uses_packed_row() {
            packed += 1;
        } else if from_rows.uses_flat_action(position) {
            flat += 1;
        } else {
            general += 1;
        }
    }
    let fields = model
        .fields
        .iter()
        .enumerate()
        .map(|(position, field)| {
            let (storage, bits) = store
                .field_encoding(position)
                .unwrap_or((FieldStorage::Grown, 0));
            let reason = missing_bound_reason(model, position, &field.domain, storage);
            let domain = format_domain(field.stored(), &model.symbols);
            FieldPacking {
                name: field.name.clone(),
                domain: if field.guess.is_some() {
                    format!("guessed {domain}")
                } else {
                    domain
                },
                storage,
                bits,
                reason,
            }
        })
        .collect();
    let packed_storage = store.is_packed();
    let packed_actions = packed_storage && general == 0;
    Packing {
        packed_storage,
        row_words: store.layout().words(),
        packed_actions,
        actions: ActionPacking {
            total: moves.len(),
            packed,
            flat,
            general,
        },
        fields,
    }
}

fn format_domain(domain: &Domain, symbols: &Symbols) -> String {
    match domain {
        Domain::Bool => "bool".to_owned(),
        Domain::Int { low, high } => format!("int({low}..={high})"),
        Domain::OneOf(values) => format!("oneOf({})", values.len()),
        Domain::Optional(inner) => format!("optional({})", format_domain(inner, symbols)),
        Domain::Record(fields) => {
            let parts: Vec<String> = fields
                .iter()
                .map(|(name, inner)| {
                    format!("{}: {}", symbols.name(*name), format_domain(inner, symbols))
                })
                .collect();
            format!("record{{{}}}", parts.join(", "))
        }
        Domain::Set(item) => format!("set({})", format_domain(item, symbols)),
        Domain::Map(key, value) => format!(
            "map({} -> {})",
            format_domain(key, symbols),
            format_domain(value, symbols)
        ),
        Domain::Sequence { item, max } => {
            format!("list({}, len <= {max})", format_domain(item, symbols))
        }
        Domain::Any => "any".to_owned(),
        _ => "other".to_owned(),
    }
}

fn contains_any(domain: &Domain) -> bool {
    match domain {
        Domain::Any => true,
        Domain::Optional(inner) | Domain::Set(inner) | Domain::Sequence { item: inner, .. } => {
            contains_any(inner)
        }
        Domain::Map(key, value) => contains_any(key) || contains_any(value),
        Domain::Record(fields) => fields.iter().any(|(_, inner)| contains_any(inner)),
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UpdateCause {
    Fold,
    SequenceGrowth,
    IntGrowth,
    SetGrowth,
    MapGrowth,
}

fn update_cause(expression: &Expression) -> Option<UpdateCause> {
    Causes::default().of(expression)
}

#[derive(Default)]
struct Causes<'e> {
    bound: Vec<(usize, &'e Expression)>,
    found: FxHashMap<*const Expression, Option<UpdateCause>>,
}

impl<'e> Causes<'e> {
    fn of(&mut self, expression: &'e Expression) -> Option<UpdateCause> {
        match expression {
            Expression::Fold { .. } => Some(UpdateCause::Fold),
            Expression::Apply(
                Operator::Sequence(SequenceOperator::Push | SequenceOperator::Concat),
                _,
            ) => Some(UpdateCause::SequenceGrowth),
            Expression::Apply(
                Operator::Math(Math::Add | Math::Subtract | Math::Multiply) | Operator::Power,
                _,
            ) => Some(UpdateCause::IntGrowth),
            Expression::Apply(Operator::Set(SetOperator::Add | SetOperator::Union), _)
            | Expression::SetOf(_) => Some(UpdateCause::SetGrowth),
            Expression::Apply(
                Operator::Map(MapOperator::Set | MapOperator::Replace | MapOperator::Once),
                _,
            )
            | Expression::MapOf(_) => Some(UpdateCause::MapGrowth),
            Expression::And(left, right) | Expression::Or(left, right) => {
                self.of(left).or_else(|| self.of(right))
            }
            Expression::Choose(condition, then_branch, else_branch) => self
                .of(condition)
                .or_else(|| self.of(then_branch))
                .or_else(|| self.of(else_branch)),
            Expression::Bind { slot, value, body } if reads_slot(body, *slot) => {
                self.bound.push((*slot, value));
                let found = self.of(body);
                self.bound.pop();
                found
            }
            Expression::Bind { value, body, .. } => self.of(value).or_else(|| self.of(body)),
            Expression::Local(read) => {
                let at = self.bound.iter().rposition(|(slot, _)| slot == read)?;
                let (_, value) = self.bound[at];
                if let Some(found) = self.found.get(&std::ptr::from_ref(value)) {
                    return *found;
                }
                let inner = self.bound.split_off(at);
                let found = match value {
                    Expression::Choose(test, held, otherwise)
                        if **otherwise == Expression::SetOf(Vec::new()) =>
                    {
                        self.of(test).or_else(|| self.of(held))
                    }
                    _ => self.of(value),
                };
                self.bound.extend(inner);
                self.found.insert(std::ptr::from_ref(value), found);
                found
            }
            Expression::Apply(_, arguments) | Expression::SequenceOf(arguments) => {
                arguments.iter().find_map(|argument| self.of(argument))
            }
            Expression::Record(fields) => fields.iter().find_map(|(_, inner)| self.of(inner)),
            Expression::With(base, changes) => self
                .of(base)
                .or_else(|| changes.iter().find_map(|(_, inner)| self.of(inner))),
            Expression::Get(inner, _) => self.of(inner),
            Expression::Sweep { source, body, .. } => self.of(source).or_else(|| self.of(body)),
            _ => None,
        }
    }
}

fn reads_slot(expression: &Expression, slot: usize) -> bool {
    if *expression == Expression::Local(slot) {
        return true;
    }
    let mut found = false;
    expression.each_part(&mut |part| found = found || reads_slot(part, slot));
    found
}

fn missing_bound_reason(
    model: &Model,
    position: usize,
    domain: &Domain,
    storage: FieldStorage,
) -> Option<String> {
    if !contains_any(domain) {
        return (storage == FieldStorage::Grown)
            .then(|| "finite domain exceeds flat, ranked, and bag layout limits".to_owned());
    }
    let field = model.fields.get(position)?;
    if field.starts.is_empty() {
        return Some("no start values".to_owned());
    }
    let mut updated_by: Option<&str> = None;
    let mut found_cause: Option<UpdateCause> = None;
    let mut open_input = false;
    let unbounded_in = field.guess.as_ref().and_then(|guess| guess.unbounded_in);
    let named = model
        .actions
        .iter()
        .enumerate()
        .filter(|(at, _)| unbounded_in.is_none_or(|only| only == *at))
        .map(|(_, action)| action);
    for action in named {
        let Some(Some(code)) = action.updates.get(position) else {
            continue;
        };
        updated_by.get_or_insert(&action.id);
        if action
            .inputs
            .iter()
            .any(|input| input.values.is_empty() && input.domain == Domain::Any)
        {
            open_input = true;
        }
        if found_cause.is_none() {
            found_cause = update_cause(code.expression());
        }
    }
    let detail = match found_cause {
        Some(UpdateCause::Fold) => "fold update has no finite bound",
        Some(UpdateCause::SequenceGrowth) => "list length has no finite upper bound",
        Some(UpdateCause::IntGrowth) => "integer update has no closing bound",
        Some(UpdateCause::SetGrowth) => "set elements have no finite bound",
        Some(UpdateCause::MapGrowth) => "map keys or values have no finite bound",
        None if open_input => "updated from an unbounded input",
        None if field
            .starts
            .iter()
            .any(|value| matches!(value, Value::Str(_))) =>
        {
            "text values have no finite bound"
        }
        None => "no finite bound inferred",
    };
    Some(match updated_by {
        Some(action) => format!("{detail} (in `{action}`)"),
        None => detail.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::{FieldStorage, UpdateCause, packing, update_cause};
    use earnest_ir::{
        Action, Code, Expression, Field, Math, Model, Operator, Order, Runs, Shelf, View,
    };
    use earnest_value::{Domain, Symbols, Value};

    fn counter_model(domain: Domain, guard: Expression) -> Model {
        let mut symbols = Symbols::default();
        let symbol = symbols.intern("x");
        Model {
            name: "Counter".to_owned(),
            file: "counter.qnt".to_owned(),
            line: 1,
            symbols,
            fields: vec![Field {
                name: "x".to_owned(),
                symbol,
                domain,
                starts: vec![Value::Int(0)],
                guess: None,
            }],
            actions: vec![Action {
                id: "step".to_owned(),
                label: "step".to_owned(),
                line: 1,
                inputs: Vec::new(),
                guard: Code::new(guard),
                updates: vec![Some(Code::new(Expression::Apply(
                    Operator::Math(Math::Add),
                    vec![Expression::Field(0), Expression::Const(Value::Int(1))],
                )))],
                slots: 0,
            }],
            rules: Vec::new(),
            ends: Vec::new(),
            view: View::default(),
            runs: Runs::default(),
        }
    }

    #[test]
    fn packed_int_model_reports_packed_storage_and_actions() {
        let model = counter_model(
            Domain::Int {
                low: 0,
                high: 999_999,
            },
            Expression::Apply(
                Operator::Order(Order::Less),
                vec![Expression::Field(0), Expression::Const(Value::Int(999_999))],
            ),
        );
        let report = packing(&model);
        assert!(report.packed_storage);
        assert!(report.packed_actions);
        assert_eq!(report.actions.packed, 1);
        assert_eq!(report.actions.general, 0);
        assert_eq!(report.fields.len(), 1);
        assert_eq!(report.fields[0].domain, "int(0..=999999)");
        assert_eq!(report.fields[0].storage, FieldStorage::PackedInt);
        assert_eq!(report.fields[0].bits, 20);
        assert_eq!(report.fields[0].reason, None);
    }

    #[test]
    fn unbounded_int_model_reports_grown_storage_and_reason() {
        let model = counter_model(Domain::Any, Expression::Const(Value::Bool(true)));
        let report = packing(&model);
        assert!(!report.packed_storage);
        assert!(!report.packed_actions);
        assert_eq!(report.actions.general, 1);
        assert_eq!(report.fields[0].domain, "any");
        assert_eq!(report.fields[0].storage, FieldStorage::Grown);
        assert_eq!(
            report.fields[0].reason.as_deref(),
            Some("integer update has no closing bound (in `step`)")
        );
    }

    #[test]
    fn a_bound_value_counts_where_the_body_reads_it_as_if_written_there() {
        let total = Expression::Fold {
            shelf: Shelf::Set,
            source: Box::new(Expression::Field(0)),
            start: Box::new(Expression::Const(Value::Int(0))),
            total: 1,
            item: 2,
            body: Box::new(Expression::Local(1)),
        };
        let grown = |read: Expression| {
            Expression::Apply(
                Operator::Math(Math::Add),
                vec![
                    Expression::Field(0),
                    Expression::Apply(Operator::Math(Math::Multiply), vec![read.clone(), read]),
                ],
            )
        };
        let bound = Expression::Bind {
            slot: 0,
            value: Box::new(total.clone()),
            body: Box::new(grown(Expression::Local(0))),
        };
        assert_eq!(update_cause(&grown(total)), Some(UpdateCause::IntGrowth));
        assert_eq!(update_cause(&bound), Some(UpdateCause::IntGrowth));
    }

    #[test]
    fn a_chain_of_bound_values_each_read_three_times_is_searched_once_per_value() {
        const LEVELS: usize = 40;
        let read_three_times = |slot| {
            Expression::Choose(
                Box::new(Expression::Apply(
                    Operator::Equal,
                    vec![Expression::Local(slot), Expression::Const(Value::Int(0))],
                )),
                Box::new(Expression::Local(slot)),
                Box::new(Expression::Local(slot)),
            )
        };
        let chain = (1..LEVELS)
            .rev()
            .fold(read_three_times(LEVELS - 1), |body, slot| {
                Expression::Bind {
                    slot,
                    value: Box::new(read_three_times(slot - 1)),
                    body: Box::new(body),
                }
            });
        assert_eq!(update_cause(&chain), None);
    }
}
