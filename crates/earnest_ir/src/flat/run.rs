use super::bags::BagSpace;
use super::flat_type::Space;
use crate::eval::{arithmetic, compare, is_safe};
use crate::{Math, Order};
use earnest_value::IntType;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SetBin {
    Union,
    Intersect,
    Subtract,
    IsSubset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Bound {
    Safe,
    Fit(IntType),
}

#[derive(Clone, Debug)]
pub(super) enum Inst {
    Jump(usize),
    JumpIfMarked(usize, usize),
    Mark(usize),
    JumpIf(usize, usize),
    JumpUnless(usize, usize),
    BailUnless(usize),
    Set(usize, i64),
    Copy {
        to: usize,
        from: usize,
        width: usize,
    },
    Zero {
        to: usize,
        width: usize,
    },
    Not(usize, usize),
    Same {
        to: usize,
        left: usize,
        right: usize,
        width: usize,
    },
    SameAsPresent {
        to: usize,
        optional: usize,
        plain: usize,
        width: usize,
    },
    Order {
        to: usize,
        left: usize,
        right: usize,
        order: Order,
    },
    Math {
        to: usize,
        left: usize,
        right: usize,
        math: Math,
    },
    Negate(usize, usize),
    Bounded(usize, Bound),
    Rank {
        to: usize,
        from: usize,
        space: Arc<Space>,
    },
    SlotRead {
        to: usize,
        base: usize,
        rank: usize,
        stride: usize,
    },
    SlotPresent {
        to: usize,
        base: usize,
        rank: usize,
        stride: usize,
    },
    SlotWrite {
        base: usize,
        rank: usize,
        stride: usize,
        from: usize,
    },
    SlotClear {
        base: usize,
        rank: usize,
        stride: usize,
    },
    SlotsPresent {
        to: usize,
        base: usize,
        stride: usize,
        slots: usize,
        mask: bool,
    },
    BitHas {
        to: usize,
        set: usize,
        rank: usize,
    },
    BitAdd {
        set: usize,
        rank: usize,
    },
    BitDelete {
        set: usize,
        rank: usize,
    },
    Bits {
        to: usize,
        left: usize,
        right: usize,
        bin: SetBin,
    },
    Count(usize, usize),
    SequenceAt {
        to: usize,
        sequence: usize,
        index: usize,
        width: usize,
    },
    SequenceEnd {
        to: usize,
        sequence: usize,
        width: usize,
        last: bool,
    },
    SequencePush {
        sequence: usize,
        from: usize,
        width: usize,
        most: usize,
    },
    SequenceDrop {
        sequence: usize,
        width: usize,
        first: bool,
    },
    SequenceHas {
        to: usize,
        sequence: usize,
        item: usize,
        width: usize,
    },
    NextBit {
        left: usize,
        bit: usize,
        done: usize,
    },
    Unrank {
        to: usize,
        rank: usize,
        space: Arc<Space>,
    },
    NextIndex {
        index: usize,
        limit: usize,
        done: usize,
    },
    Item {
        to: usize,
        base: usize,
        index: usize,
        width: usize,
    },
    AddBit {
        set: usize,
        bit: usize,
    },
    BagEmpty(usize),
    BagHas {
        to: usize,
        bag: usize,
        item: usize,
        space: Arc<BagSpace>,
    },
    BagPut {
        to: usize,
        bag: usize,
        item: usize,
        space: Arc<BagSpace>,
        add: bool,
    },
    BagSize(usize, usize),
    BagNext {
        bag: usize,
        index: usize,
        code: usize,
        var: usize,
        done: usize,
        space: Arc<BagSpace>,
    },
    BagAppend {
        bag: usize,
        code: usize,
    },
    BagSame {
        to: usize,
        left: usize,
        right: usize,
    },
}

#[derive(Debug, Default)]
pub(super) struct Arena {
    lists: Vec<Vec<u64>>,
    used: usize,
    kept: usize,
    pub(super) epoch: i64,
}

impl Arena {
    pub(super) fn reset(&mut self) {
        self.used = self.kept;
        self.epoch = self.epoch.wrapping_add(1).max(1);
    }

    pub(super) fn clear(&mut self) {
        self.used = 0;
        self.kept = 0;
    }

    pub(super) fn keep(&mut self) {
        self.kept = self.used;
    }

    pub(super) fn fresh(&mut self) -> (usize, &mut Vec<u64>) {
        let at = self.used;
        self.used = at.saturating_add(1);
        if self.lists.len() <= at {
            self.lists.resize_with(at.saturating_add(1), Vec::new);
        }
        let list = &mut self.lists[at];
        list.clear();
        (at, list)
    }

    pub(super) fn list(&self, at: i64) -> Option<&[u64]> {
        let at = usize::try_from(at).ok()?;
        (at < self.used).then(|| self.lists.get(at).map(Vec::as_slice))?
    }

    fn list_mut(&mut self, at: i64) -> Option<&mut Vec<u64>> {
        let at = usize::try_from(at).ok()?;
        if at >= self.used {
            return None;
        }
        self.lists.get_mut(at)
    }
}

fn reg(regs: &[i64], at: usize) -> Option<i64> {
    regs.get(at).copied()
}

fn put(regs: &mut [i64], at: usize, value: i64) -> Option<()> {
    *regs.get_mut(at)? = value;
    Some(())
}

#[inline]
fn copy(regs: &mut [i64], to: usize, from: usize, width: usize) -> Option<()> {
    if width == 1 {
        let value = *regs.get(from)?;
        *regs.get_mut(to)? = value;
        return Some(());
    }
    if width == 0 || to == from {
        return Some(());
    }
    if width <= SHORT_SPAN {
        for offset in 0..width {
            let value = *regs.get(from.checked_add(offset)?)?;
            *regs.get_mut(to.checked_add(offset)?)? = value;
        }
        return Some(());
    }
    regs.get(from..from.checked_add(width)?)?;
    regs.get(to..to.checked_add(width)?)?;
    regs.copy_within(from..from.checked_add(width)?, to);
    Some(())
}

const SHORT_SPAN: usize = 8;

#[inline]
fn same(regs: &[i64], left: usize, right: usize, width: usize) -> Option<bool> {
    if width == 1 {
        return Some(regs.get(left)? == regs.get(right)?);
    }
    Some(regs.get(left..left.checked_add(width)?)? == regs.get(right..right.checked_add(width)?)?)
}

fn word(value: i64) -> u64 {
    u64::from_ne_bytes(value.to_ne_bytes())
}

fn signed(value: u64) -> i64 {
    i64::from_ne_bytes(value.to_ne_bytes())
}

#[derive(Clone, Copy)]
enum Ranked {
    Absent,
    At(usize),
}

impl Ranked {
    fn at(self) -> Option<usize> {
        match self {
            Self::At(rank) => Some(rank),
            Self::Absent => None,
        }
    }
}

fn rank_of(regs: &[i64], at: usize) -> Option<Ranked> {
    let found = reg(regs, at)?;
    Some(usize::try_from(found).map_or(Ranked::Absent, Ranked::At))
}

fn slot_at(base: usize, rank: usize, stride: usize) -> Option<usize> {
    base.checked_add(rank.checked_mul(stride)?)
}

fn bit_of(rank: usize) -> Option<u64> {
    1_u64.checked_shl(u32::try_from(rank).ok()?)
}

const NO_RANK: i64 = -1;
const MOST_STEPS: usize = 1 << 24;

fn item_code(space: &BagSpace, regs: &[i64], at: usize) -> Option<u64> {
    space.recipe.rank(regs, at).map(u64::from)
}

pub(super) fn run(insts: &[Inst], regs: &mut [i64], arena: &mut Arena) -> Option<()> {
    let mut pc = 0_usize;
    let mut steps = 0_usize;
    while let Some(inst) = insts.get(pc) {
        steps = steps.checked_add(1)?;
        if steps > MOST_STEPS {
            return None;
        }
        pc = pc.checked_add(1)?;
        match inst {
            Inst::Jump(to) => pc = *to,
            Inst::JumpIfMarked(flag, to) => {
                if reg(regs, *flag)? == arena.epoch {
                    pc = *to;
                }
            }
            Inst::Mark(flag) => put(regs, *flag, arena.epoch)?,
            Inst::JumpIf(test, to) => {
                if reg(regs, *test)? != 0 {
                    pc = *to;
                }
            }
            Inst::JumpUnless(test, to) => {
                if reg(regs, *test)? == 0 {
                    pc = *to;
                }
            }
            Inst::NextBit { left, bit, done } => {
                let mask = word(reg(regs, *left)?);
                if mask == 0 {
                    pc = *done;
                } else {
                    put(regs, *bit, i64::from(mask.trailing_zeros()))?;
                    put(regs, *left, signed(mask & mask.wrapping_sub(1)))?;
                }
            }
            Inst::NextIndex { index, limit, done } => {
                let next = reg(regs, *index)?.checked_add(1)?;
                if next >= reg(regs, *limit)? {
                    pc = *done;
                } else {
                    put(regs, *index, next)?;
                }
            }
            Inst::BagNext {
                bag,
                index,
                code,
                var,
                done,
                space,
            } => {
                let next = reg(regs, *index)?.checked_add(1)?;
                let list = arena.list(reg(regs, *bag)?)?;
                match list.get(usize::try_from(next).ok()?) {
                    None => pc = *done,
                    Some(found) => {
                        let found = *found;
                        put(regs, *index, next)?;
                        put(regs, *code, signed(found))?;
                        space
                            .recipe
                            .unrank(u32::try_from(found).ok()?, regs, *var)?;
                    }
                }
            }
            other => step(other, regs, arena)?,
        }
    }
    Some(())
}

#[inline]
fn step(inst: &Inst, regs: &mut [i64], arena: &mut Arena) -> Option<()> {
    match inst {
        Inst::BagEmpty(_)
        | Inst::BagHas { .. }
        | Inst::BagPut { .. }
        | Inst::BagSize(..)
        | Inst::BagAppend { .. }
        | Inst::BagSame { .. } => bag(inst, regs, arena),
        Inst::BailUnless(_)
        | Inst::Set(..)
        | Inst::Copy { .. }
        | Inst::Zero { .. }
        | Inst::Not(..)
        | Inst::Same { .. }
        | Inst::SameAsPresent { .. }
        | Inst::Order { .. }
        | Inst::Math { .. }
        | Inst::Negate(..)
        | Inst::Bounded(..) => scalar(inst, regs),
        _ => collection(inst, regs),
    }
}

#[inline]
fn scalar(inst: &Inst, regs: &mut [i64]) -> Option<()> {
    match inst {
        Inst::BailUnless(test) => {
            if reg(regs, *test)? == 0 {
                return None;
            }
        }
        Inst::Set(to, value) => put(regs, *to, *value)?,
        Inst::Copy { to, from, width } => copy(regs, *to, *from, *width)?,
        Inst::Zero { to, width } => regs.get_mut(*to..to.checked_add(*width)?)?.fill(0),
        Inst::Not(to, from) => {
            let found = reg(regs, *from)?;
            put(regs, *to, i64::from(found == 0))?;
        }
        Inst::Same {
            to,
            left,
            right,
            width,
        } => {
            let equal = same(regs, *left, *right, *width)?;
            put(regs, *to, i64::from(equal))?;
        }
        Inst::SameAsPresent {
            to,
            optional,
            plain,
            width,
        } => {
            let equal =
                reg(regs, *optional)? != 0 && same(regs, optional.checked_add(1)?, *plain, *width)?;
            put(regs, *to, i64::from(equal))?;
        }
        Inst::Order {
            to,
            left,
            right,
            order,
        } => {
            let holds = compare(*order, reg(regs, *left)?, reg(regs, *right)?);
            put(regs, *to, i64::from(holds))?;
        }
        Inst::Math {
            to,
            left,
            right,
            math,
        } => {
            let answer = arithmetic(*math, reg(regs, *left)?, reg(regs, *right)?).ok()?;
            i32::try_from(answer).ok()?;
            put(regs, *to, answer)?;
        }
        Inst::Negate(to, from) => {
            let answer = reg(regs, *from)?.checked_neg()?;
            i32::try_from(answer).ok()?;
            put(regs, *to, answer)?;
        }
        Inst::Bounded(at, bound) => {
            let number = reg(regs, *at)?;
            let holds = match bound {
                Bound::Safe => is_safe(number),
                Bound::Fit(value_type) => value_type.holds(number),
            };
            if !holds {
                return None;
            }
        }
        _ => {}
    }
    Some(())
}

#[inline]
fn collection(inst: &Inst, regs: &mut [i64]) -> Option<()> {
    match inst {
        Inst::SequenceAt { .. }
        | Inst::SequenceEnd { .. }
        | Inst::SequencePush { .. }
        | Inst::SequenceDrop { .. }
        | Inst::SequenceHas { .. }
        | Inst::Unrank { .. }
        | Inst::Item { .. }
        | Inst::AddBit { .. } => sequence(inst, regs),
        _ => keyed(inst, regs),
    }
}

#[inline]
fn keyed(inst: &Inst, regs: &mut [i64]) -> Option<()> {
    match inst {
        Inst::Rank { .. }
        | Inst::SlotRead { .. }
        | Inst::SlotPresent { .. }
        | Inst::SlotWrite { .. }
        | Inst::SlotClear { .. } => keyed_first(inst, regs),
        _ => keyed_second(inst, regs),
    }
}

#[inline]
fn keyed_first(inst: &Inst, regs: &mut [i64]) -> Option<()> {
    match inst {
        Inst::Rank { to, from, space } => {
            let rank = space.recipe.rank(regs, *from).map_or(NO_RANK, i64::from);
            put(regs, *to, rank)?;
        }
        Inst::SlotRead {
            to,
            base,
            rank,
            stride,
        } => match rank_of(regs, *rank)? {
            Ranked::At(rank) => copy(regs, *to, slot_at(*base, rank, *stride)?, *stride)?,
            Ranked::Absent => regs.get_mut(*to..to.checked_add(*stride)?)?.fill(0),
        },
        Inst::SlotPresent {
            to,
            base,
            rank,
            stride,
        } => {
            let present = match rank_of(regs, *rank)? {
                Ranked::At(rank) => reg(regs, slot_at(*base, rank, *stride)?)? != 0,
                Ranked::Absent => false,
            };
            put(regs, *to, i64::from(present))?;
        }
        Inst::SlotWrite {
            base,
            rank,
            stride,
            from,
        } => {
            let place = slot_at(*base, rank_of(regs, *rank)?.at()?, *stride)?;
            put(regs, place, 1)?;
            copy(regs, place.checked_add(1)?, *from, stride.checked_sub(1)?)?;
        }
        Inst::SlotClear { base, rank, stride } => {
            if let Ranked::At(rank) = rank_of(regs, *rank)? {
                let place = slot_at(*base, rank, *stride)?;
                regs.get_mut(place..place.checked_add(*stride)?)?.fill(0);
            }
        }
        _ => {}
    }
    Some(())
}

#[inline]
fn keyed_second(inst: &Inst, regs: &mut [i64]) -> Option<()> {
    match inst {
        Inst::SlotsPresent {
            to,
            base,
            stride,
            slots,
            mask,
        } => {
            let mut found = 0_u64;
            let mut count = 0_i64;
            for rank in 0..*slots {
                if reg(regs, slot_at(*base, rank, *stride)?)? != 0 {
                    count = count.checked_add(1)?;
                    if *mask {
                        found |= bit_of(rank)?;
                    }
                }
            }
            put(regs, *to, if *mask { signed(found) } else { count })?;
        }
        Inst::BitHas { to, set, rank } => {
            let has = match rank_of(regs, *rank)? {
                Ranked::At(rank) => word(reg(regs, *set)?) & bit_of(rank)? != 0,
                Ranked::Absent => false,
            };
            put(regs, *to, i64::from(has))?;
        }
        Inst::BitAdd { set, rank } => {
            let bit = bit_of(rank_of(regs, *rank)?.at()?)?;
            let mask = word(reg(regs, *set)?) | bit;
            put(regs, *set, signed(mask))?;
        }
        Inst::BitDelete { set, rank } => {
            if let Ranked::At(rank) = rank_of(regs, *rank)? {
                let mask = word(reg(regs, *set)?) & !bit_of(rank)?;
                put(regs, *set, signed(mask))?;
            }
        }
        Inst::Bits {
            to,
            left,
            right,
            bin,
        } => {
            let (first, second) = (word(reg(regs, *left)?), word(reg(regs, *right)?));
            let answer = match bin {
                SetBin::Union => signed(first | second),
                SetBin::Intersect => signed(first & second),
                SetBin::Subtract => signed(first & !second),
                SetBin::IsSubset => i64::from(first & !second == 0),
            };
            put(regs, *to, answer)?;
        }
        Inst::Count(to, set) => {
            let count = word(reg(regs, *set)?).count_ones();
            put(regs, *to, i64::from(count))?;
        }
        _ => {}
    }
    Some(())
}

#[inline]
fn sequence(inst: &Inst, regs: &mut [i64]) -> Option<()> {
    match inst {
        Inst::SequenceAt { .. }
        | Inst::SequenceEnd { .. }
        | Inst::SequencePush { .. }
        | Inst::SequenceDrop { .. } => sequence_first(inst, regs),
        _ => sequence_second(inst, regs),
    }
}

#[inline]
fn sequence_first(inst: &Inst, regs: &mut [i64]) -> Option<()> {
    match inst {
        Inst::SequenceAt {
            to,
            sequence,
            index,
            width,
        } => {
            let length = reg(regs, *sequence)?;
            let index = reg(regs, *index)?;
            if (0..length).contains(&index) {
                let index = usize::try_from(index).ok()?;
                let from = sequence
                    .checked_add(1)?
                    .checked_add(index.checked_mul(*width)?)?;
                put(regs, *to, 1)?;
                copy(regs, to.checked_add(1)?, from, *width)?;
            } else {
                regs.get_mut(*to..to.checked_add(width.checked_add(1)?)?)?
                    .fill(0);
            }
        }
        Inst::SequenceEnd {
            to,
            sequence,
            width,
            last,
        } => {
            let length = usize::try_from(reg(regs, *sequence)?).ok()?;
            if length == 0 {
                regs.get_mut(*to..to.checked_add(width.checked_add(1)?)?)?
                    .fill(0);
            } else {
                let index = if *last { length.checked_sub(1)? } else { 0 };
                let from = sequence
                    .checked_add(1)?
                    .checked_add(index.checked_mul(*width)?)?;
                put(regs, *to, 1)?;
                copy(regs, to.checked_add(1)?, from, *width)?;
            }
        }
        Inst::SequencePush {
            sequence,
            from,
            width,
            most,
        } => {
            let length = usize::try_from(reg(regs, *sequence)?).ok()?;
            if length >= *most {
                return None;
            }
            let place = sequence
                .checked_add(1)?
                .checked_add(length.checked_mul(*width)?)?;
            copy(regs, place, *from, *width)?;
            put(regs, *sequence, i64::try_from(length.checked_add(1)?).ok()?)?;
        }
        Inst::SequenceDrop {
            sequence,
            width,
            first,
        } => {
            let length = usize::try_from(reg(regs, *sequence)?).ok()?;
            if length > 0 {
                let items = sequence.checked_add(1)?;
                let kept = length.checked_sub(1)?;
                if *first {
                    copy(
                        regs,
                        items,
                        items.checked_add(*width)?,
                        kept.checked_mul(*width)?,
                    )?;
                }
                let last = items.checked_add(kept.checked_mul(*width)?)?;
                regs.get_mut(last..last.checked_add(*width)?)?.fill(0);
                put(regs, *sequence, i64::try_from(kept).ok()?)?;
            }
        }
        _ => {}
    }
    Some(())
}

#[inline]
fn sequence_second(inst: &Inst, regs: &mut [i64]) -> Option<()> {
    match inst {
        Inst::SequenceHas {
            to,
            sequence,
            item,
            width,
        } => {
            let length = usize::try_from(reg(regs, *sequence)?).ok()?;
            let mut found = false;
            for index in 0..length {
                let at = sequence
                    .checked_add(1)?
                    .checked_add(index.checked_mul(*width)?)?;
                if same(regs, at, *item, *width)? {
                    found = true;
                    break;
                }
            }
            put(regs, *to, i64::from(found))?;
        }
        Inst::Unrank { to, rank, space } => {
            let width = space.item.width();
            let rank = usize::try_from(reg(regs, *rank)?).ok()?;
            let from = rank.checked_mul(width)?;
            let items = space.exploded.get(from..from.checked_add(width)?)?;
            regs.get_mut(*to..to.checked_add(width)?)?
                .copy_from_slice(items);
        }
        Inst::Item {
            to,
            base,
            index,
            width,
        } => {
            let index = usize::try_from(reg(regs, *index)?).ok()?;
            copy(
                regs,
                *to,
                base.checked_add(index.checked_mul(*width)?)?,
                *width,
            )?;
        }
        Inst::AddBit { set, bit } => {
            let bit = bit_of(usize::try_from(reg(regs, *bit)?).ok()?)?;
            put(regs, *set, signed(word(reg(regs, *set)?) | bit))?;
        }
        _ => {}
    }
    Some(())
}

#[inline]
fn bag(inst: &Inst, regs: &mut [i64], arena: &mut Arena) -> Option<()> {
    match inst {
        Inst::BagEmpty(to) => {
            let (at, _) = arena.fresh();
            put(regs, *to, i64::try_from(at).ok()?)?;
        }
        Inst::BagHas {
            to,
            bag,
            item,
            space,
        } => {
            let has = match item_code(space, regs, *item) {
                Some(code) => arena.list(reg(regs, *bag)?)?.binary_search(&code).is_ok(),
                None => false,
            };
            put(regs, *to, i64::from(has))?;
        }
        Inst::BagPut {
            to,
            bag,
            item,
            space,
            add,
        } => {
            let code = item_code(space, regs, *item);
            let from = reg(regs, *bag)?;
            let (code, at) = match (code, *add) {
                (Some(code), _) => {
                    let at = arena.list(from)?.binary_search(&code);
                    (code, at)
                }
                (None, true) => return None,
                (None, false) => {
                    put(regs, *to, from)?;
                    return Some(());
                }
            };
            match (at, *add) {
                (Ok(_), true) | (Err(_), false) => put(regs, *to, from)?,
                (Err(place), true) | (Ok(place), false) => {
                    let old: Vec<u64> = arena.list(from)?.to_vec();
                    let (made, list) = arena.fresh();
                    list.extend_from_slice(&old);
                    if *add {
                        list.insert(place, code);
                    } else {
                        list.remove(place);
                    }
                    put(regs, *to, i64::try_from(made).ok()?)?;
                }
            }
        }
        Inst::BagSize(to, bag) => {
            let size = arena.list(reg(regs, *bag)?)?.len();
            put(regs, *to, i64::try_from(size).ok()?)?;
        }
        Inst::BagAppend { bag, code } => {
            let found = word(reg(regs, *code)?);
            arena.list_mut(reg(regs, *bag)?)?.push(found);
        }
        Inst::BagSame { to, left, right } => {
            let first = arena.list(reg(regs, *left)?)?;
            let second = arena.list(reg(regs, *right)?)?;
            let equal = first == second;
            put(regs, *to, i64::from(equal))?;
        }
        _ => {}
    }
    Some(())
}
