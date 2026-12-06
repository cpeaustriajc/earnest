use super::flat_type::{Atoms, FlatType};
use crate::layout::{Layout, Shape, clear_bits, read_bits, write_bits};
use earnest_value::Value;
use rustc_hash::FxHashMap;

#[derive(Clone, Debug)]
pub(super) enum Lane {
    Truth,
    Whole {
        lowest: i64,
        highest: i64,
        bits: u32,
    },
    Listed {
        bits: u32,
        regs: Vec<i64>,
        codes: FxHashMap<i64, u64>,
    },
    Table {
        bits: u32,
        width: usize,
        exploded: Vec<i64>,
        codes: FxHashMap<Box<[i64]>, u64>,
    },
    Optional {
        inner: Box<Lane>,
        inner_bits: u32,
        inner_regs: usize,
    },
    Record(Vec<(usize, u32, Lane)>),
    Set {
        bits: u32,
    },
    Map {
        keys: usize,
        slot_bits: u32,
        slot_regs: usize,
        value: Box<Lane>,
    },
    Sequence {
        length_bits: u32,
        most: usize,
        item: Box<Lane>,
        item_bits: u32,
        item_regs: usize,
    },
}

fn word_of(regs: &[i64], at: usize) -> Option<u64> {
    regs.get(at)
        .map(|found| u64::from_ne_bytes(found.to_ne_bytes()))
}

fn reg_of(word: u64) -> i64 {
    i64::from_ne_bytes(word.to_ne_bytes())
}

impl Lane {
    pub(super) fn listed(
        bits: u32,
        values: &[Value],
        value_type: &FlatType,
        atoms: &mut Atoms,
    ) -> Option<Self> {
        let width = value_type.width();
        let mut exploded = Vec::with_capacity(values.len().saturating_mul(width));
        let mut codes = FxHashMap::default();
        for (code, value) in (0_u64..).zip(values) {
            let start = exploded.len();
            super::flat_type::explode(value_type, value, atoms, &mut exploded)?;
            let one: Box<[i64]> = exploded.get(start..)?.into();
            codes.entry(one).or_insert(code);
        }
        if matches!(value_type, FlatType::Bool | FlatType::Int | FlatType::Atom) {
            let regs = exploded;
            let codes = regs.iter().copied().zip(0_u64..).collect();
            return Some(Self::Listed { bits, regs, codes });
        }
        Some(Self::Table {
            bits,
            width,
            exploded,
            codes,
        })
    }

    pub(super) fn whole(lowest: i64, highest: i64, bits: u32) -> Self {
        Self::Whole {
            lowest,
            highest,
            bits,
        }
    }

    pub(super) fn of(layout: &Layout, value_type: &FlatType, atoms: &mut Atoms) -> Option<Self> {
        Some(match (layout.shape(), value_type) {
            (Shape::Truth, FlatType::Bool) => Self::Truth,
            (Shape::Whole { lowest, highest }, FlatType::Int) => Self::Whole {
                lowest: *lowest,
                highest: *highest,
                bits: layout.bits(),
            },
            (Shape::Listed { values, .. }, FlatType::Bool | FlatType::Int | FlatType::Atom) => {
                let mut regs = Vec::with_capacity(values.len());
                let mut codes = FxHashMap::default();
                for (code, value) in (0_u64..).zip(values) {
                    let mut one = Vec::with_capacity(1);
                    super::flat_type::explode(value_type, value, atoms, &mut one)?;
                    let reg = *one.first()?;
                    regs.push(reg);
                    codes.entry(reg).or_insert(code);
                }
                Self::Listed {
                    bits: layout.bits(),
                    regs,
                    codes,
                }
            }
            (Shape::Optional(inner), FlatType::Optional(inner_type)) => Self::Optional {
                inner: Box::new(Self::of(inner, inner_type, atoms)?),
                inner_bits: inner.bits(),
                inner_regs: inner_type.width(),
            },
            (Shape::Record(fields), FlatType::Record(_)) => {
                let mut lanes = Vec::with_capacity(fields.len());
                let mut bit = 0_u32;
                for (name, inner) in fields {
                    let (offset, inner_type) = value_type.field(*name)?;
                    lanes.push((offset, bit, Self::of(inner, inner_type, atoms)?));
                    bit = bit.checked_add(inner.bits())?;
                }
                Self::Record(lanes)
            }
            (Shape::Set(_), FlatType::Set(_)) => Self::Set {
                bits: layout.bits(),
            },
            (Shape::Map { key, value }, FlatType::Map(space, map_value_type)) => {
                if space.keys.values.len() != key.values.len() {
                    return None;
                }
                Self::Map {
                    keys: key.values.len(),
                    slot_bits: value.bits().checked_add(1)?,
                    slot_regs: map_value_type.width().checked_add(1)?,
                    value: Box::new(Self::of(value, map_value_type, atoms)?),
                }
            }
            (
                Shape::Sequence {
                    item,
                    most,
                    length_bits,
                },
                FlatType::Sequence(item_type, type_most),
            ) if most == type_most => Self::Sequence {
                length_bits: *length_bits,
                most: *most,
                item: Box::new(Self::of(item, item_type, atoms)?),
                item_bits: item.bits(),
                item_regs: item_type.width(),
            },
            _ => return None,
        })
    }

    pub(super) fn load(&self, row: &[u64], at: u32, regs: &mut [i64], start: usize) -> Option<()> {
        match self {
            Self::Truth => *regs.get_mut(start)? = reg_of(read_bits(row, at, 1)),
            Self::Whole { lowest, bits, .. } => {
                *regs.get_mut(start)? = lowest.checked_add_unsigned(read_bits(row, at, *bits))?;
            }
            Self::Listed {
                bits, regs: all, ..
            } => {
                let code = usize::try_from(read_bits(row, at, *bits)).ok()?;
                *regs.get_mut(start)? = *all.get(code)?;
            }
            Self::Table {
                bits,
                width,
                exploded,
                ..
            } => {
                let code = usize::try_from(read_bits(row, at, *bits)).ok()?;
                let from = code.checked_mul(*width)?;
                regs.get_mut(start..start.checked_add(*width)?)?
                    .copy_from_slice(exploded.get(from..from.checked_add(*width)?)?);
            }
            Self::Optional {
                inner, inner_regs, ..
            } => {
                let present = read_bits(row, at, 1);
                *regs.get_mut(start)? = reg_of(present);
                let from = start.checked_add(1)?;
                if present == 0 {
                    regs.get_mut(from..from.checked_add(*inner_regs)?)?.fill(0);
                } else {
                    inner.load(row, at.checked_add(1)?, regs, from)?;
                }
            }
            Self::Record(fields) => {
                for (offset, bit, lane) in fields {
                    lane.load(
                        row,
                        at.checked_add(*bit)?,
                        regs,
                        start.checked_add(*offset)?,
                    )?;
                }
            }
            Self::Set { bits } => *regs.get_mut(start)? = reg_of(read_bits(row, at, *bits)),
            Self::Map {
                keys,
                slot_bits,
                slot_regs,
                value,
            } => {
                let mut bit = at;
                let mut reg = start;
                for _ in 0..*keys {
                    let present = read_bits(row, bit, 1);
                    *regs.get_mut(reg)? = reg_of(present);
                    let from = reg.checked_add(1)?;
                    if present == 0 {
                        regs.get_mut(from..reg.checked_add(*slot_regs)?)?.fill(0);
                    } else {
                        value.load(row, bit.checked_add(1)?, regs, from)?;
                    }
                    bit = bit.checked_add(*slot_bits)?;
                    reg = reg.checked_add(*slot_regs)?;
                }
            }
            Self::Sequence {
                length_bits,
                most,
                item,
                item_bits,
                item_regs,
            } => {
                let length = usize::try_from(read_bits(row, at, *length_bits)).ok()?;
                *regs.get_mut(start)? = i64::try_from(length).ok()?;
                let mut bit = at.checked_add(*length_bits)?;
                let mut reg = start.checked_add(1)?;
                for index in 0..*most {
                    if index < length {
                        item.load(row, bit, regs, reg)?;
                    } else {
                        regs.get_mut(reg..reg.checked_add(*item_regs)?)?.fill(0);
                    }
                    bit = bit.checked_add(*item_bits)?;
                    reg = reg.checked_add(*item_regs)?;
                }
            }
        }
        Some(())
    }

    pub(super) fn store(&self, regs: &[i64], start: usize, row: &mut [u64], at: u32) -> Option<()> {
        match self {
            Self::Truth => write_bits(row, at, 1, word_of(regs, start)?),
            Self::Whole {
                lowest,
                highest,
                bits,
            } => {
                let number = *regs.get(start)?;
                if number < *lowest || number > *highest {
                    return None;
                }
                write_bits(row, at, *bits, number.abs_diff(*lowest));
            }
            Self::Listed { bits, codes, .. } => {
                write_bits(row, at, *bits, *codes.get(regs.get(start)?)?);
            }
            Self::Table {
                bits, width, codes, ..
            } => {
                let found = regs.get(start..start.checked_add(*width)?)?;
                write_bits(row, at, *bits, *codes.get(found)?);
            }
            Self::Optional {
                inner, inner_bits, ..
            } => {
                if *regs.get(start)? == 0 {
                    write_bits(row, at, 1, 0);
                    clear_bits(row, at.checked_add(1)?, *inner_bits);
                } else {
                    write_bits(row, at, 1, 1);
                    inner.store(regs, start.checked_add(1)?, row, at.checked_add(1)?)?;
                }
            }
            Self::Record(fields) => {
                for (offset, bit, lane) in fields {
                    lane.store(
                        regs,
                        start.checked_add(*offset)?,
                        row,
                        at.checked_add(*bit)?,
                    )?;
                }
            }
            Self::Set { bits } => write_bits(row, at, *bits, word_of(regs, start)?),
            Self::Map {
                keys,
                slot_bits,
                slot_regs,
                value,
            } => {
                let mut bit = at;
                let mut reg = start;
                for _ in 0..*keys {
                    if *regs.get(reg)? == 0 {
                        clear_bits(row, bit, *slot_bits);
                    } else {
                        write_bits(row, bit, 1, 1);
                        value.store(regs, reg.checked_add(1)?, row, bit.checked_add(1)?)?;
                    }
                    bit = bit.checked_add(*slot_bits)?;
                    reg = reg.checked_add(*slot_regs)?;
                }
            }
            Self::Sequence {
                length_bits,
                most,
                item,
                item_bits,
                item_regs,
            } => {
                let length = usize::try_from(*regs.get(start)?).ok()?;
                if length > *most {
                    return None;
                }
                write_bits(row, at, *length_bits, u64::try_from(length).ok()?);
                let mut bit = at.checked_add(*length_bits)?;
                let mut reg = start.checked_add(1)?;
                for index in 0..*most {
                    if index < length {
                        item.store(regs, reg, row, bit)?;
                    } else {
                        clear_bits(row, bit, *item_bits);
                    }
                    bit = bit.checked_add(*item_bits)?;
                    reg = reg.checked_add(*item_regs)?;
                }
            }
        }
        Some(())
    }
}
