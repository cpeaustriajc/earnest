use super::{
    Action, Asked, Base, Clock, Enabling, Expand, Expansion, Expr, Flat, FromRow, FromRows,
    Machine, Mark, Model, Move, Origin, Placed, RowLayout, Scratch, Slot, Store, Successors, Tally,
    Timer, Values, Wanted, Whence, asked, digits_of, every_input_told_apart, hash_words,
    input_count, released, set_inputs, told_apart_at,
};

#[derive(Debug)]
pub(super) struct FlatScratch {
    machine: Machine,
    rows: Vec<u64>,
    found: Vec<usize>,
}

#[derive(Debug)]
pub(super) struct OnFlat {
    pub(super) flat: Flat,
    pub(super) rules: Box<[bool]>,
    pub(super) ends: Box<[bool]>,
    pub(super) actions: Box<[Option<Marks>]>,
    pub(super) used: bool,
}

#[derive(Debug)]
pub(super) enum Marks {
    Every,
    Some(Box<[bool]>),
}

impl OnFlat {
    pub(super) fn of(
        model: &Model,
        store: &Store,
        (slots, moves): (&[Option<Slot>], &[Move<'_>]),
        packed: &FromRows,
    ) -> Self {
        let laid = store.laid();
        let placed: Vec<Option<Placed<'_>>> = slots
            .iter()
            .zip(&laid)
            .map(|(slot, laid)| match (slot, laid) {
                (Some(slot), _) => Some(Placed::Slot(slot)),
                (None, laid) => *laid,
            })
            .collect();
        let layout = store.layout();
        let mut rules: Box<[bool]> = model
            .rules
            .iter()
            .enumerate()
            .map(|(position, rule)| {
                packed.rules.get(position).is_some_and(Option::is_none)
                    && reads_structured(rule.holds.expr(), layout)
            })
            .collect();
        let mut ends: Box<[bool]> = model
            .ends
            .iter()
            .enumerate()
            .map(|(position, end)| {
                packed.ends.get(position).is_some_and(Option::is_none)
                    && reads_structured(end.when.expr(), layout)
            })
            .collect();
        let structured = model.actions.iter().enumerate().any(|(position, action)| {
            let written = action.updates.iter().enumerate().any(|(field, update)| {
                update.is_some() && layout.number(field).is_none() && layout.truth(field).is_none()
            });
            let read = std::iter::once(&action.guard)
                .chain(action.updates.iter().flatten())
                .any(|code| reads_structured(code.expr(), layout));
            let general = moves.get(position).is_some_and(|planned| {
                matches!(planned.from_row, FromRow::Not) && planned.picked.is_none()
            });
            (written || read) && general
        });
        let flat_model = structured || rules.iter().chain(ends.iter()).any(|on| *on);
        let mut actions: Box<[Option<Marks>]> = model
            .actions
            .iter()
            .enumerate()
            .map(|(position, action)| {
                let each_state = moves
                    .get(position)
                    .is_none_or(|planned| planned.picked.is_some());
                if !flat_model || each_state {
                    return None;
                }
                marks_of(action)
            })
            .collect();
        let acting: Vec<bool> = actions.iter().map(Option::is_some).collect();
        let flat = Flat::of(
            model,
            &placed,
            Wanted {
                rules: &rules,
                ends: &ends,
                actions: &acting,
            },
        );
        for (position, on) in rules.iter_mut().enumerate() {
            *on &= flat.rule_compiled(position);
        }
        for (position, on) in ends.iter_mut().enumerate() {
            *on &= flat.end_compiled(position);
        }
        for (position, marks) in actions.iter_mut().enumerate() {
            if !flat.acts(position) {
                *marks = None;
            }
        }
        let used = rules.iter().chain(&ends).any(|on| *on) || actions.iter().any(Option::is_some);
        Self {
            flat,
            rules,
            ends,
            actions,
            used,
        }
    }
}

fn marks_of(action: &Action) -> Option<Marks> {
    let combinations = input_count(action);
    if combinations <= 1 {
        return Some(Marks::Every);
    }
    let told = action.told_apart();
    if told.iter().flatten().all(|apart| *apart) {
        return Some(Marks::Every);
    }
    if combinations > MOST_MARKED_COMBINATIONS {
        return None;
    }
    Some(Marks::Some(
        (0..combinations)
            .map(|combination| told_apart_at(&told, &digits_of(action, combination)))
            .collect(),
    ))
}

const MOST_MARKED_COMBINATIONS: usize = 1 << 16;

fn reads_structured(expr: &Expr, layout: &RowLayout) -> bool {
    let any = |parts: &mut dyn Iterator<Item = &Expr>| {
        let mut found = false;
        for part in parts {
            found |= reads_structured(part, layout);
        }
        found
    };
    match expr {
        Expr::Field(position) => {
            layout.number(*position).is_none() && layout.truth(*position).is_none()
        }
        Expr::Const(_) | Expr::Local(_) => false,
        Expr::Apply(_, items) | Expr::SetOf(items) | Expr::SeqOf(items) => any(&mut items.iter()),
        Expr::And(left, right) | Expr::Or(left, right) => any(&mut [&**left, &**right].into_iter()),
        Expr::Choose(test, yes, no) => any(&mut [&**test, &**yes, &**no].into_iter()),
        Expr::Bind { value, body, .. } => any(&mut [&**value, &**body].into_iter()),
        Expr::Record(fields) => any(&mut fields.iter().map(|(_, inner)| inner)),
        Expr::Get(inner, _) => reads_structured(inner, layout),
        Expr::With(base, changes) => {
            reads_structured(base, layout) || any(&mut changes.iter().map(|(_, inner)| inner))
        }
        Expr::MapOf(entries) => any(&mut entries.iter().flat_map(|(key, value)| [key, value])),
        Expr::Sweep { source, body, .. } => any(&mut [&**source, &**body].into_iter()),
        Expr::Fold {
            source,
            start,
            body,
            ..
        } => any(&mut [&**source, &**start, &**body].into_iter()),
        _ => true,
    }
}

impl<S: Successors> Expansion<'_, '_, S> {
    #[inline(never)]
    fn general_beside_flat(&mut self, position: usize, planned: &Move<'_>) {
        if planned.repeats() {
            self.values.frame();
            let origin = Origin {
                position,
                base: self.values.base(),
            };
            self.tally = every_input_told_apart(
                planned,
                origin,
                self.values.frame(),
                self.scratch,
                self.found,
                self.sink,
                self.tally,
            );
        } else if planned.combinations == 1 && self.may_go_on_noting_a_time_stop() {
            if !planned.action.inputs.is_empty() {
                set_inputs(planned.action, 0, self.values.frame());
            }
            self.try_once(position, planned);
        } else if let Some(picking) = &planned.picked {
            self.values.frame();
            let origin = Origin {
                position,
                base: self.values.base(),
            };
            self.tally = (picking.walk)(
                picking,
                planned,
                origin,
                self.scratch,
                self.found,
                self.sink,
                self.tally,
            );
        }
    }

    #[inline(never)]
    fn try_flat(
        &mut self,
        position: usize,
        (flat, machine, row): (&Flat, &mut Machine, &[u64]),
        (rows, found): (&mut Vec<u64>, &mut Vec<usize>),
        marks: &Marks,
    ) -> bool {
        let tried = match marks {
            Marks::Every => None,
            Marks::Some(marks) => Some(&**marks),
        };
        if flat
            .act(position, machine, row, tried, (&mut *rows, &mut *found))
            .is_none()
        {
            return false;
        }
        let words = row.len();
        self.scratch.seen.forget();
        for (at, input) in found.iter().enumerate() {
            if !self.may_go_on_noting_a_time_stop() {
                break;
            }
            self.tally.moving.enabled = true;
            let input = *input;
            let start = at.saturating_mul(words);
            let Some(next) = rows.get(start..start.saturating_add(words)) else {
                continue;
            };
            let hash = hash_words(next);
            if self.scratch.seen.first_row(next, hash)
                && self.sink.offer_row(position, input, next, hash)
            {
                self.tally.count();
            }
        }
        true
    }
}

struct Ready<'r> {
    row: Option<&'r [u64]>,
    loaded: Option<bool>,
}

impl Ready<'_> {
    fn ready(&mut self, flat: &Flat, machine: &mut Machine) -> bool {
        match self.row {
            Some(row) => *self.loaded.get_or_insert_with(|| flat.load(machine, row)),
            None => false,
        }
    }
}

impl<S: Successors> Expansion<'_, '_, S> {
    fn flat_ends(
        &mut self,
        expand: &Expand<'_>,
        machine: &mut Machine,
        ready: &mut Ready<'_>,
    ) -> Enabling {
        let on_flat = &expand.from_rows.flat;
        let mut ending = Enabling::default();
        for (position, end) in expand.model.ends.iter().enumerate() {
            let compiled = on_flat.ends.get(position).copied().unwrap_or(false);
            let quick = if compiled && ready.ready(&on_flat.flat, machine) {
                on_flat.flat.end(position, machine)
            } else {
                None
            };
            let packed = expand.from_rows.ends.get(position).and_then(Option::as_ref);
            let judged = match quick {
                Some(answer) => Ok(answer),
                None => self.values.judge(packed, &end.when),
            };
            match judged {
                Ok(true) => ending.enabled = true,
                Ok(false) => {}
                Err(fault) => {
                    self.found.note(Whence::End(position), fault);
                    ending.unsure = true;
                }
            }
        }
        ending
    }
}

impl Expand<'_> {
    fn flat_rules(
        &self,
        values: &mut Values<'_>,
        found: &mut Mark,
        machine: &mut Machine,
        ready: &mut Ready<'_>,
    ) {
        let on_flat = &self.from_rows.flat;
        for (position, rule) in self.model.rules.iter().enumerate() {
            if !asked(self.only_rule, &rule.id) {
                continue;
            }
            let compiled = on_flat.rules.get(position).copied().unwrap_or(false);
            let quick = if compiled && ready.ready(&on_flat.flat, machine) {
                on_flat.flat.rule(position, machine)
            } else {
                None
            };
            let packed = self.from_rows.rules.get(position).and_then(Option::as_ref);
            let judged = match quick {
                Some(answer) => Ok(answer),
                None => values.judge(packed, &rule.holds),
            };
            match judged {
                Ok(true) => {}
                Ok(false) => found.broken.push(position),
                Err(fault) => {
                    let fault = values.told_apart(fault, &rule.holds);
                    found.note(Whence::Rule(position), fault);
                    found.unjudged.push(position);
                }
            }
        }
    }

    #[inline(never)]
    pub(crate) fn state_flat<S: Successors>(
        &self,
        base: Base<'_>,
        outside: Option<usize>,
        sink: &mut S,
        scratch: &mut Scratch,
    ) -> Mark {
        let mut found = Mark {
            outside,
            ..Mark::default()
        };
        if found.outside.is_some() {
            found.cut_short = true;
            return found;
        }
        let model = self.model;
        let on_flat = &self.from_rows.flat;
        let flat = &on_flat.flat;
        let kept = scratch.flat.get_or_insert_with(|| FlatScratch {
            machine: flat.machine(),
            rows: Vec::new(),
            found: Vec::new(),
        });
        let FlatScratch {
            machine,
            rows: flat_rows,
            found: flat_found,
        } = kept;
        let mut ready = Ready {
            row: base.row,
            loaded: None,
        };
        let mut values = Values {
            row: base.row,
            given: base.values,
            spare: Some(&mut scratch.buffers),
            decoder: self.from_rows.decoder.as_ref(),
            fields: model.fields.len(),
            slots: self.slots,
            deadline: self.budget.deadline,
            state: base.values,
            frame: None,
        };
        'judged: {
            self.flat_rules(&mut values, &mut found, machine, &mut ready);
            found.width = values.width();
            if self.asked == Asked::RulesOnly || found.clock == Clock::Stopped {
                break 'judged;
            }
            let mut expansion = Expansion {
                values: &mut values,
                tally: Tally {
                    timer: Timer {
                        deadline: self.budget.deadline,
                        ticks: 0,
                        expired: false,
                    },
                    moving: Enabling::default(),
                    most: self.budget.successors,
                    offered: 0,
                },
                found: &mut found,
                sink,
                scratch: &mut scratch.work,
            };
            for (position, planned) in self.moves.iter().enumerate() {
                let marks = on_flat.actions.get(position).and_then(Option::as_ref);
                let tried = match (marks, base.row) {
                    (Some(marks), Some(row)) if ready.ready(flat, machine) => expansion.try_flat(
                        position,
                        (flat, machine, row),
                        (flat_rows, flat_found),
                        marks,
                    ),
                    _ => false,
                };
                if !tried {
                    expansion.general_beside_flat(position, planned);
                }
                if expansion.found.clock == Clock::Stopped {
                    break 'judged;
                }
                if expansion.sink.done() {
                    break;
                }
            }
            let moving = expansion.tally.moving;
            if !moving.enabled {
                let ending = expansion.flat_ends(self, machine, &mut ready);
                expansion.found.ended = ending.enabled;
                expansion.found.stuck = !ending.enabled && !ending.unsure && !moving.unsure;
            }
            found.width = values.width();
        }
        if let Some(frame) = values.frame.take() {
            scratch.buffers.frame = Some(released(frame));
        }
        found
    }
}
