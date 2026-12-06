mod bags;
mod compile;
mod flat_type;
mod lane;
mod run;

pub use bags::{BagLayout, Bags};

use crate::code::canon::canonical;
use crate::layout::{read_bits, write_bits};
use crate::{Coding, Expression, Layout, Model, Slot};
use compile::{Compiler, Registers, Span};
use flat_type::{Atoms, explode, type_of};
use lane::Lane;
use run::{Arena, Inst, run};
use std::sync::Arc;

const MOST_COMBINATIONS: usize = 1 << 16;

/// Which rules, ends and actions [`Flat::of`] compiles, each by position; a part past the end
/// of its list is not compiled.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wanted<'a> {
    /// The rules to compile.
    pub rules: &'a [bool],
    /// The ends to compile.
    pub ends: &'a [bool],
    /// The actions to compile.
    pub actions: &'a [bool],
}

fn wanted(marks: &[bool], position: usize) -> bool {
    marks.get(position).copied().unwrap_or(false)
}

/// Where a packed row holds one field, as [`Flat::of`] reads it.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum Placed<'a> {
    /// The field's code sits in this slot, as the packed path reads it.
    Slot(&'a Slot),
    /// The field's value is written by this layout, `at` bits from the start of the row.
    Laid {
        /// The first bit of the field.
        at: u32,
        /// How its values are written.
        layout: &'a Layout,
    },
    /// The field is a set whose number in `bags` takes 32 bits, `at` bits from the start of the
    /// row.
    Bag {
        /// The first bit of the field.
        at: u32,
        /// The sets the numbers stand for.
        bags: &'a Arc<Bags>,
    },
}

const BAG_BITS: u32 = 32;

#[derive(Debug)]
enum Held {
    Lane(Lane),
    Bag,
}

#[derive(Debug)]
struct Field {
    at: u32,
    reg: usize,
    held: Held,
}

#[derive(Debug)]
struct Program {
    insts: Vec<Inst>,
    out: usize,
}

#[derive(Debug)]
struct Input {
    at: usize,
    width: usize,
    values: Vec<i64>,
    count: usize,
}

#[derive(Debug)]
struct Update {
    insts: Vec<Inst>,
    out: usize,
    field: usize,
}

#[derive(Debug)]
struct Act {
    inputs: Vec<Input>,
    guard: Program,
    updates: Vec<Update>,
    combinations: usize,
}

/// A model's rules, ends and actions compiled to run on packed rows, each where every part of
/// it can: the fields it reads are held in registers, numbers and booleans as they are, records,
/// optional values, maps, sets and sequences as runs of registers, and the expressions are steps
/// over those registers.
///
/// Each one gives the answer the general path gives, or nothing when that answer could be a
/// fault, a number beyond 32 bits or a state outside its domain, and then the caller must
/// evaluate it on the general path from scratch.
#[derive(Debug)]
pub struct Flat {
    bags: Option<Arc<Bags>>,
    registers: usize,
    constants: Vec<(usize, Vec<i64>)>,
    fields: Vec<Option<Field>>,
    rules: Vec<Option<Program>>,
    ends: Vec<Option<Program>>,
    actions: Vec<Option<Act>>,
}

/// The registers one thread runs a [`Flat`] in. Build it with [`Flat::machine`], and load each
/// state's row with [`Flat::load`] before asking about that state.
#[derive(Debug)]
pub struct Machine {
    regs: Vec<i64>,
    arena: Arena,
}

fn place_of(
    placed: Placed<'_>,
    value_type: &flat_type::FlatType,
    atoms: &mut Atoms,
) -> Option<(u32, Lane)> {
    match placed {
        Placed::Laid { at, layout } => Some((at, Lane::of(layout, value_type, atoms)?)),
        Placed::Bag { .. } => None,
        Placed::Slot(slot) => {
            let at = u32::try_from(slot.word)
                .ok()?
                .checked_mul(u64::BITS)?
                .checked_add(slot.shift)?;
            let lane = match &slot.coding {
                Coding::Whole { lowest, highest } => {
                    if *value_type != flat_type::FlatType::Int {
                        return None;
                    }
                    Lane::whole(*lowest, *highest, slot.width)
                }
                Coding::Truth => Lane::listed(
                    slot.width,
                    &[
                        earnest_value::Value::Bool(false),
                        earnest_value::Value::Bool(true),
                    ],
                    value_type,
                    atoms,
                )?,
                Coding::Listed(values) => Lane::listed(slot.width, values, value_type, atoms)?,
            };
            Some((at, lane))
        }
    }
}

impl Flat {
    /// Compiles every rule, end and action of `model` that `wanted` marks and that can be run
    /// on rows laid out as `placed` says, one entry for each field, `None` for a field the row
    /// does not hold.
    #[must_use]
    pub fn of(model: &Model, placed: &[Option<Placed<'_>>], wanted_parts: Wanted<'_>) -> Self {
        let rules: Vec<Option<&Expression>> = model
            .rules
            .iter()
            .enumerate()
            .map(|(position, rule)| {
                wanted(wanted_parts.rules, position).then(|| rule.holds.expression())
            })
            .collect();
        let ends: Vec<Option<&Expression>> = model
            .ends
            .iter()
            .enumerate()
            .map(|(position, end)| {
                wanted(wanted_parts.ends, position).then(|| end.when.expression())
            })
            .collect();
        Self::compiled(model, placed, (&rules, &ends), wanted_parts.actions)
    }

    /// Compiles each of `tests`, a condition over the fields of `model` that gives a boolean,
    /// to run on rows laid out as [`Flat::of`] takes them. [`Flat::rule`] judges test
    /// `position` in the state last loaded, as it judges a rule.
    #[must_use]
    pub fn tests(model: &Model, placed: &[Option<Placed<'_>>], tests: &[&Expression]) -> Self {
        let tests: Vec<Option<&Expression>> = tests.iter().copied().map(Some).collect();
        Self::compiled(model, placed, (&tests, &[]), &[])
    }

    fn compiled(
        model: &Model,
        placed: &[Option<Placed<'_>>],
        (rule_expressions, end_expressions): (&[Option<&Expression>], &[Option<&Expression>]),
        wanted_actions: &[bool],
    ) -> Self {
        let nothing = rule_expressions
            .iter()
            .chain(end_expressions)
            .all(Option::is_none)
            && wanted_actions.iter().all(|wanted| !wanted);
        if nothing {
            return Self {
                bags: None,
                registers: 0,
                constants: Vec::new(),
                fields: Vec::new(),
                rules: Vec::new(),
                ends: Vec::new(),
                actions: Vec::new(),
            };
        }
        let mut regs = Registers {
            next: 0,
            constants: Vec::new(),
            atoms: Atoms::default(),
            known: Vec::new(),
        };
        for field in &model.fields {
            if let Some(value_type) = type_of(field.stored(), &mut regs.atoms) {
                regs.know(&value_type);
            }
        }
        for input in model.actions.iter().flat_map(|action| &action.inputs) {
            if let Some(value_type) = type_of(&input.domain, &mut regs.atoms) {
                regs.know(&value_type);
            }
        }
        let (fields, spans, bags) = place_fields(model, placed, &mut regs);
        let rules: Vec<Option<Program>> = rule_expressions
            .iter()
            .map(|expression| expression.and_then(|expression| test(&mut regs, &spans, expression)))
            .collect();
        let ends: Vec<Option<Program>> = end_expressions
            .iter()
            .map(|expression| expression.and_then(|expression| test(&mut regs, &spans, expression)))
            .collect();
        let actions: Vec<Option<Act>> = model
            .actions
            .iter()
            .enumerate()
            .map(|(position, action)| {
                wanted(wanted_actions, position)
                    .then(|| act(&mut regs, &spans, action))
                    .flatten()
            })
            .collect();
        Self {
            bags,
            registers: regs.next,
            constants: regs.constants,
            fields,
            rules,
            ends,
            actions,
        }
    }

    /// Fresh registers for this model, with its constants in place.
    #[must_use]
    pub fn machine(&self) -> Machine {
        let mut regs = vec![0; self.registers];
        for (at, values) in &self.constants {
            if let Some(place) = regs.get_mut(*at..at.saturating_add(values.len())) {
                place.copy_from_slice(values);
            }
        }
        Machine {
            regs,
            arena: Arena::default(),
        }
    }

    /// Reads the fields of `row` into the registers of `machine`. False when a field's bits
    /// stand for no value of it.
    pub fn load(&self, machine: &mut Machine, row: &[u64]) -> bool {
        machine.arena.clear();
        let loaded = self.fields.iter().flatten().all(|field| match &field.held {
            Held::Lane(lane) => lane
                .load(row, field.at, &mut machine.regs, field.reg)
                .is_some(),
            Held::Bag => self.load_bag(machine, row, field).is_some(),
        });
        machine.arena.keep();
        loaded
    }

    fn load_bag(&self, machine: &mut Machine, row: &[u64], field: &Field) -> Option<()> {
        let id = u32::try_from(read_bits(row, field.at, BAG_BITS)).ok()?;
        let (at, list) = machine.arena.fresh();
        if !self.bags.as_ref()?.items(id, list) {
            return None;
        }
        *machine.regs.get_mut(field.reg)? = i64::try_from(at).ok()?;
        Some(())
    }

    fn store(&self, field: &Field, machine: &Machine, out: usize, next: &mut [u64]) -> Option<()> {
        match &field.held {
            Held::Lane(lane) => lane.store(&machine.regs, out, next, field.at),
            Held::Bag => {
                let list = machine.arena.list(*machine.regs.get(out)?)?;
                let id = self.bags.as_ref()?.intern(list)?;
                write_bits(next, field.at, BAG_BITS, u64::from(id));
                Some(())
            }
        }
    }

    /// Whether rule `position` holds in the state last loaded, or `None` when it is not
    /// compiled or the general path must decide.
    #[must_use]
    pub fn rule(&self, position: usize, machine: &mut Machine) -> Option<bool> {
        judge(self.rules.get(position)?.as_ref()?, machine)
    }

    /// Whether end `position` marks the state last loaded, or `None` when it is not compiled or
    /// the general path must decide.
    #[must_use]
    pub fn end(&self, position: usize, machine: &mut Machine) -> Option<bool> {
        judge(self.ends.get(position)?.as_ref()?, machine)
    }

    /// Whether rule `position` is compiled, so that [`Flat::rule`] can judge it.
    #[must_use]
    pub fn rule_compiled(&self, position: usize) -> bool {
        self.rules.get(position).is_some_and(Option::is_some)
    }

    /// Whether end `position` is compiled, so that [`Flat::end`] can judge it.
    #[must_use]
    pub fn end_compiled(&self, position: usize) -> bool {
        self.ends.get(position).is_some_and(Option::is_some)
    }

    /// Whether action `position` is compiled, so that [`Flat::act`] can try it.
    #[must_use]
    pub fn acts(&self, position: usize) -> bool {
        self.actions.get(position).is_some_and(Option::is_some)
    }

    /// Tries action `position` in the state last loaded from `row`, with every combination of
    /// its inputs in the order the search counts them, the first input turning fastest, or only
    /// those that `tried` marks. For each combination whose guard holds it pushes the number of
    /// the combination to `found` and the next row to `rows`, after the rows before it.
    ///
    /// Gives whether any guard held, or `None`, with `rows` and `found` in an unknown state, when
    /// the action is not compiled or the general path must try it.
    pub fn act(
        &self,
        position: usize,
        machine: &mut Machine,
        row: &[u64],
        tried: Option<&[bool]>,
        out: (&mut Vec<u64>, &mut Vec<usize>),
    ) -> Option<bool> {
        let act = self.actions.get(position)?.as_ref()?;
        let (rows, found) = out;
        rows.clear();
        found.clear();
        let mut enabled = false;
        let mut digits = vec![0_usize; act.inputs.len()];
        for combination in 0..act.combinations {
            if combination > 0 {
                for (digit, input) in digits.iter_mut().zip(&act.inputs) {
                    *digit = digit.checked_add(1)?;
                    if *digit < input.count {
                        break;
                    }
                    *digit = 0;
                }
            }
            if tried.is_some_and(|marks| !marks.get(combination).copied().unwrap_or(false)) {
                continue;
            }
            for (digit, input) in digits.iter().zip(&act.inputs) {
                let from = digit.checked_mul(input.width)?;
                machine
                    .regs
                    .get_mut(input.at..input.at.checked_add(input.width)?)?
                    .copy_from_slice(input.values.get(from..from.checked_add(input.width)?)?);
            }
            if !judge(&act.guard, machine)? {
                continue;
            }
            enabled = true;
            let start = rows.len();
            rows.extend_from_slice(row);
            for update in &act.updates {
                run(&update.insts, &mut machine.regs, &mut machine.arena)?;
                let field = self.fields.get(update.field)?.as_ref()?;
                let next = rows.get_mut(start..)?;
                self.store(field, machine, update.out, next)?;
            }
            found.push(combination);
        }
        Some(enabled)
    }
}

type Fields = (Vec<Option<Field>>, Vec<Option<Span>>, Option<Arc<Bags>>);

fn place_fields(model: &Model, placed: &[Option<Placed<'_>>], regs: &mut Registers) -> Fields {
    let mut fields = Vec::with_capacity(model.fields.len());
    let mut spans = Vec::with_capacity(model.fields.len());
    let mut bags = None;
    for (field, place) in model
        .fields
        .iter()
        .zip(placed.iter().chain(std::iter::repeat(&None)))
    {
        let laid = place.and_then(|place| {
            if let Placed::Bag { at, bags: held } = place {
                let space = bags::bag_space(field.stored(), &mut regs.atoms)?;
                let reg = regs.alloc(1)?;
                bags = Some(Arc::clone(held));
                let field = Field {
                    at,
                    reg,
                    held: Held::Bag,
                };
                return Some((field, Span::fixed(reg, flat_type::FlatType::Bag(space))));
            }
            let value_type = type_of(field.stored(), &mut regs.atoms)?;
            let (at, lane) = place_of(place, &value_type, &mut regs.atoms)?;
            let reg = regs.alloc(value_type.width())?;
            let field = Field {
                at,
                reg,
                held: Held::Lane(lane),
            };
            Some((field, Span::fixed(reg, value_type)))
        });
        let (field, span) = laid.map_or((None, None), |(field, span)| (Some(field), Some(span)));
        fields.push(field);
        spans.push(span);
    }
    (fields, spans, bags)
}

fn judge(program: &Program, machine: &mut Machine) -> Option<bool> {
    machine.arena.reset();
    run(&program.insts, &mut machine.regs, &mut machine.arena)?;
    Some(*machine.regs.get(program.out)? != 0)
}

fn test(regs: &mut Registers, spans: &[Option<Span>], expression: &Expression) -> Option<Program> {
    let canon = canonical(std::slice::from_ref(expression));
    let mut compiler = Compiler::new(regs, spans);
    let out = compiler.truth(canon.first()?)?.at;
    Some(Program {
        insts: compiler.insts,
        out,
    })
}

fn act(regs: &mut Registers, spans: &[Option<Span>], action: &crate::Action) -> Option<Act> {
    if action.inputs_may_be_overwritten() {
        return None;
    }
    let combinations = action
        .inputs
        .iter()
        .try_fold(1_usize, |all, input| all.checked_mul(input.values.len()))?;
    if combinations > MOST_COMBINATIONS {
        return None;
    }
    let mut expressions = vec![action.guard.expression().clone()];
    let mut fields = Vec::new();
    for (field, update) in action.updates.iter().enumerate().take(spans.len()) {
        if let Some(code) = update {
            expressions.push(code.expression().clone());
            fields.push(field);
        }
    }
    let canon = canonical(&expressions);
    let mut inputs = Vec::with_capacity(action.inputs.len());
    let mut bound = Vec::with_capacity(action.inputs.len());
    for input in &action.inputs {
        let value_type = type_of(&input.domain, &mut regs.atoms)?;
        let width = value_type.width();
        let mut values = Vec::with_capacity(input.values.len().saturating_mul(width));
        for value in &input.values {
            explode(&value_type, value, &mut regs.atoms, &mut values)?;
        }
        let at = regs.alloc(width)?;
        inputs.push(Input {
            at,
            width,
            values,
            count: input.values.len(),
        });
        bound.push((input.slot, Span::fixed(at, value_type)));
    }
    let mut compiler = Compiler::new(regs, spans);
    compiler.environment = bound;
    let (guard, changes) = canon.split_first()?;
    let guard_out = compiler.truth(guard)?.at;
    let guard_insts = std::mem::take(&mut compiler.insts);
    let mut updates = Vec::with_capacity(changes.len());
    for (change, field) in changes.iter().zip(fields) {
        let value_type = spans.get(field)?.as_ref()?.value_type.clone();
        let span = compiler.expression(change, Some(&value_type))?;
        let span = compiler.coerce(span, &value_type)?;
        updates.push(Update {
            insts: std::mem::take(&mut compiler.insts),
            out: span.at,
            field,
        });
    }
    Some(Act {
        inputs,
        guard: Program {
            insts: guard_insts,
            out: guard_out,
        },
        updates,
        combinations,
    })
}
