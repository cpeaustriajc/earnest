use crate::layout::Keys;
use earnest_value::{Domain, Symbol, Value};
use rustc_hash::FxHashMap;
use std::collections::BTreeSet;
use std::sync::Arc;

const MOST_SET_ITEMS: usize = 64;
const MOST_MAP_KEYS: usize = 256;

#[derive(Clone, Debug)]
pub(super) struct Space {
    pub(super) keys: Keys,
    pub(super) item: Ty,
    pub(super) recipe: Recipe,
    pub(super) exploded: Vec<i64>,
}

impl PartialEq for Space {
    fn eq(&self, other: &Self) -> bool {
        self.keys.domain == other.keys.domain
    }
}

impl Eq for Space {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Ty {
    Bool,
    Int,
    Atom,
    Opt(Box<Ty>),
    Record(Vec<(Symbol, Ty)>),
    Set(Arc<Space>),
    Map(Arc<Space>, Box<Ty>),
    Seq(Box<Ty>, usize),
    Bag(Arc<super::bags::BagSpace>),
}

impl Ty {
    pub(super) fn width(&self) -> usize {
        match self {
            Self::Bool | Self::Int | Self::Atom | Self::Set(_) | Self::Bag(_) => 1,
            Self::Opt(inner) => inner.width().saturating_add(1),
            Self::Record(fields) => fields
                .iter()
                .fold(0_usize, |sum, (_, inner)| sum.saturating_add(inner.width())),
            Self::Map(space, value) => space
                .keys
                .values
                .len()
                .saturating_mul(value.width().saturating_add(1)),
            Self::Seq(item, most) => most.saturating_mul(item.width()).saturating_add(1),
        }
    }

    pub(super) fn field(&self, name: Symbol) -> Option<(usize, &Self)> {
        let Self::Record(fields) = self else {
            return None;
        };
        let mut at = 0_usize;
        for (each, inner) in fields {
            if *each == name {
                return Some((at, inner));
            }
            at = at.saturating_add(inner.width());
        }
        None
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Atoms {
    of_symbol: FxHashMap<Symbol, i64>,
    symbols: Vec<Symbol>,
}

impl Atoms {
    pub(super) fn of(&mut self, symbol: Symbol) -> i64 {
        if let Some(found) = self.of_symbol.get(&symbol) {
            return *found;
        }
        let next = i64::try_from(self.symbols.len()).unwrap_or(i64::MAX);
        self.of_symbol.insert(symbol, next);
        self.symbols.push(symbol);
        next
    }

    fn known(&self, symbol: Symbol) -> Option<i64> {
        self.of_symbol.get(&symbol).copied()
    }

    fn symbol(&self, atom: i64) -> Option<Symbol> {
        self.symbols.get(usize::try_from(atom).ok()?).copied()
    }
}

pub(super) fn explode_known(
    ty: &Ty,
    value: &Value,
    atoms: &Atoms,
    out: &mut Vec<i64>,
) -> Option<()> {
    match (ty, value) {
        (Ty::Bool, Value::Bool(flag)) => out.push(i64::from(*flag)),
        (Ty::Int, Value::Int(number)) => out.push(*number),
        (Ty::Atom, Value::Str(symbol)) => out.push(atoms.known(*symbol)?),
        (Ty::Opt(_), Value::Null) => out.resize(out.len().saturating_add(ty.width()), 0),
        (Ty::Opt(inner), found) => {
            out.push(1);
            explode_known(inner, found, atoms, out)?;
        }
        (Ty::Record(fields), Value::Record(found)) => {
            if fields.len() != found.len() {
                return None;
            }
            for ((name, inner), (found_name, each)) in fields.iter().zip(found.iter()) {
                if name != found_name {
                    return None;
                }
                explode_known(inner, each, atoms, out)?;
            }
        }
        _ => return None,
    }
    Some(())
}

pub(super) fn implode(ty: &Ty, regs: &[i64], at: usize, atoms: &Atoms) -> Option<Value> {
    let found = *regs.get(at)?;
    Some(match ty {
        Ty::Bool => Value::Bool(found != 0),
        Ty::Int => Value::Int(found),
        Ty::Atom => Value::Str(atoms.symbol(found)?),
        Ty::Opt(inner) => {
            if found == 0 {
                Value::Null
            } else {
                implode(inner, regs, at.checked_add(1)?, atoms)?
            }
        }
        Ty::Record(fields) => {
            let mut built = Vec::with_capacity(fields.len());
            let mut offset = at;
            for (name, inner) in fields {
                built.push((*name, implode(inner, regs, offset, atoms)?));
                offset = offset.checked_add(inner.width())?;
            }
            Value::record(built)
        }
        _ => return None,
    })
}

#[derive(Clone, Debug)]
pub(super) enum Recipe {
    Truth,
    Whole { lowest: i64, count: u32 },
    Table(FxHashMap<i64, u32>, Vec<i64>),
    Optional(Box<Recipe>, usize),
    Record(Vec<(usize, Recipe, u32)>),
}

impl Recipe {
    pub(super) fn rank(&self, regs: &[i64], at: usize) -> Option<u32> {
        let found = *regs.get(at)?;
        match self {
            Self::Truth => u32::try_from(found).ok().filter(|rank| *rank <= 1),
            Self::Whole { lowest, count } => {
                let rank = u32::try_from(found.checked_sub(*lowest)?).ok()?;
                (rank < *count).then_some(rank)
            }
            Self::Table(ranks, _) => ranks.get(&found).copied(),
            Self::Optional(inner, _) => {
                if found == 0 {
                    Some(0)
                } else {
                    inner.rank(regs, at.checked_add(1)?)?.checked_add(1)
                }
            }
            Self::Record(fields) => {
                fields
                    .iter()
                    .try_fold(0_u32, |rank, (offset, inner, count)| {
                        rank.checked_mul(*count)?
                            .checked_add(inner.rank(regs, at.checked_add(*offset)?)?)
                    })
            }
        }
    }

    pub(super) fn unrank(&self, rank: u32, regs: &mut [i64], at: usize) -> Option<()> {
        match self {
            Self::Truth => *regs.get_mut(at)? = i64::from(rank),
            Self::Whole { lowest, .. } => {
                *regs.get_mut(at)? = lowest.checked_add(i64::from(rank))?;
            }
            Self::Table(_, values) => {
                *regs.get_mut(at)? = *values.get(usize::try_from(rank).ok()?)?;
            }
            Self::Optional(inner, width) => match rank.checked_sub(1) {
                None => regs.get_mut(at..at.checked_add(*width)?)?.fill(0),
                Some(within) => {
                    *regs.get_mut(at)? = 1;
                    inner.unrank(within, regs, at.checked_add(1)?)?;
                }
            },
            Self::Record(fields) => {
                let mut left = rank;
                for (offset, inner, count) in fields.iter().rev() {
                    inner.unrank(left.checked_rem(*count)?, regs, at.checked_add(*offset)?)?;
                    left = left.checked_div(*count)?;
                }
            }
        }
        Some(())
    }
}

pub(super) fn recipe(domain: &Domain, ty: &Ty, atoms: &mut Atoms) -> Option<Recipe> {
    Some(match (domain, ty) {
        (Domain::Bool, Ty::Bool) => Recipe::Truth,
        (Domain::Int { low, high }, Ty::Int) if low <= high => Recipe::Whole {
            lowest: *low,
            count: u32::try_from(domain.count()).ok()?,
        },
        (Domain::OneOf(values), _) => {
            let mut sorted = values.clone();
            sorted.sort();
            sorted.dedup();
            let mut ranks = FxHashMap::default();
            let mut regs = Vec::with_capacity(sorted.len());
            for (rank, value) in (0_u32..).zip(&sorted) {
                let reg = scalar(ty, value, atoms)?;
                ranks.entry(reg).or_insert(rank);
                regs.push(reg);
            }
            Recipe::Table(ranks, regs)
        }
        (Domain::Optional(inner), Ty::Opt(inner_ty)) => {
            Recipe::Optional(Box::new(recipe(inner, inner_ty, atoms)?), ty.width())
        }
        (Domain::Record(fields), Ty::Record(typed)) => {
            if fields.len() != typed.len() {
                return None;
            }
            Recipe::Record(
                typed
                    .iter()
                    .map(|(name, inner_ty)| {
                        let (offset, _) = ty.field(*name)?;
                        let (_, inner) = fields.iter().find(|(field, _)| field == name)?;
                        let count = u32::try_from(distinct(inner)?).ok()?;
                        Some((offset, recipe(inner, inner_ty, atoms)?, count))
                    })
                    .collect::<Option<_>>()?,
            )
        }
        _ => return None,
    })
}

fn distinct(domain: &Domain) -> Option<u128> {
    match domain {
        Domain::OneOf(values) => {
            let mut sorted = values.clone();
            sorted.sort();
            sorted.dedup();
            u128::try_from(sorted.len()).ok()
        }
        Domain::Optional(inner) => distinct(inner)?.checked_add(1),
        Domain::Record(fields) => fields
            .iter()
            .try_fold(1_u128, |all, (_, inner)| all.checked_mul(distinct(inner)?)),
        _ => Some(domain.count()),
    }
}

fn scalar(ty: &Ty, value: &Value, atoms: &mut Atoms) -> Option<i64> {
    match (ty, value) {
        (Ty::Bool, Value::Bool(flag)) => Some(i64::from(*flag)),
        (Ty::Int, Value::Int(number)) => Some(*number),
        (Ty::Atom, Value::Str(symbol)) => Some(atoms.of(*symbol)),
        _ => None,
    }
}

fn listed_ty(values: &[Value]) -> Option<Ty> {
    let first = values.first()?;
    let ty = match first {
        Value::Bool(_) => Ty::Bool,
        Value::Int(_) => Ty::Int,
        Value::Str(_) => Ty::Atom,
        _ => return None,
    };
    values
        .iter()
        .all(|value| {
            matches!(
                (&ty, value),
                (Ty::Bool, Value::Bool(_)) | (Ty::Int, Value::Int(_)) | (Ty::Atom, Value::Str(_))
            )
        })
        .then_some(ty)
}

pub(super) fn space(domain: &Domain, most: usize, atoms: &mut Atoms) -> Option<Arc<Space>> {
    let keys = Keys::of(domain, most)?;
    let item = ty_of(domain, atoms)?;
    let recipe = recipe(domain, &item, atoms)?;
    let mut exploded = Vec::with_capacity(keys.values.len().saturating_mul(item.width()));
    for value in &keys.values {
        explode(&item, value, atoms, &mut exploded)?;
    }
    Some(Arc::new(Space {
        keys,
        item,
        recipe,
        exploded,
    }))
}

pub(super) fn ty_of(domain: &Domain, atoms: &mut Atoms) -> Option<Ty> {
    Some(match domain {
        Domain::Bool => Ty::Bool,
        Domain::Int { low, high } if low <= high => Ty::Int,
        Domain::OneOf(values) => {
            let ty = listed_ty(values)?;
            for value in values {
                scalar(&ty, value, atoms)?;
            }
            ty
        }
        Domain::Optional(inner) => Ty::Opt(Box::new(ty_of(inner, atoms)?)),
        Domain::Record(fields) => {
            let mut typed: Vec<(Symbol, Ty)> = fields
                .iter()
                .map(|(name, inner)| Some((*name, ty_of(inner, atoms)?)))
                .collect::<Option<_>>()?;
            typed.sort_by_key(|(name, _)| *name);
            Ty::Record(typed)
        }
        Domain::Set(item) => Ty::Set(space(item, MOST_SET_ITEMS, atoms)?),
        Domain::Map(key, value) => Ty::Map(
            space(key, MOST_MAP_KEYS, atoms)?,
            Box::new(ty_of(value, atoms)?),
        ),
        Domain::Seq { item, max } => Ty::Seq(Box::new(ty_of(item, atoms)?), *max),
        _ => return None,
    })
}

pub(super) fn guess(value: &Value) -> Option<Ty> {
    Some(match value {
        Value::Bool(_) => Ty::Bool,
        Value::Int(_) => Ty::Int,
        Value::Str(_) => Ty::Atom,
        Value::Record(fields) => Ty::Record(
            fields
                .iter()
                .map(|(name, inner)| Some((*name, guess(inner)?)))
                .collect::<Option<_>>()?,
        ),
        _ => return None,
    })
}

pub(super) fn explode(ty: &Ty, value: &Value, atoms: &mut Atoms, out: &mut Vec<i64>) -> Option<()> {
    match (ty, value) {
        (Ty::Bool | Ty::Int | Ty::Atom, _) => out.push(scalar(ty, value, atoms)?),
        (Ty::Opt(_), Value::Null) => out.resize(out.len().saturating_add(ty.width()), 0),
        (Ty::Opt(inner), found) => {
            out.push(1);
            explode(inner, found, atoms, out)?;
        }
        (Ty::Record(fields), Value::Record(found)) => {
            if fields.len() != found.len() {
                return None;
            }
            for ((name, inner), (found_name, each)) in fields.iter().zip(found.iter()) {
                if name != found_name {
                    return None;
                }
                explode(inner, each, atoms, out)?;
            }
        }
        (Ty::Set(space), Value::Set(found)) => out.push(mask_of(space, found)?),
        (Ty::Map(space, inner), Value::Map(found)) => {
            let start = out.len();
            let stride = inner.width().saturating_add(1);
            out.resize(start.saturating_add(ty.width()), 0);
            for (key, each) in found.iter() {
                let rank = usize::try_from(space.keys.rank(key)?).ok()?;
                let place = start.saturating_add(rank.saturating_mul(stride));
                let mut slot = Vec::with_capacity(stride);
                slot.push(1);
                explode(inner, each, atoms, &mut slot)?;
                out.get_mut(place..place.saturating_add(stride))?
                    .copy_from_slice(&slot);
            }
        }
        (Ty::Seq(item, most), Value::Seq(found)) => {
            if found.len() > *most {
                return None;
            }
            let start = out.len();
            out.push(i64::try_from(found.len()).ok()?);
            for each in found.iter() {
                explode(item, each, atoms, out)?;
            }
            out.resize(start.saturating_add(ty.width()), 0);
        }
        _ => return None,
    }
    Some(())
}

fn mask_of(space: &Space, found: &BTreeSet<Value>) -> Option<i64> {
    let mut mask = 0_u64;
    for each in found {
        mask |= 1_u64.checked_shl(space.keys.rank(each)?)?;
    }
    Some(i64::from_ne_bytes(mask.to_ne_bytes()))
}
