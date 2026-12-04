use crate::eval::OWN_SLOT;
use crate::parts::Binders;
use crate::{Expr, Op, Shelf, Sweep};
use earnest_value::{Sym, Value};
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};
use std::hash::{Hash, Hasher};

const WORTH_KEEPING: u32 = 4;
const PLAIN_STEP: u32 = 1;
const COLLECTION_STEP: u32 = 2;
const LOOKUP_STEP: u32 = 4;

pub(super) const INPUT_TOKEN: usize = OWN_SLOT >> 1;
pub(super) const INPUT_TOKENS: usize = 64;

type Id = usize;

#[derive(Clone, PartialEq, Eq, Hash)]
enum Shape {
    Const(Value),
    Field(usize),
    Local(usize),
    Apply(Op, Vec<Id>),
    And(Id, Id),
    Or(Id, Id),
    Choose(Id, Id, Id),
    Bind(usize, Id, Id),
    Record(Vec<(Sym, Id)>),
    Get(Id, Sym),
    With(Id, Vec<(Sym, Id)>),
    SetOf(Vec<Id>),
    SeqOf(Vec<Id>),
    MapOf(Vec<(Id, Id)>),
    Sweep(Sweep, Shelf, usize, Id, Id),
    Fold(Shelf, Id, Id, usize, usize, Id),
}

impl Shape {
    fn is_a_loop(&self) -> bool {
        matches!(self, Self::Sweep(..) | Self::Fold(..))
    }

    fn each_child(&self, visit: &mut impl FnMut(Id)) {
        match self {
            Self::Const(_) | Self::Field(_) | Self::Local(_) => {}
            Self::Apply(_, items) | Self::SetOf(items) | Self::SeqOf(items) => {
                items.iter().copied().for_each(visit);
            }
            Self::And(left, right) | Self::Or(left, right) => {
                visit(*left);
                visit(*right);
            }
            Self::Choose(test, yes, no) => {
                visit(*test);
                visit(*yes);
                visit(*no);
            }
            Self::Bind(_, value, body) => {
                visit(*value);
                visit(*body);
            }
            Self::Record(fields) => fields.iter().for_each(|(_, inner)| visit(*inner)),
            Self::Get(inner, _) => visit(*inner),
            Self::With(base, changes) => {
                visit(*base);
                for (_, inner) in changes {
                    visit(*inner);
                }
            }
            Self::MapOf(entries) => entries.iter().for_each(|(key, value)| {
                visit(*key);
                visit(*value);
            }),
            Self::Sweep(_, _, _, source, body) => {
                visit(*source);
                visit(*body);
            }
            Self::Fold(_, source, start, _, _, body) => {
                visit(*source);
                visit(*start);
                visit(*body);
            }
        }
    }
}

type Reach = usize;

const READS_NO_LOOP: Reach = usize::MAX;
const READS_A_SLOT_KEPT_APART: Reach = 0;

fn loop_reach(depth: usize) -> Reach {
    depth.saturating_add(1)
}

fn closed_by(reach: Reach, own: Reach) -> Reach {
    if own != READS_A_SLOT_KEPT_APART && reach >= own {
        READS_NO_LOOP
    } else {
        reach
    }
}

#[derive(Clone, Copy)]
struct Reads {
    inputs: Option<u64>,
    by_loops: u64,
    loops: bool,
}

#[derive(Clone, Copy, Default)]
struct Reached {
    times: u32,
    in_group: u32,
    most_in_a_group: u32,
    group: Option<usize>,
}

pub(super) fn every_input(count: usize) -> u64 {
    (0..count.min(INPUT_TOKENS)).fold(0_u64, |all, token| all | (1_u64 << token))
}

struct Node {
    shape: Shape,
    reach: Reach,
    cheap: bool,
    weight: u32,
}

fn step_of(op: Op) -> u32 {
    match op {
        Op::Set(_)
        | Op::Map(_)
        | Op::Seq(_)
        | Op::Power
        | Op::Interval
        | Op::Ascending
        | Op::InTlcOrder => LOOKUP_STEP,
        _ => PLAIN_STEP,
    }
}

struct Canon {
    nodes: Vec<Node>,
    ids: FxHashMap<Shape, Id>,
    held: FxHashMap<Id, usize>,
    loops: Vec<[usize; 2]>,
    depth: usize,
    next: usize,
    scope: Vec<(usize, usize)>,
    kept_apart: FxHashSet<usize>,
    reaches: FxHashMap<usize, Reach>,
    inputs: Vec<Option<usize>>,
}

pub(super) fn prepared(exprs: &[Expr]) -> Option<Vec<Expr>> {
    let mut sketch = Sketch::default();
    if !exprs.iter().any(|expr| sketch.repeats(expr)) {
        return None;
    }
    Some(canonical(exprs))
}

pub(crate) fn canonical(exprs: &[Expr]) -> Vec<Expr> {
    across(&[(exprs, &[])]).into_iter().flatten().collect()
}

pub(super) fn across(groups: &[(&[Expr], &[usize])]) -> Vec<Vec<Expr>> {
    let mut free = FxHashSet::default();
    let mut open = Vec::new();
    for expr in groups.iter().flat_map(|(exprs, _)| exprs.iter()) {
        gather_free(expr, &mut open, &mut free);
    }
    let mut canon = Canon {
        nodes: Vec::new(),
        ids: FxHashMap::default(),
        held: FxHashMap::default(),
        loops: Vec::new(),
        depth: 0,
        next: OWN_SLOT,
        scope: Vec::new(),
        kept_apart: free,
        reaches: FxHashMap::default(),
        inputs: Vec::new(),
    };
    let binders = Binders::of(groups.iter().flat_map(|(exprs, _)| exprs.iter()));
    let roots: Vec<Vec<Id>> = groups
        .iter()
        .map(|(exprs, inputs)| {
            canon.inputs = inputs
                .iter()
                .take(INPUT_TOKENS)
                .map(|slot| (!binders.bound(*slot)).then_some(*slot))
                .collect();
            exprs.iter().map(|expr| canon.visit(expr)).collect()
        })
        .collect();
    let inputs: Vec<usize> = groups.iter().map(|(_, inputs)| inputs.len()).collect();
    let held = canon.held_parts(&roots, &inputs);
    for (id, holds) in held.iter().enumerate() {
        if *holds {
            canon.held_slot(id);
        }
    }
    roots
        .iter()
        .map(|group| group.iter().map(|root| canon.build(*root, &held)).collect())
        .collect()
}

#[derive(Default)]
struct Sketch {
    scope: Vec<(usize, u64, Reach)>,
    depth: usize,
    seen: FxHashSet<u64>,
    repeated: bool,
}

#[derive(Clone, Copy)]
struct Sketched {
    hash: u64,
    weight: u32,
    reach: Reach,
}

fn hash_of(parts: impl Hash) -> u64 {
    let mut hasher = FxHasher::default();
    parts.hash(&mut hasher);
    hasher.finish()
}

impl Sketch {
    fn repeats(&mut self, expr: &Expr) -> bool {
        self.of(expr);
        self.repeated
    }

    fn combined(tag: u8, parts: &[Sketched], step: u32) -> Sketched {
        let mut hasher = FxHasher::default();
        tag.hash(&mut hasher);
        let mut weight = step;
        let mut reach = READS_NO_LOOP;
        for part in parts {
            part.hash.hash(&mut hasher);
            weight = weight.saturating_add(part.weight);
            reach = reach.min(part.reach);
        }
        Sketched {
            hash: hasher.finish(),
            weight,
            reach,
        }
    }

    fn each<'e>(&mut self, tag: u8, parts: impl Iterator<Item = &'e Expr>, step: u32) -> Sketched {
        let mut hasher = FxHasher::default();
        tag.hash(&mut hasher);
        let mut weight = step;
        let mut reach = READS_NO_LOOP;
        for part in parts {
            let part = self.of(part);
            part.hash.hash(&mut hasher);
            weight = weight.saturating_add(part.weight);
            reach = reach.min(part.reach);
        }
        Sketched {
            hash: hasher.finish(),
            weight,
            reach,
        }
    }

    fn named(mut sketched: Sketched, names: impl Iterator<Item = Sym>) -> Sketched {
        for name in names {
            sketched.hash = hash_of((sketched.hash, name));
        }
        sketched
    }

    fn of(&mut self, expr: &Expr) -> Sketched {
        if self.repeated {
            return Sketched {
                hash: 0,
                weight: 0,
                reach: READS_A_SLOT_KEPT_APART,
            };
        }
        let sketched = match expr {
            Expr::Const(value) => Sketched {
                hash: hash_of((0_u8, value)),
                weight: 0,
                reach: READS_NO_LOOP,
            },
            Expr::Field(index) => Sketched {
                hash: hash_of((1_u8, index)),
                weight: 0,
                reach: READS_NO_LOOP,
            },
            Expr::Local(slot) => self.local(*slot),
            Expr::Apply(op, items) => {
                let mut sketched = self.each(3, items.iter(), step_of(*op));
                sketched.hash = hash_of((sketched.hash, op));
                sketched
            }
            Expr::And(left, right) => {
                let parts = [self.of(left), self.of(right)];
                Self::combined(4, &parts, PLAIN_STEP)
            }
            Expr::Or(left, right) => {
                let parts = [self.of(left), self.of(right)];
                Self::combined(5, &parts, PLAIN_STEP)
            }
            Expr::Choose(test, yes, no) => {
                let parts = [self.of(test), self.of(yes), self.of(no)];
                Self::combined(6, &parts, PLAIN_STEP)
            }
            Expr::Bind { slot, value, body } => {
                let value = self.of(value);
                self.scope
                    .push((*slot, hash_of((7_u8, value.hash)), value.reach));
                let body = self.of(body);
                self.scope.pop();
                Self::combined(8, &[value, body], PLAIN_STEP)
            }
            Expr::Record(fields) => {
                let sketched = self.each(9, fields.iter().map(|(_, inner)| inner), COLLECTION_STEP);
                Self::named(sketched, fields.iter().map(|(name, _)| *name))
            }
            Expr::Get(inner, name) => {
                let inner = self.of(inner);
                Self::named(Self::combined(10, &[inner], 0), std::iter::once(*name))
            }
            Expr::With(base, changes) => {
                let parts = std::iter::once(&**base).chain(changes.iter().map(|(_, inner)| inner));
                let sketched = self.each(11, parts, COLLECTION_STEP);
                Self::named(sketched, changes.iter().map(|(name, _)| *name))
            }
            Expr::SetOf(items) => self.each(12, items.iter(), COLLECTION_STEP),
            Expr::SeqOf(items) => self.each(13, items.iter(), COLLECTION_STEP),
            Expr::MapOf(entries) => self.each(
                14,
                entries.iter().flat_map(|(key, value)| [key, value]),
                COLLECTION_STEP,
            ),
            Expr::Sweep { .. } | Expr::Fold { .. } => self.looping(expr),
        };
        if sketched.reach == READS_NO_LOOP
            && sketched.weight >= WORTH_KEEPING
            && !self.seen.insert(sketched.hash)
        {
            self.repeated = true;
        }
        sketched
    }

    fn local(&self, slot: usize) -> Sketched {
        let bound = self.scope.iter().rev().find(|(bound, _, _)| *bound == slot);
        let (hash, reach) = match bound {
            Some((_, hash, reach)) => (*hash, *reach),
            None => (hash_of((2_u8, slot)), READS_NO_LOOP),
        };
        Sketched {
            hash,
            weight: 0,
            reach,
        }
    }

    fn looping(&mut self, expr: &Expr) -> Sketched {
        let (mut sketched, kind) = match expr {
            Expr::Sweep {
                sweep,
                shelf: kind,
                slot,
                source,
                body,
            } => {
                let source = self.of(source);
                self.scope
                    .push((*slot, hash_of((15_u8, self.depth)), loop_reach(self.depth)));
                let body = self.deeper(body);
                self.scope.pop();
                let mut sketched = Self::combined(16, &[source, body], LOOKUP_STEP);
                sketched.hash = hash_of((sketched.hash, sweep));
                (sketched, kind)
            }
            Expr::Fold {
                shelf: kind,
                source,
                start,
                total,
                item,
                body,
            } => {
                let source = self.of(source);
                let start = self.of(start);
                let own = loop_reach(self.depth);
                self.scope.push((*total, hash_of((17_u8, self.depth)), own));
                self.scope.push((*item, hash_of((18_u8, self.depth)), own));
                let body = self.deeper(body);
                self.scope.pop();
                self.scope.pop();
                (
                    Self::combined(19, &[source, start, body], LOOKUP_STEP),
                    kind,
                )
            }
            _ => return self.of(expr),
        };
        sketched.hash = hash_of((sketched.hash, kind));
        sketched.reach = closed_by(sketched.reach, loop_reach(self.depth));
        sketched
    }

    fn deeper(&mut self, body: &Expr) -> Sketched {
        self.depth = self.depth.saturating_add(1);
        let sketched = self.of(body);
        self.depth = self.depth.saturating_sub(1);
        sketched
    }
}

fn gather_free(expr: &Expr, open: &mut Vec<usize>, free: &mut FxHashSet<usize>) {
    match expr {
        Expr::Local(slot) => {
            if !open.contains(slot) {
                free.insert(*slot);
            }
        }
        Expr::Bind { slot, value, body } => {
            gather_free(value, open, free);
            open.push(*slot);
            gather_free(body, open, free);
            open.pop();
        }
        Expr::Sweep {
            slot, source, body, ..
        } => {
            gather_free(source, open, free);
            open.push(*slot);
            gather_free(body, open, free);
            open.pop();
        }
        Expr::Fold {
            source,
            start,
            total,
            item,
            body,
            ..
        } => {
            gather_free(source, open, free);
            gather_free(start, open, free);
            open.push(*total);
            open.push(*item);
            gather_free(body, open, free);
            open.pop();
            open.pop();
        }
        _ => expr.each_part(&mut |part| gather_free(part, open, free)),
    }
}

impl Canon {
    fn visit(&mut self, expr: &Expr) -> Id {
        let shape = match expr {
            Expr::Const(value) => Shape::Const(value.clone()),
            Expr::Field(index) => Shape::Field(*index),
            Expr::Local(slot) => Shape::Local(self.renamed(*slot)),
            Expr::Apply(op, items) => Shape::Apply(*op, self.all(items)),
            Expr::And(left, right) => Shape::And(self.visit(left), self.visit(right)),
            Expr::Or(left, right) => Shape::Or(self.visit(left), self.visit(right)),
            Expr::Choose(test, yes, no) => {
                Shape::Choose(self.visit(test), self.visit(yes), self.visit(no))
            }
            Expr::Bind { slot, value, body } => {
                let value = self.visit(value);
                let held = if self.kept_apart.contains(slot) {
                    self.reaches.insert(*slot, READS_A_SLOT_KEPT_APART);
                    *slot
                } else {
                    self.held_slot(value)
                };
                self.scope.push((*slot, held));
                let body = self.visit(body);
                self.scope.pop();
                Shape::Bind(held, value, body)
            }
            Expr::Record(fields) => Shape::Record(self.all_named(fields)),
            Expr::Get(inner, name) => Shape::Get(self.visit(inner), *name),
            Expr::With(base, changes) => Shape::With(self.visit(base), self.all_named(changes)),
            Expr::SetOf(items) => Shape::SetOf(self.all(items)),
            Expr::SeqOf(items) => Shape::SeqOf(self.all(items)),
            Expr::MapOf(entries) => Shape::MapOf(
                entries
                    .iter()
                    .map(|(key, value)| (self.visit(key), self.visit(value)))
                    .collect(),
            ),
            Expr::Sweep {
                sweep,
                shelf,
                slot,
                source,
                body,
            } => {
                let source = self.visit(source);
                let [item, _] = self.loop_slots();
                let item = self.apart_or(*slot, item);
                self.scope.push((*slot, item));
                self.depth = self.depth.saturating_add(1);
                let body = self.visit(body);
                self.depth = self.depth.saturating_sub(1);
                self.scope.pop();
                Shape::Sweep(*sweep, *shelf, item, source, body)
            }
            Expr::Fold {
                shelf,
                source,
                start,
                total,
                item,
                body,
            } => {
                let source = self.visit(source);
                let start = self.visit(start);
                let [each, so_far] = self.loop_slots();
                let each = self.apart_or(*item, each);
                let so_far = self.apart_or(*total, so_far);
                self.scope.push((*total, so_far));
                self.scope.push((*item, each));
                self.depth = self.depth.saturating_add(1);
                let body = self.visit(body);
                self.depth = self.depth.saturating_sub(1);
                self.scope.pop();
                self.scope.pop();
                Shape::Fold(*shelf, source, start, so_far, each, body)
            }
        };
        self.intern(shape)
    }

    fn all(&mut self, items: &[Expr]) -> Vec<Id> {
        items.iter().map(|item| self.visit(item)).collect()
    }

    fn all_named(&mut self, fields: &[(Sym, Expr)]) -> Vec<(Sym, Id)> {
        fields
            .iter()
            .map(|(name, inner)| (*name, self.visit(inner)))
            .collect()
    }

    fn renamed(&self, slot: usize) -> usize {
        match self
            .scope
            .iter()
            .rev()
            .find(|(original, _)| *original == slot)
        {
            Some((_, renamed)) => *renamed,
            None => self
                .inputs
                .iter()
                .position(|input| *input == Some(slot))
                .map_or(slot, |token| INPUT_TOKEN.saturating_add(token)),
        }
    }

    fn apart_or(&mut self, original: usize, renamed: usize) -> usize {
        if self.kept_apart.contains(&original) {
            self.reaches.insert(original, READS_A_SLOT_KEPT_APART);
            original
        } else {
            renamed
        }
    }

    fn fresh(&mut self) -> usize {
        let taken = self.next;
        self.next = taken.saturating_add(1);
        taken
    }

    fn held_slot(&mut self, value: Id) -> usize {
        if let Some(slot) = self.held.get(&value) {
            return *slot;
        }
        let slot = self.fresh();
        let reach = self.reach(value);
        self.held.insert(value, slot);
        self.reaches.insert(slot, reach);
        slot
    }

    fn loop_slots(&mut self) -> [usize; 2] {
        while self.loops.len() <= self.depth {
            let pair = [self.fresh(), self.fresh()];
            let reach = loop_reach(self.loops.len());
            for slot in pair {
                self.reaches.insert(slot, reach);
            }
            self.loops.push(pair);
        }
        self.loops.get(self.depth).copied().unwrap_or_default()
    }

    fn reach(&self, id: Id) -> Reach {
        self.nodes
            .get(id)
            .map_or(READS_A_SLOT_KEPT_APART, |node| node.reach)
    }

    fn slot_reach(&self, slot: usize) -> Reach {
        self.reaches.get(&slot).copied().unwrap_or(READS_NO_LOOP)
    }

    fn intern(&mut self, shape: Shape) -> Id {
        if let Some(id) = self.ids.get(&shape) {
            return *id;
        }
        let mut reach = READS_NO_LOOP;
        shape.each_child(&mut |child| reach = reach.min(self.reach(child)));
        let reach = match &shape {
            Shape::Local(slot) => self.slot_reach(*slot),
            Shape::Sweep(_, _, item, ..) | Shape::Fold(_, _, _, _, item, _) => {
                closed_by(reach, self.slot_reach(*item))
            }
            _ => reach,
        };
        let cheap = match &shape {
            Shape::Const(_) | Shape::Field(_) | Shape::Local(_) => true,
            Shape::Get(inner, _) => self.cheap(*inner),
            Shape::Apply(Op::SomeOf, items) => items.iter().all(|item| self.cheap(*item)),
            Shape::Bind(slot, _, body) => {
                self.nodes.get(*body).map(|node| &node.shape) == Some(&Shape::Local(*slot))
            }
            _ => false,
        };
        let weight = self.weight_of(&shape);
        let id = self.nodes.len();
        self.nodes.push(Node {
            shape: shape.clone(),
            reach,
            cheap,
            weight,
        });
        self.ids.insert(shape, id);
        id
    }

    fn weight_of(&self, shape: &Shape) -> u32 {
        let step = match shape {
            Shape::Const(_) | Shape::Field(_) | Shape::Local(_) | Shape::Get(..) => 0,
            Shape::Apply(op, _) => step_of(*op),
            Shape::And(..) | Shape::Or(..) | Shape::Choose(..) | Shape::Bind(..) => PLAIN_STEP,
            Shape::Record(_)
            | Shape::With(..)
            | Shape::SetOf(_)
            | Shape::SeqOf(_)
            | Shape::MapOf(_) => COLLECTION_STEP,
            Shape::Sweep(..) | Shape::Fold(..) => LOOKUP_STEP,
        };
        let mut weight = step;
        shape.each_child(&mut |child| {
            weight = weight.saturating_add(self.nodes.get(child).map_or(0, |node| node.weight));
        });
        weight
    }

    fn cheap(&self, id: Id) -> bool {
        self.nodes.get(id).is_some_and(|node| node.cheap)
    }

    fn memoable(&self, id: Id) -> bool {
        self.nodes.get(id).is_some_and(|node| {
            node.reach == READS_NO_LOOP && !node.cheap && node.weight >= WORTH_KEEPING
        })
    }

    fn held_parts(&self, roots: &[Vec<Id>], inputs: &[usize]) -> Vec<bool> {
        let across = self.held_across(roots, inputs);
        let mut reached = vec![Reached::default(); self.nodes.len()];
        for (group, group_roots) in roots.iter().enumerate() {
            for root in group_roots {
                self.count(*root, group, &across, &mut reached);
            }
        }
        reached
            .iter()
            .zip(&across)
            .enumerate()
            .map(|(id, (reached, across))| {
                self.memoable(id)
                    && (reached.most_in_a_group >= 2 || (*across && reached.times >= 2))
            })
            .collect()
    }

    fn held_across(&self, roots: &[Vec<Id>], inputs: &[usize]) -> Vec<bool> {
        let reads = self.reads_of_each();
        let mut fewer = vec![false; self.nodes.len()];
        let mut seen_in: Vec<Option<usize>> = vec![None; self.nodes.len()];
        let mut open = Vec::new();
        for (group, (group_roots, inputs)) in roots.iter().zip(inputs).enumerate() {
            let all = every_input(*inputs);
            open.extend(group_roots.iter().copied());
            while let Some(id) = open.pop() {
                let Some(seen) = seen_in.get_mut(id) else {
                    continue;
                };
                if *seen == Some(group) {
                    continue;
                }
                *seen = Some(group);
                if let (Some(fewer), Some(read)) = (fewer.get_mut(id), reads.get(id)) {
                    *fewer |= read.inputs != Some(all);
                }
                if let Some(node) = self.nodes.get(id) {
                    node.shape.each_child(&mut |child| open.push(child));
                }
            }
        }
        reads
            .iter()
            .zip(&fewer)
            .map(|(read, fewer)| {
                read.loops
                    && read
                        .inputs
                        .is_some_and(|inputs| inputs & !read.by_loops == 0 || *fewer)
            })
            .collect()
    }

    fn reads_of_each(&self) -> Vec<Reads> {
        let bound: FxHashMap<usize, Id> = self.held.iter().map(|(id, slot)| (*slot, *id)).collect();
        let mut reads: Vec<Reads> = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let mut own = Reads {
                inputs: Some(0),
                by_loops: 0,
                loops: false,
            };
            if let Shape::Local(slot) = node.shape {
                let token = slot.wrapping_sub(INPUT_TOKEN);
                if token < INPUT_TOKENS {
                    own.inputs = Some(1_u64 << token);
                } else if let Some(value) = bound.get(&slot).and_then(|id| reads.get(*id)) {
                    own.inputs = value.inputs;
                    own.by_loops = value.by_loops;
                } else if !self.reaches.contains_key(&slot) {
                    own.inputs = None;
                }
            }
            node.shape.each_child(&mut |child| {
                if let Some(part) = reads.get(child) {
                    own.inputs = own.inputs.zip(part.inputs).map(|(one, other)| one | other);
                    own.by_loops |= part.by_loops;
                    own.loops |= part.loops;
                }
            });
            if node.shape.is_a_loop() {
                own.loops = true;
                own.by_loops = own.inputs.unwrap_or(0);
            }
            reads.push(own);
        }
        reads
    }

    fn count(&self, id: Id, group: usize, across: &[bool], reached: &mut [Reached]) {
        let Some(this) = reached.get_mut(id) else {
            return;
        };
        if this.group != Some(group) {
            this.group = Some(group);
            this.in_group = 0;
        }
        this.times = this.times.saturating_add(1);
        this.in_group = this.in_group.saturating_add(1);
        this.most_in_a_group = this.most_in_a_group.max(this.in_group);
        let opened = this.times == 1
            || !self.memoable(id)
            || (this.in_group == 1 && !across.get(id).copied().unwrap_or(false));
        if opened && let Some(node) = self.nodes.get(id) {
            node.shape
                .each_child(&mut |child| self.count(child, group, across, reached));
        }
    }

    fn build(&self, id: Id, held: &[bool]) -> Expr {
        let holds = held.get(id).copied().unwrap_or(false);
        match self.held.get(&id) {
            Some(slot) if holds => Expr::Bind {
                slot: *slot,
                value: Box::new(self.inner(id, held)),
                body: Box::new(Expr::Local(*slot)),
            },
            _ => self.inner(id, held),
        }
    }

    fn inner(&self, id: Id, held: &[bool]) -> Expr {
        let Some(node) = self.nodes.get(id) else {
            return Expr::Const(Value::Null);
        };
        let build = |child: &Id| Box::new(self.build(*child, held));
        let all = |items: &[Id]| -> Vec<Expr> {
            items.iter().map(|item| self.build(*item, held)).collect()
        };
        let all_named = |fields: &[(Sym, Id)]| -> Vec<(Sym, Expr)> {
            fields
                .iter()
                .map(|(name, inner)| (*name, self.build(*inner, held)))
                .collect()
        };
        match &node.shape {
            Shape::Const(value) => Expr::Const(value.clone()),
            Shape::Field(index) => Expr::Field(*index),
            Shape::Local(slot) => Expr::Local(*slot),
            Shape::Apply(op, items) => Expr::Apply(*op, all(items)),
            Shape::And(left, right) => Expr::And(build(left), build(right)),
            Shape::Or(left, right) => Expr::Or(build(left), build(right)),
            Shape::Choose(test, yes, no) => Expr::Choose(build(test), build(yes), build(no)),
            Shape::Bind(slot, value, body) => Expr::Bind {
                slot: *slot,
                value: Box::new(self.inner(*value, held)),
                body: build(body),
            },
            Shape::Record(fields) => Expr::Record(all_named(fields)),
            Shape::Get(inner, name) => Expr::Get(build(inner), *name),
            Shape::With(base, changes) => Expr::With(build(base), all_named(changes)),
            Shape::SetOf(items) => Expr::SetOf(all(items)),
            Shape::SeqOf(items) => Expr::SeqOf(all(items)),
            Shape::MapOf(entries) => Expr::MapOf(
                entries
                    .iter()
                    .map(|(key, value)| (self.build(*key, held), self.build(*value, held)))
                    .collect(),
            ),
            Shape::Sweep(sweep, kind, slot, source, body) => Expr::Sweep {
                sweep: *sweep,
                shelf: *kind,
                slot: *slot,
                source: build(source),
                body: build(body),
            },
            Shape::Fold(kind, source, start, total, item, body) => Expr::Fold {
                shelf: *kind,
                source: build(source),
                start: build(start),
                total: *total,
                item: *item,
                body: build(body),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::across;
    use crate::{Expr, Math, Op, Order, Shelf};
    use earnest_value::Value;

    const FIRST_INPUT: usize = 0;
    const SECOND_INPUT: usize = 1;
    const TOTAL: usize = 2;
    const STEP: usize = 3;

    fn int(number: i64) -> Expr {
        Expr::Const(Value::Int(number))
    }

    fn math(math: Math, left: Expr, right: Expr) -> Expr {
        Expr::Apply(Op::Math(math), vec![left, right])
    }

    fn total_scaled_by(input: usize) -> Expr {
        Expr::Fold {
            shelf: Shelf::Seq,
            source: Box::new(Expr::Field(0)),
            start: Box::new(int(0)),
            total: TOTAL,
            item: STEP,
            body: Box::new(math(
                Math::Add,
                Expr::Local(TOTAL),
                math(Math::Multiply, Expr::Local(STEP), Expr::Local(input)),
            )),
        }
    }

    fn guard_prefix() -> Expr {
        Expr::And(
            Box::new(Expr::Apply(
                Op::Order(Order::GreaterOrEqual),
                vec![Expr::Local(SECOND_INPUT), int(0)],
            )),
            Box::new(Expr::Apply(
                Op::Order(Order::Greater),
                vec![total_scaled_by(FIRST_INPUT), int(0)],
            )),
        )
    }

    fn branch(own_test: Op) -> Expr {
        Expr::And(
            Box::new(guard_prefix()),
            Box::new(Expr::Apply(
                own_test,
                vec![Expr::Local(FIRST_INPUT), int(2)],
            )),
        )
    }

    fn held_in(exprs: &[Expr]) -> Vec<Expr> {
        fn gather(expr: &Expr, found: &mut Vec<Expr>) {
            if let Expr::Bind { slot, value, body } = expr
                && **body == Expr::Local(*slot)
            {
                found.push((**value).clone());
            }
            expr.each_part(&mut |part| gather(part, found));
        }
        let mut found = Vec::new();
        for expr in exprs {
            gather(expr, &mut found);
        }
        found
    }

    fn holds_a_fold(expr: &Expr) -> bool {
        let mut found = matches!(expr, Expr::Fold { .. });
        expr.each_part(&mut |part| found |= holds_a_fold(part));
        found
    }

    const BOTH_INPUTS: [usize; 2] = [FIRST_INPUT, SECOND_INPUT];

    #[test]
    fn a_guard_prefix_that_reads_an_input_its_fold_does_not_is_held_in_no_branch() {
        let first = [branch(Op::Equal)];
        let second = [branch(Op::Differ)];
        let built = across(&[(&first, &BOTH_INPUTS), (&second, &BOTH_INPUTS)]);
        for group in &built {
            let held = held_in(group);
            assert!(
                !held.iter().any(|value| matches!(value, Expr::And(..))),
                "the prefix is worked out in each branch: {held:?}"
            );
            assert!(
                held.iter().any(holds_a_fold),
                "a part with the fold in the prefix is held: {held:?}"
            );
        }
    }

    #[test]
    fn a_sum_of_folds_that_several_actions_read_with_every_input_is_held() {
        let sum = |input: usize| math(Math::Add, total_scaled_by(input), total_scaled_by(input));
        let first = [math(Math::Multiply, sum(FIRST_INPUT), int(2))];
        let second = [sum(SECOND_INPUT)];
        let built = across(&[(&first, &[FIRST_INPUT]), (&second, &[SECOND_INPUT])]);
        for group in &built {
            let held = held_in(group);
            assert!(
                held.iter()
                    .any(|value| matches!(value, Expr::Apply(Op::Math(Math::Add), _))),
                "the sum is held: {held:?}"
            );
        }
    }

    #[test]
    fn a_part_that_one_group_repeats_is_held_in_every_group_that_reads_it() {
        let first = [branch(Op::Equal), guard_prefix()];
        let second = [branch(Op::Differ)];
        let built = across(&[(&first, &BOTH_INPUTS), (&second, &BOTH_INPUTS)]);
        for group in &built {
            let held = held_in(group);
            assert!(
                held.iter().any(|value| matches!(value, Expr::And(..))),
                "the prefix is held: {held:?}"
            );
        }
    }
}
