mod codec;
mod index;
mod layout;
mod level;
mod rank;
mod rows;

use codec::{Codec, Kind};
use earnest_ir::{BagLayout, Bags, Field, Slot};
use earnest_value::{Domain, Value};
use index::{Claim, Index};
pub(crate) use index::{Found, Lookup, SHARD_COUNT, shard_of};
pub(crate) use layout::{RangeSlot, RowLayout, hash_words};
use layout::{WORD_BITS, mask_of};
use level::Level;
pub(crate) use level::{Fresh, Spread};
use rows::{Parents, Rows};
use rustc_hash::FxHashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Placed {
    Known(Found),
    New(usize),
    Full,
}

#[derive(Debug)]
pub(crate) struct Store {
    codecs: Vec<Codec>,
    layout: RowLayout,
    rows: Rows,
    parents: Parents,
    count: usize,
    index: Index,
    grown: Vec<usize>,
    guessed: Vec<Option<Domain>>,
    wide: FxHashMap<usize, Box<[Value]>>,
    wide_ids: FxHashMap<Box<[Value]>, usize>,
}

#[derive(Debug)]
pub(crate) struct Decoder {
    codecs: Vec<Codec>,
}

impl Decoder {
    pub(crate) fn decode(&self, row: &[u64], values: &mut Vec<Value>) {
        decode(&self.codecs, row, values);
    }
}

fn decode(codecs: &[Codec], row: &[u64], values: &mut Vec<Value>) {
    if values.len() == codecs.len() {
        for (codec, slot) in codecs.iter().zip(values.iter_mut()) {
            codec.read_into(row, slot);
        }
    } else {
        values.clear();
        values.extend(codecs.iter().map(|codec| codec.get(row)));
    }
}

impl Store {
    pub(crate) fn new(fields: &[Field], most: usize, lookup: Lookup) -> Self {
        let domains: Vec<&Domain> = fields.iter().map(Field::stored).collect();
        let bags = Arc::new(Bags::default());
        let kinds: Vec<(Kind, u32)> = domains
            .iter()
            .map(|domain| match Codec::kind_of(domain) {
                (Kind::Grown { dict, domain }, width) => match BagLayout::of(&domain) {
                    Some(layout) => (
                        Kind::Bag {
                            layout,
                            bags: Arc::clone(&bags),
                        },
                        codec::BAG_BITS,
                    ),
                    None => (Kind::Grown { dict, domain }, width),
                },
                other => other,
            })
            .collect();
        let widths: Vec<u32> = kinds.iter().map(|(_, width)| *width).collect();
        let layout = RowLayout::of(&domains, &widths);
        let codecs: Vec<Codec> = kinds
            .into_iter()
            .enumerate()
            .filter_map(|(position, (kind, _))| {
                Some(Codec {
                    place: layout.place(position)?,
                    kind,
                })
            })
            .collect();
        let grown = codecs
            .iter()
            .enumerate()
            .filter(|(_, codec)| matches!(codec.kind, Kind::Grown { .. }))
            .map(|(position, _)| position)
            .collect();
        let guessed = fields
            .iter()
            .map(|field| field.guess.is_some().then(|| field.domain.clone()))
            .collect();
        Self {
            grown,
            guessed,
            codecs,
            rows: Rows::new(layout.stride()),
            index: Index::new(layout.stride(), most, lookup),
            layout,
            parents: Parents::for_up_to(most),
            count: 0,
            wide: FxHashMap::default(),
            wide_ids: FxHashMap::default(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.count
    }

    pub(crate) fn layout(&self) -> &RowLayout {
        &self.layout
    }

    fn wide_state(&self, id: usize) -> Option<&[Value]> {
        if self.wide.is_empty() {
            return None;
        }
        self.wide.get(&id).map(AsRef::as_ref)
    }

    pub(crate) fn parent(&self, id: usize) -> Option<usize> {
        self.parents.get(id)
    }

    pub(crate) fn state(&self, id: usize) -> Vec<Value> {
        let mut values = Vec::with_capacity(self.codecs.len());
        self.read_values(id, &mut Vec::new(), &mut values);
        values
    }

    pub(crate) fn slots(&self) -> Vec<Option<Slot>> {
        self.codecs.iter().map(Codec::slot).collect()
    }

    pub(crate) fn laid(&self) -> Vec<Option<earnest_ir::Placed<'_>>> {
        self.codecs.iter().map(Codec::laid).collect()
    }

    pub(crate) fn placed<'s>(
        &'s self,
        slots: &'s [Option<Slot>],
    ) -> Vec<Option<earnest_ir::Placed<'s>>> {
        slots
            .iter()
            .zip(self.laid())
            .map(|(slot, laid)| match slot {
                Some(slot) => Some(earnest_ir::Placed::Slot(slot)),
                None => laid,
            })
            .collect()
    }

    pub(crate) fn decoder(&self) -> Option<Decoder> {
        self.grown.is_empty().then(|| Decoder {
            codecs: self.codecs.clone(),
        })
    }

    pub(crate) fn is_packed(&self) -> bool {
        self.grown.is_empty()
    }

    pub(crate) fn field_encoding(
        &self,
        position: usize,
    ) -> Option<(crate::packing::FieldStorage, u32)> {
        self.codecs.get(position).map(Codec::storage)
    }

    pub(crate) fn values_of(&self, row: &[u64]) -> Box<[Value]> {
        self.codecs.iter().map(|codec| codec.get(row)).collect()
    }

    pub(crate) fn read_state(
        &self,
        id: usize,
        row: &mut Vec<u64>,
        values: &mut Vec<Value>,
    ) -> bool {
        if !self.grown.is_empty() {
            return self.read_values(id, row, values);
        }
        row.clear();
        values.clear();
        if id >= self.count {
            return false;
        }
        if let Some(full) = self.wide_state(id) {
            values.extend(full.iter().cloned());
            return false;
        }
        self.rows.unpack(id, row, self.layout.words());
        true
    }

    pub(crate) fn read_values(
        &self,
        id: usize,
        row: &mut Vec<u64>,
        values: &mut Vec<Value>,
    ) -> bool {
        row.clear();
        if id >= self.count {
            values.clear();
            return false;
        }
        if let Some(full) = self.wide_state(id) {
            values.clear();
            values.extend(full.iter().cloned());
            return false;
        }
        self.rows.unpack(id, row, self.layout.words());
        decode(&self.codecs, row, values);
        true
    }

    pub(crate) fn same_in(&self, first: usize, second: usize, fields: &[usize]) -> bool {
        if self.wide_state(first).is_some() || self.wide_state(second).is_some() {
            let (first, second) = (self.state(first), self.state(second));
            return fields
                .iter()
                .all(|field| first.get(*field) == second.get(*field));
        }
        fields.iter().all(|field| {
            self.codecs.get(*field).is_none_or(|codec| {
                let (mut at, width) = codec.span();
                let end = at.saturating_add(width);
                while at < end {
                    let shift = at % WORD_BITS;
                    let taken = (WORD_BITS - shift).min(end - at);
                    let word = usize::try_from(at / WORD_BITS).unwrap_or(usize::MAX);
                    let differs = self.rows.word(first, word) ^ self.rows.word(second, word);
                    if differs.checked_shr(shift).unwrap_or(0) & mask_of(taken) != 0 {
                        return false;
                    }
                    at = at.saturating_add(taken);
                }
                true
            })
        })
    }

    pub(crate) fn outside(&self, id: usize, row: &[u64], fields: &[Field]) -> Option<usize> {
        if let Some(full) = self.wide_state(id) {
            return fields
                .iter()
                .zip(full.iter())
                .position(|(field, value)| !field.domain.contains(value));
        }
        self.grown.iter().copied().find(|position| {
            self.codecs
                .get(*position)
                .is_some_and(|codec| !codec.inside(codec.read(row)))
        })?;
        self.outside_guessed(row)
    }

    #[inline(never)]
    fn outside_guessed(&self, row: &[u64]) -> Option<usize> {
        self.grown.iter().copied().find(|position| {
            self.codecs.get(*position).is_some_and(|codec| {
                !codec.inside(codec.read(row))
                    && !self
                        .guessed
                        .get(*position)
                        .and_then(Option::as_ref)
                        .is_some_and(|domain| domain.contains(&codec.get(row)))
            })
        })
    }

    pub(crate) fn encode_update(&self, row: &mut [u64], position: usize, value: &Value) -> bool {
        if let (Some(slot), Value::Int(number)) = (self.layout.number(position), value) {
            return slot.write(row, *number);
        }
        self.codecs
            .get(position)
            .is_some_and(|codec| codec.put(row, value))
    }

    pub(crate) fn encode(&self, values: &[Value], row: &mut Vec<u64>) -> bool {
        row.clear();
        row.resize(self.layout.words(), 0);
        values.len() == self.codecs.len()
            && values
                .iter()
                .enumerate()
                .all(|(position, value)| self.encode_update(row, position, value))
    }

    fn encode_or_add(&mut self, values: &[Value], row: &mut Vec<u64>) -> bool {
        row.clear();
        row.resize(self.layout.words(), 0);
        values.len() == self.codecs.len()
            && self.codecs.iter_mut().zip(values).all(|(codec, value)| {
                if codec.put(row, value) {
                    return true;
                }
                let Some(code) = codec.code_or_add(value) else {
                    return false;
                };
                codec.write(row, code);
                true
            })
    }

    pub(crate) fn find_values(&self, values: &[Value]) -> Option<usize> {
        self.wide_ids.get(values).copied()
    }

    pub(crate) fn find(&self, row: &[u64], hash: u64) -> Option<Found> {
        self.index.find(&self.rows, row, hash)
    }

    pub(crate) fn place(
        &mut self,
        row: &[u64],
        hash: u64,
        parent: Option<usize>,
        most: usize,
    ) -> Placed {
        let id = Some(self.count).filter(|count| *count < most);
        match self.index.claim(&self.rows, row, hash, id) {
            Claim::Known(found) => Placed::Known(found),
            Claim::Full => Placed::Full,
            Claim::New => {
                self.rows.push(row);
                self.parents.push(parent);
                self.count += 1;
                Placed::New(self.count - 1)
            }
        }
    }

    pub(crate) fn place_level(
        &mut self,
        parts: &[Fresh<'_>],
        spread: &dyn Spread,
        most: usize,
    ) -> Option<usize> {
        let at = Level {
            parts,
            spread,
            words: self.layout.words(),
            count: self.count,
            most,
        };
        let placed = self
            .index
            .place_level(&mut self.rows, &mut self.parents, at)?;
        self.count += placed;
        Some(placed)
    }

    pub(crate) fn place_values(
        &mut self,
        values: Box<[Value]>,
        parent: Option<usize>,
        most: usize,
    ) -> Placed {
        let mut row = Vec::with_capacity(self.layout.words());
        if self.encode_or_add(&values, &mut row) {
            let hash = hash_words(&row);
            return self.place(&row, hash, parent, most);
        }
        if let Some(id) = self.wide_ids.get(&values) {
            return Placed::Known(Found { id: Some(*id) });
        }
        if self.count >= most {
            return Placed::Full;
        }
        let id = self.count;
        self.rows.grow(1);
        self.parents.push(parent);
        self.wide.insert(id, values.clone());
        self.wide_ids.insert(values, id);
        self.count += 1;
        Placed::New(id)
    }

    pub(crate) fn close(&mut self) {
        self.index = Index::new(self.layout.stride(), 0, Lookup::Presence);
    }

    pub(crate) fn truncate(&mut self, kept: usize) {
        if kept >= self.count {
            return;
        }
        let filed: Vec<usize> = (kept..self.count)
            .filter(|id| !self.wide.contains_key(id))
            .collect();
        self.index
            .forget(&self.rows, kept, &filed, self.layout.words());
        self.count = kept;
        self.rows.truncate(kept);
        self.parents.truncate(kept);
        self.wide.retain(|id, _| *id < kept);
        self.wide_ids.retain(|_, id| *id < kept);
    }
}

#[cfg(test)]
mod tests {
    use super::{Codec, Lookup, Placed, Store, hash_words};
    use crate::packing::FieldStorage;
    use earnest_ir::Field;
    use earnest_value::{Domain, Symbols, Value};
    use std::collections::BTreeSet;

    fn fields(highest: i64) -> Vec<Field> {
        let mut symbols = Symbols::default();
        ["a", "b"]
            .iter()
            .map(|name| Field {
                name: (*name).to_owned(),
                symbol: symbols.intern(name),
                domain: Domain::Int {
                    low: 0,
                    high: highest,
                },
                starts: vec![Value::Int(0)],
                guess: None,
            })
            .collect()
    }

    fn row(store: &Store, first: i64, second: i64) -> Vec<u64> {
        let mut row = Vec::new();
        assert!(
            store.encode(&[Value::Int(first), Value::Int(second)], &mut row),
            "both in the domain"
        );
        row
    }

    #[test]
    fn every_kind_of_index_tells_known_rows_from_new_ones_and_forgets_what_is_cut() {
        for highest in [9, 1 << 20, 1 << 40] {
            for lookup in [Lookup::Id, Lookup::Presence] {
                let case = format!("highest {highest}, {lookup:?}");
                let mut store = Store::new(&fields(highest), 100, lookup);
                for (first, second) in [(1, 2), (2, 1), (highest, highest)] {
                    let row = row(&store, first, second);
                    let hash = hash_words(&row);
                    assert!(
                        matches!(store.place(&row, hash, None, 100), Placed::New(_)),
                        "{case}"
                    );
                }
                let again = row(&store, 2, 1);
                let hash = hash_words(&again);
                let Placed::Known(found) = store.place(&again, hash, None, 100) else {
                    panic!("{case}: a row met before is known");
                };
                if lookup == Lookup::Id {
                    assert_eq!(found.id, Some(1), "{case}");
                }
                store.truncate(1);
                assert!(store.find(&again, hash).is_none(), "{case}: cut away");
                let first = row(&store, 1, 2);
                let first_hash = hash_words(&first);
                assert!(store.find(&first, first_hash).is_some(), "{case}: kept");
                assert_eq!(store.state(0), [Value::Int(1), Value::Int(2)], "{case}");
            }
        }
    }

    fn numbers(items: &[i64]) -> Value {
        Value::set(
            items
                .iter()
                .copied()
                .map(Value::Int)
                .collect::<BTreeSet<_>>(),
        )
    }

    #[test]
    fn fields_wider_than_a_word_and_sets_kept_by_number_are_the_same_only_when_equal() {
        let mut symbols = Symbols::default();
        let (count, items) = (symbols.intern("count"), symbols.intern("items"));
        let mut field = |name: &str, domain: Domain| Field {
            name: name.to_owned(),
            symbol: symbols.intern(name),
            domain,
            starts: Vec::new(),
            guess: None,
        };
        let numbers_up_to = |high: i64| Box::new(Domain::Int { low: 0, high });
        let fields = vec![
            field("small", Domain::Int { low: 0, high: 9 }),
            field(
                "wide",
                Domain::Record(vec![
                    (count, Domain::Int { low: 0, high: 999 }),
                    (items, Domain::Set(numbers_up_to(63))),
                ]),
            ),
            field("bag", Domain::Set(numbers_up_to(99))),
        ];
        let mut store = Store::new(&fields, 100, Lookup::Id);
        let kinds: Vec<_> = store.codecs.iter().map(Codec::storage).collect();
        assert!(
            matches!(
                kinds.as_slice(),
                [_, (FieldStorage::Flat, 74), (FieldStorage::Bag, _)]
            ),
            "{kinds:?}"
        );
        for (position, codec) in store.codecs.iter().enumerate() {
            let (at, width) = codec.span();
            assert_eq!(
                store.layout.bits_of(position),
                Some((usize::try_from(at).expect("small"), width)),
                "bits_of gives the whole span of field {position}"
            );
        }
        let state = |small: i64, wide_count: i64, wide_items: &[i64], bag: &[i64]| {
            vec![
                Value::Int(small),
                Value::record(vec![
                    (count, Value::Int(wide_count)),
                    (items, numbers(wide_items)),
                ]),
                numbers(bag),
            ]
        };
        let states = [
            state(1, 5, &[0, 63], &[2, 90]),
            state(2, 5, &[0, 63], &[2, 90]),
            state(1, 5, &[0], &[2, 90]),
            state(1, 6, &[0, 63], &[2, 90]),
            state(1, 5, &[0, 63], &[2, 91]),
        ];
        for values in &states {
            let mut row = Vec::new();
            assert!(store.encode(values, &mut row), "in the domains");
            let hash = hash_words(&row);
            assert!(matches!(store.place(&row, hash, None, 100), Placed::New(_)));
        }
        let (wide, bag) = (1, 2);
        assert!(
            store.same_in(0, 1, &[wide, bag]),
            "only the small field moved"
        );
        assert!(!store.same_in(0, 1, &[0]), "the small field moved");
        assert!(
            !store.same_in(0, 2, &[wide]),
            "the last item of the wide field"
        );
        assert!(store.same_in(0, 2, &[0, bag]), "all but the wide field");
        assert!(!store.same_in(0, 3, &[wide]), "the count of the wide field");
        assert!(!store.same_in(0, 4, &[bag]), "a set kept by its number");
        assert!(store.same_in(0, 4, &[0, wide]), "all but the bag");
    }
}
