use super::layout::{Place, WORD_BITS};
use super::rank::Ranks;
use earnest_ir::{BagLayout, Bags, Coding, Layout, Placed, Slot};
use earnest_value::{Domain, Value};
use rustc_hash::FxHashMap;
use std::sync::Arc;

const MOST_LISTED_VALUES: u128 = 1 << 12;
const GROWN_BITS: u32 = 32;
const MOST_GROWN_VALUES: usize = 1 << GROWN_BITS;

#[derive(Clone, Debug, Default)]
pub(super) struct Dict {
    values: Vec<Value>,
    inside: Vec<bool>,
    codes: FxHashMap<Value, u64>,
}

impl Dict {
    fn add(&mut self, value: Value, domain: Option<&Domain>) -> Option<u64> {
        if self.values.len() >= MOST_GROWN_VALUES {
            return None;
        }
        let inside = domain.is_none_or(|domain| domain.contains(&value));
        let code = u64::try_from(self.values.len()).ok()?;
        self.codes.insert(value.clone(), code);
        self.values.push(value);
        self.inside.push(inside);
        Some(code)
    }
}

#[derive(Clone, Debug)]
pub(super) enum Kind {
    Int { low: i64, high: i64 },
    Bool,
    Listed(Dict),
    Ranked(Ranks),
    Flat(Layout),
    Bag { layout: BagLayout, bags: Arc<Bags> },
    Grown { dict: Dict, domain: Domain },
}

pub(super) const BAG_BITS: u32 = 32;

#[derive(Clone, Debug)]
pub(super) struct Codec {
    pub(super) place: Place,
    pub(super) kind: Kind,
}

fn bits_for(count: u128) -> u32 {
    if count <= 1 {
        0
    } else {
        (count - 1).bit_width()
    }
}

impl Codec {
    pub(super) fn kind_of(domain: &Domain) -> (Kind, u32) {
        match domain {
            Domain::Int { low, high } => (
                Kind::Int {
                    low: *low,
                    high: *high,
                },
                bits_for(domain.count()),
            ),
            Domain::Bool => (Kind::Bool, 1),
            _ if domain.count() <= MOST_LISTED_VALUES => {
                let mut dict = Dict::default();
                for value in domain.values() {
                    if domain.contains(&value) && !dict.codes.contains_key(&value) {
                        dict.add(value, None);
                    }
                }
                let bits = bits_for(u128::try_from(dict.values.len()).unwrap_or(u128::MAX));
                (Kind::Listed(dict), bits)
            }
            _ => match (Layout::of(domain), Ranks::of(domain)) {
                (Some(flat), _) => {
                    let bits = flat.bits();
                    (Kind::Flat(flat), bits)
                }
                (None, Some(ranks)) => {
                    let bits = bits_for(u128::from(ranks.count()));
                    (Kind::Ranked(ranks), bits)
                }
                (None, None) => (
                    Kind::Grown {
                        dict: Dict::default(),
                        domain: domain.clone(),
                    },
                    GROWN_BITS,
                ),
            },
        }
    }

    pub(super) fn code(&self, value: &Value) -> Option<u64> {
        match (&self.kind, value) {
            (Kind::Int { low, high }, Value::Int(number)) if low <= number && number <= high => {
                Some(number.abs_diff(*low))
            }
            (Kind::Bool, Value::Bool(truth)) => Some(u64::from(*truth)),
            (Kind::Listed(dict) | Kind::Grown { dict, .. }, found) => {
                dict.codes.get(found).copied()
            }
            (Kind::Ranked(ranks), found) => ranks.rank(found),
            (Kind::Int { .. } | Kind::Bool | Kind::Flat(_) | Kind::Bag { .. }, _) => None,
        }
    }

    pub(super) fn laid(&self) -> Option<Placed<'_>> {
        match &self.kind {
            Kind::Flat(layout) => Some(Placed::Laid {
                at: self.at(),
                layout,
            }),
            Kind::Bag { bags, .. } => Some(Placed::Bag {
                at: self.at(),
                bags,
            }),
            _ => None,
        }
    }

    fn at(&self) -> u32 {
        u32::try_from(self.place.word)
            .unwrap_or(u32::MAX)
            .saturating_mul(WORD_BITS)
            .saturating_add(self.place.shift)
    }

    /// Laid-out kinds stay in [`Codec::put_laid`], never inlined: inlined here, they cost
    /// every model on the general path 81 instructions a state in v0.3.0.
    #[inline]
    pub(super) fn put(&self, row: &mut [u64], value: &Value) -> bool {
        if matches!(self.kind, Kind::Flat(_) | Kind::Bag { .. }) {
            return self.put_laid(row, value);
        }
        let Some(code) = self.code(value) else {
            return false;
        };
        self.write(row, code);
        true
    }

    #[inline(never)]
    fn put_laid(&self, row: &mut [u64], value: &Value) -> bool {
        match &self.kind {
            Kind::Flat(flat) => flat.encode(value, row, self.at()),
            Kind::Bag { layout, bags } => {
                let Some(id) = layout.encode(value, bags) else {
                    return false;
                };
                self.write(row, u64::from(id));
                true
            }
            _ => false,
        }
    }

    /// Laid-out kinds stay in [`Codec::get_laid`], never inlined, as in [`Codec::put`].
    #[inline]
    pub(super) fn get(&self, row: &[u64]) -> Value {
        if matches!(self.kind, Kind::Flat(_) | Kind::Bag { .. }) {
            return self.get_laid(row);
        }
        self.value(self.read(row))
    }

    #[inline(never)]
    fn get_laid(&self, row: &[u64]) -> Value {
        match &self.kind {
            Kind::Flat(flat) => flat.decode(row, self.at()),
            Kind::Bag { layout, bags } => u32::try_from(self.read(row))
                .ok()
                .and_then(|id| layout.decode(id, bags))
                .unwrap_or(Value::Null),
            _ => Value::Null,
        }
    }

    pub(super) fn code_or_add(&mut self, value: &Value) -> Option<u64> {
        if let Some(code) = self.code(value) {
            return Some(code);
        }
        match &mut self.kind {
            Kind::Grown { dict, domain } => dict.add(value.clone(), Some(domain)),
            Kind::Int { .. }
            | Kind::Bool
            | Kind::Listed(_)
            | Kind::Ranked(_)
            | Kind::Flat(_)
            | Kind::Bag { .. } => None,
        }
    }

    pub(super) fn value(&self, code: u64) -> Value {
        match &self.kind {
            Kind::Int { low, .. } => low
                .checked_add_unsigned(code)
                .map_or(Value::Null, Value::Int),
            Kind::Bool => Value::Bool(code != 0),
            Kind::Listed(dict) | Kind::Grown { dict, .. } => usize::try_from(code)
                .ok()
                .and_then(|at| dict.values.get(at))
                .cloned()
                .unwrap_or(Value::Null),
            Kind::Ranked(ranks) => ranks.unrank(code).unwrap_or(Value::Null),
            Kind::Flat(_) | Kind::Bag { .. } => Value::Null,
        }
    }

    pub(super) fn read_into(&self, row: &[u64], slot: &mut Value) {
        let code = self.read(row);
        match (&self.kind, slot) {
            (Kind::Int { low, .. }, Value::Int(number))
                if low.checked_add_unsigned(code).is_some() =>
            {
                *number = low.saturating_add_unsigned(code);
            }
            (Kind::Bool, Value::Bool(truth)) => *truth = code != 0,
            (Kind::Flat(_) | Kind::Bag { .. }, slot) => *slot = self.get(row),
            (_, slot) => *slot = self.value(code),
        }
    }

    pub(super) fn slot(&self) -> Option<Slot> {
        let coding = match &self.kind {
            Kind::Int { low, high } => Coding::Whole {
                lowest: *low,
                highest: *high,
            },
            Kind::Bool => Coding::Truth,
            Kind::Listed(dict) => Coding::Listed(dict.values.clone()),
            Kind::Ranked(_) | Kind::Flat(_) | Kind::Bag { .. } | Kind::Grown { .. } => return None,
        };
        Some(Slot {
            word: self.place.word,
            shift: self.place.shift,
            width: self.place.mask.trailing_ones(),
            coding,
        })
    }

    pub(super) fn inside(&self, code: u64) -> bool {
        match &self.kind {
            Kind::Grown { dict, .. } => usize::try_from(code)
                .ok()
                .and_then(|at| dict.inside.get(at))
                .copied()
                .unwrap_or(false),
            Kind::Int { .. }
            | Kind::Bool
            | Kind::Listed(_)
            | Kind::Ranked(_)
            | Kind::Flat(_)
            | Kind::Bag { .. } => true,
        }
    }

    pub(super) fn span(&self) -> (u32, u32) {
        (self.at(), self.storage().1)
    }

    pub(super) fn read(&self, row: &[u64]) -> u64 {
        self.place.read(row)
    }

    pub(super) fn write(&self, row: &mut [u64], code: u64) {
        self.place.write(row, code);
    }

    pub(super) fn storage(&self) -> (crate::packing::FieldStorage, u32) {
        use crate::packing::FieldStorage;
        match &self.kind {
            Kind::Int { .. } => (FieldStorage::PackedInt, self.place.mask.trailing_ones()),
            Kind::Bool => (FieldStorage::PackedBool, 1),
            Kind::Listed(_) => (FieldStorage::Listed, self.place.mask.trailing_ones()),
            Kind::Ranked(_) => (FieldStorage::Ranked, self.place.mask.trailing_ones()),
            Kind::Flat(flat) => (FieldStorage::Flat, flat.bits()),
            Kind::Bag { .. } => (FieldStorage::Bag, BAG_BITS),
            Kind::Grown { .. } => (FieldStorage::Grown, GROWN_BITS),
        }
    }
}
