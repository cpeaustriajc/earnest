use super::flat_type::{Atoms, FlatType, Recipe, explode_known, implode, recipe, type_of};
use earnest_value::{Domain, Value};
use rustc_hash::{FxHashMap, FxHasher};
use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};

const SHARDS: usize = 64;
const SHARD_BITS: u32 = 6;
const LOCAL_BITS: u32 = 26;
const LOCAL_MASK: u32 = (1 << LOCAL_BITS) - 1;
const FEWEST_ITEMS: u128 = 65;

/// The sets a search has met of a field whose items are too many for one bit each, each
/// kept once and named by a number of 32 bits that a packed row holds in its place.
///
/// The empty set is number 0. Threads may add and read sets at the same time.
#[derive(Debug)]
pub struct Bags {
    shards: Box<[Shard]>,
}

#[derive(Debug, Default)]
#[repr(align(128))]
struct Shard {
    lists: Mutex<Lists>,
}

#[derive(Debug, Default)]
struct Lists {
    items: Vec<u64>,
    spans: Vec<(usize, usize)>,
    ids: FxHashMap<Box<[u64]>, u32>,
}

impl Default for Bags {
    fn default() -> Self {
        let shards: Box<[Shard]> = (0..SHARDS).map(|_| Shard::default()).collect();
        if let Some(first) = shards.first() {
            let mut lists = first.lists.lock().unwrap_or_else(PoisonError::into_inner);
            lists.spans.push((0, 0));
        }
        Self { shards }
    }
}

impl Bags {
    /// The number of the set of these item codes, given in increasing order without repeats,
    /// adding the set when it is new. `None` when a shard holds as many sets as it can name.
    pub fn intern(&self, items: &[u64]) -> Option<u32> {
        if items.is_empty() {
            return Some(0);
        }
        let mut hasher = FxHasher::default();
        items.hash(&mut hasher);
        let shard_at = usize::try_from(hasher.finish() >> (u64::BITS - SHARD_BITS)).ok()?;
        let shard = self.shards.get(shard_at)?;
        let mut lists = shard.lists.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(id) = lists.ids.get(items) {
            return Some(*id);
        }
        let local = u32::try_from(lists.spans.len()).ok()?;
        if local > LOCAL_MASK {
            return None;
        }
        let id = (u32::try_from(shard_at).ok()? << LOCAL_BITS) | local;
        let start = lists.items.len();
        lists.items.extend_from_slice(items);
        lists.spans.push((start, items.len()));
        lists.ids.insert(items.into(), id);
        Some(id)
    }

    /// Appends the item codes of set `id` to `out`. False when no set has that number.
    pub fn items(&self, id: u32, out: &mut Vec<u64>) -> bool {
        let shard_at = usize::try_from(id >> LOCAL_BITS).unwrap_or(usize::MAX);
        let local = usize::try_from(id & LOCAL_MASK).unwrap_or(usize::MAX);
        let Some(shard) = self.shards.get(shard_at) else {
            return false;
        };
        let lists = shard.lists.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((start, len)) = lists.spans.get(local).copied() else {
            return false;
        };
        match lists.items.get(start..start.saturating_add(len)) {
            Some(found) => {
                out.extend_from_slice(found);
                true
            }
            None => false,
        }
    }
}

#[derive(Debug)]
pub(super) struct BagSpace {
    pub(super) domain: Domain,
    pub(super) item: FlatType,
    pub(super) recipe: Recipe,
}

impl PartialEq for BagSpace {
    fn eq(&self, other: &Self) -> bool {
        self.domain == other.domain
    }
}

impl Eq for BagSpace {}

pub(super) fn bag_space(domain: &Domain, atoms: &mut Atoms) -> Option<Arc<BagSpace>> {
    let Domain::Set(item) = domain else {
        return None;
    };
    let count = item.count();
    if !(FEWEST_ITEMS..=u128::from(u32::MAX)).contains(&count) {
        return None;
    }
    let value_type = type_of(item, atoms)?;
    let recipe = recipe(item, &value_type, atoms)?;
    Some(Arc::new(BagSpace {
        domain: (**item).clone(),
        item: value_type,
        recipe,
    }))
}

/// How a set of more than 64 possible items is held: by the number [`Bags`] gives it, with
/// each item named by its rank among all possible items in the order of [`Value`], so that a
/// set's item codes in increasing order are its items in its own order.
#[derive(Clone, Debug)]
pub struct BagLayout {
    space: Arc<BagSpace>,
    atoms: Atoms,
}

impl BagLayout {
    /// The layout of `domain`, when it is a set whose items are more than 64 and at most
    /// `u32::MAX`, all records, optional values, numbers, booleans and listed values.
    #[must_use]
    pub fn of(domain: &Domain) -> Option<Self> {
        let mut atoms = Atoms::default();
        let space = bag_space(domain, &mut atoms)?;
        Some(Self { space, atoms })
    }

    /// The number of `value` in `bags`, adding it when it is new. `None` when it is not a value
    /// of the domain.
    pub fn encode(&self, value: &Value, bags: &Bags) -> Option<u32> {
        let Value::Set(found) = value else {
            return None;
        };
        let mut codes = Vec::with_capacity(found.len());
        let mut regs = Vec::with_capacity(self.space.item.width());
        for each in found.iter() {
            regs.clear();
            explode_known(&self.space.item, each, &self.atoms, &mut regs)?;
            codes.push(u64::from(self.space.recipe.rank(&regs, 0)?));
        }
        codes.sort_unstable();
        codes.dedup();
        bags.intern(&codes)
    }

    /// The set numbered `id` in `bags`, or `None` when there is no such set.
    #[must_use]
    pub fn decode(&self, id: u32, bags: &Bags) -> Option<Value> {
        let mut codes = Vec::new();
        if !bags.items(id, &mut codes) {
            return None;
        }
        let mut items = BTreeSet::new();
        let mut regs = vec![0; self.space.item.width()];
        for code in codes {
            self.space
                .recipe
                .unrank(u32::try_from(code).ok()?, &mut regs, 0)?;
            items.insert(implode(&self.space.item, &regs, 0, &self.atoms)?);
        }
        Some(Value::Set(Arc::new(items)))
    }
}
