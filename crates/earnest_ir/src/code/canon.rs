use crate::eval::OWN_SLOT;
use crate::parts::Binders;
use crate::{Expression, Operator, Shelf, Sweep};
use earnest_value::{Symbol, Value};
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
    Apply(Operator, Vec<Id>),
    And(Id, Id),
    Or(Id, Id),
    Choose(Id, Id, Id),
    Bind(usize, Id, Id),
    Record(Vec<(Symbol, Id)>),
    Get(Id, Symbol),
    With(Id, Vec<(Symbol, Id)>),
    SetOf(Vec<Id>),
    SequenceOf(Vec<Id>),
    MapOf(Vec<(Id, Id)>),
    Sweep(Sweep, Shelf, usize, Id, Id),
    Fold(Shelf, Id, Id, usize, usize, Id),
}

impl Shape {
    fn each_child(&self, visit: &mut impl FnMut(Id)) {
        match self {
            Self::Const(_) | Self::Field(_) | Self::Local(_) => {}
            Self::Apply(_, items) | Self::SetOf(items) | Self::SequenceOf(items) => {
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

struct Node {
    shape: Shape,
    reach: Reach,
    cheap: bool,
    weight: u32,
}

fn step_of(operator: Operator) -> u32 {
    match operator {
        Operator::Set(_)
        | Operator::Map(_)
        | Operator::Sequence(_)
        | Operator::Power
        | Operator::Interval
        | Operator::Ascending
        | Operator::InTlcOrder => LOOKUP_STEP,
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

pub(super) fn prepared(expressions: &[Expression]) -> Option<Vec<Expression>> {
    let mut sketch = Sketch::default();
    if !expressions
        .iter()
        .any(|expression| sketch.repeats(expression))
    {
        return None;
    }
    Some(canonical(expressions))
}

pub(crate) fn canonical(expressions: &[Expression]) -> Vec<Expression> {
    across(&[(expressions, &[])])
        .into_iter()
        .flatten()
        .collect()
}

pub(super) fn across(groups: &[(&[Expression], &[usize])]) -> Vec<Vec<Expression>> {
    let mut free = FxHashSet::default();
    let mut open = Vec::new();
    for expression in groups
        .iter()
        .flat_map(|(expressions, _)| expressions.iter())
    {
        gather_free(expression, &mut open, &mut free);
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
    let binders = Binders::of(
        groups
            .iter()
            .flat_map(|(expressions, _)| expressions.iter()),
    );
    let roots: Vec<Vec<Id>> = groups
        .iter()
        .map(|(expressions, inputs)| {
            canon.inputs = inputs
                .iter()
                .take(INPUT_TOKENS)
                .map(|slot| (!binders.bound(*slot)).then_some(*slot))
                .collect();
            expressions
                .iter()
                .map(|expression| canon.visit(expression))
                .collect()
        })
        .collect();
    let mut counts = vec![0_u32; canon.nodes.len()];
    for root in roots.iter().flatten() {
        canon.count(*root, &mut counts);
    }
    for (id, count) in counts.iter().enumerate() {
        if *count >= 2 && canon.memoable(id) {
            canon.held_slot(id);
        }
    }
    roots
        .iter()
        .map(|group| {
            group
                .iter()
                .map(|root| canon.build(*root, &counts))
                .collect()
        })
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
    fn repeats(&mut self, expression: &Expression) -> bool {
        self.of(expression);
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

    fn each<'e>(
        &mut self,
        tag: u8,
        parts: impl Iterator<Item = &'e Expression>,
        step: u32,
    ) -> Sketched {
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

    fn named(mut sketched: Sketched, names: impl Iterator<Item = Symbol>) -> Sketched {
        for name in names {
            sketched.hash = hash_of((sketched.hash, name));
        }
        sketched
    }

    fn of(&mut self, expression: &Expression) -> Sketched {
        if self.repeated {
            return Sketched {
                hash: 0,
                weight: 0,
                reach: READS_A_SLOT_KEPT_APART,
            };
        }
        let sketched = match expression {
            Expression::Const(value) => Sketched {
                hash: hash_of((0_u8, value)),
                weight: 0,
                reach: READS_NO_LOOP,
            },
            Expression::Field(index) => Sketched {
                hash: hash_of((1_u8, index)),
                weight: 0,
                reach: READS_NO_LOOP,
            },
            Expression::Local(slot) => self.local(*slot),
            Expression::Apply(operator, items) => {
                let mut sketched = self.each(3, items.iter(), step_of(*operator));
                sketched.hash = hash_of((sketched.hash, operator));
                sketched
            }
            Expression::And(left, right) => {
                let parts = [self.of(left), self.of(right)];
                Self::combined(4, &parts, PLAIN_STEP)
            }
            Expression::Or(left, right) => {
                let parts = [self.of(left), self.of(right)];
                Self::combined(5, &parts, PLAIN_STEP)
            }
            Expression::Choose(test, yes, no) => {
                let parts = [self.of(test), self.of(yes), self.of(no)];
                Self::combined(6, &parts, PLAIN_STEP)
            }
            Expression::Bind { slot, value, body } => {
                let value = self.of(value);
                self.scope
                    .push((*slot, hash_of((7_u8, value.hash)), value.reach));
                let body = self.of(body);
                self.scope.pop();
                Self::combined(8, &[value, body], PLAIN_STEP)
            }
            Expression::Record(fields) => {
                let sketched = self.each(9, fields.iter().map(|(_, inner)| inner), COLLECTION_STEP);
                Self::named(sketched, fields.iter().map(|(name, _)| *name))
            }
            Expression::Get(inner, name) => {
                let inner = self.of(inner);
                Self::named(Self::combined(10, &[inner], 0), std::iter::once(*name))
            }
            Expression::With(base, changes) => {
                let parts = std::iter::once(&**base).chain(changes.iter().map(|(_, inner)| inner));
                let sketched = self.each(11, parts, COLLECTION_STEP);
                Self::named(sketched, changes.iter().map(|(name, _)| *name))
            }
            Expression::SetOf(items) => self.each(12, items.iter(), COLLECTION_STEP),
            Expression::SequenceOf(items) => self.each(13, items.iter(), COLLECTION_STEP),
            Expression::MapOf(entries) => self.each(
                14,
                entries.iter().flat_map(|(key, value)| [key, value]),
                COLLECTION_STEP,
            ),
            Expression::Sweep { .. } | Expression::Fold { .. } => self.looping(expression),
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

    fn looping(&mut self, expression: &Expression) -> Sketched {
        let (mut sketched, kind) = match expression {
            Expression::Sweep {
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
            Expression::Fold {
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
            _ => return self.of(expression),
        };
        sketched.hash = hash_of((sketched.hash, kind));
        sketched.reach = closed_by(sketched.reach, loop_reach(self.depth));
        sketched
    }

    fn deeper(&mut self, body: &Expression) -> Sketched {
        self.depth = self.depth.saturating_add(1);
        let sketched = self.of(body);
        self.depth = self.depth.saturating_sub(1);
        sketched
    }
}

fn gather_free(expression: &Expression, open: &mut Vec<usize>, free: &mut FxHashSet<usize>) {
    match expression {
        Expression::Local(slot) => {
            if !open.contains(slot) {
                free.insert(*slot);
            }
        }
        Expression::Bind { slot, value, body } => {
            gather_free(value, open, free);
            open.push(*slot);
            gather_free(body, open, free);
            open.pop();
        }
        Expression::Sweep {
            slot, source, body, ..
        } => {
            gather_free(source, open, free);
            open.push(*slot);
            gather_free(body, open, free);
            open.pop();
        }
        Expression::Fold {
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
        _ => expression.each_part(&mut |part| gather_free(part, open, free)),
    }
}

impl Canon {
    fn visit(&mut self, expression: &Expression) -> Id {
        let shape = match expression {
            Expression::Const(value) => Shape::Const(value.clone()),
            Expression::Field(index) => Shape::Field(*index),
            Expression::Local(slot) => Shape::Local(self.renamed(*slot)),
            Expression::Apply(operator, items) => Shape::Apply(*operator, self.all(items)),
            Expression::And(left, right) => Shape::And(self.visit(left), self.visit(right)),
            Expression::Or(left, right) => Shape::Or(self.visit(left), self.visit(right)),
            Expression::Choose(test, yes, no) => {
                Shape::Choose(self.visit(test), self.visit(yes), self.visit(no))
            }
            Expression::Bind { slot, value, body } => {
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
            Expression::Record(fields) => Shape::Record(self.all_named(fields)),
            Expression::Get(inner, name) => Shape::Get(self.visit(inner), *name),
            Expression::With(base, changes) => {
                Shape::With(self.visit(base), self.all_named(changes))
            }
            Expression::SetOf(items) => Shape::SetOf(self.all(items)),
            Expression::SequenceOf(items) => Shape::SequenceOf(self.all(items)),
            Expression::MapOf(entries) => Shape::MapOf(
                entries
                    .iter()
                    .map(|(key, value)| (self.visit(key), self.visit(value)))
                    .collect(),
            ),
            Expression::Sweep {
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
            Expression::Fold {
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

    fn all(&mut self, items: &[Expression]) -> Vec<Id> {
        items.iter().map(|item| self.visit(item)).collect()
    }

    fn all_named(&mut self, fields: &[(Symbol, Expression)]) -> Vec<(Symbol, Id)> {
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
            Shape::Apply(Operator::SomeOf, items) => items.iter().all(|item| self.cheap(*item)),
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
            Shape::Apply(operator, _) => step_of(*operator),
            Shape::And(..) | Shape::Or(..) | Shape::Choose(..) | Shape::Bind(..) => PLAIN_STEP,
            Shape::Record(_)
            | Shape::With(..)
            | Shape::SetOf(_)
            | Shape::SequenceOf(_)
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

    fn count(&self, id: Id, counts: &mut [u32]) {
        let Some(count) = counts.get_mut(id) else {
            return;
        };
        *count = count.saturating_add(1);
        let first = *count == 1;
        if (first || !self.memoable(id))
            && let Some(node) = self.nodes.get(id)
        {
            node.shape
                .each_child(&mut |child| self.count(child, counts));
        }
    }

    fn build(&self, id: Id, counts: &[u32]) -> Expression {
        let repeated = counts.get(id).is_some_and(|count| *count >= 2);
        match self.held.get(&id) {
            Some(slot) if repeated && self.memoable(id) => Expression::Bind {
                slot: *slot,
                value: Box::new(self.inner(id, counts)),
                body: Box::new(Expression::Local(*slot)),
            },
            _ => self.inner(id, counts),
        }
    }

    fn inner(&self, id: Id, counts: &[u32]) -> Expression {
        let Some(node) = self.nodes.get(id) else {
            return Expression::Const(Value::Null);
        };
        let build = |child: &Id| Box::new(self.build(*child, counts));
        let all = |items: &[Id]| -> Vec<Expression> {
            items.iter().map(|item| self.build(*item, counts)).collect()
        };
        let all_named = |fields: &[(Symbol, Id)]| -> Vec<(Symbol, Expression)> {
            fields
                .iter()
                .map(|(name, inner)| (*name, self.build(*inner, counts)))
                .collect()
        };
        match &node.shape {
            Shape::Const(value) => Expression::Const(value.clone()),
            Shape::Field(index) => Expression::Field(*index),
            Shape::Local(slot) => Expression::Local(*slot),
            Shape::Apply(operator, items) => Expression::Apply(*operator, all(items)),
            Shape::And(left, right) => Expression::And(build(left), build(right)),
            Shape::Or(left, right) => Expression::Or(build(left), build(right)),
            Shape::Choose(test, yes, no) => Expression::Choose(build(test), build(yes), build(no)),
            Shape::Bind(slot, value, body) => Expression::Bind {
                slot: *slot,
                value: Box::new(self.inner(*value, counts)),
                body: build(body),
            },
            Shape::Record(fields) => Expression::Record(all_named(fields)),
            Shape::Get(inner, name) => Expression::Get(build(inner), *name),
            Shape::With(base, changes) => Expression::With(build(base), all_named(changes)),
            Shape::SetOf(items) => Expression::SetOf(all(items)),
            Shape::SequenceOf(items) => Expression::SequenceOf(all(items)),
            Shape::MapOf(entries) => Expression::MapOf(
                entries
                    .iter()
                    .map(|(key, value)| (self.build(*key, counts), self.build(*value, counts)))
                    .collect(),
            ),
            Shape::Sweep(sweep, kind, slot, source, body) => Expression::Sweep {
                sweep: *sweep,
                shelf: *kind,
                slot: *slot,
                source: build(source),
                body: build(body),
            },
            Shape::Fold(kind, source, start, total, item, body) => Expression::Fold {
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
