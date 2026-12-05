use crate::arrows::{Arrow as Edge, Arrows, Edges};
use crate::explore::Search;
use crate::fair::{picks_for, same_way};
use crate::limits::asked;
use crate::outcome::{Path, RuleKind, RuleOutcome, Step, Verdict};
use crate::store::Store;
use earnest_ir::{
    Action, Alone, Code, Eventually, Expression, FairStep, Fairness, Fault, Flat, Frame, PackedTest,
};
use earnest_value::Value;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;
use std::ops::Range;

const NOWHERE: u32 = u32::MAX;
const BITS_IN_A_WORD: usize = 64;
const STAYS: &str = "nothing changes the state from here, so the run can stay in it forever";
const STOPS: &str =
    "the run may stop here, because no step it must take can change the state from here";

fn at(flags: &[bool], state: u32) -> bool {
    usize::try_from(state)
        .ok()
        .and_then(|position| flags.get(position))
        .copied()
        .unwrap_or(false)
}

fn put<T>(list: &mut [T], state: u32, value: T) {
    if let Some(place) = usize::try_from(state)
        .ok()
        .and_then(|position| list.get_mut(position))
    {
        *place = value;
    }
}

fn read(list: &[u32], state: u32) -> u32 {
    usize::try_from(state)
        .ok()
        .and_then(|position| list.get(position))
        .copied()
        .unwrap_or(NOWHERE)
}

enum Quick {
    Packed(PackedTest),
    Flat(usize),
    General,
}

struct Judged {
    starts_here: Bits,
    reached: Bits,
    faulted: Option<(usize, Fault)>,
}

struct Groups {
    of: Vec<u32>,
    sizes: Vec<u32>,
}

struct Visits {
    order: Vec<u32>,
    low: Vec<u32>,
    held: Vec<u32>,
    on_hold: Vec<bool>,
    walk: Vec<(u32, Range<usize>)>,
    next_order: u32,
}

impl Visits {
    fn visit(&mut self, edges: &Edges, state: u32) {
        put(&mut self.order, state, self.next_order);
        put(&mut self.low, state, self.next_order);
        self.next_order = self.next_order.saturating_add(1);
        self.held.push(state);
        put(&mut self.on_hold, state, true);
        self.walk.push((state, edges.span(state)));
    }

    fn lower(&mut self, state: u32, to: u32) {
        let lower = read(&self.low, state).min(to);
        put(&mut self.low, state, lower);
    }
}

fn groups(edges: &Edges, inside: &[bool]) -> Groups {
    let states = inside.len();
    let mut of = vec![NOWHERE; states];
    let mut sizes = Vec::new();
    let mut visits = Visits {
        order: vec![NOWHERE; states],
        low: vec![NOWHERE; states],
        held: Vec::new(),
        on_hold: vec![false; states],
        walk: Vec::new(),
        next_order: 0,
    };
    let all = u32::try_from(states).unwrap_or(NOWHERE);
    for root in 0..all {
        if !at(inside, root) || read(&visits.order, root) != NOWHERE {
            continue;
        }
        visits.visit(edges, root);
        while let Some((state, ahead)) = visits.walk.last_mut() {
            let state = *state;
            if let Some(to) = ahead.next().and_then(|at| edges.target(at)) {
                if !at(inside, to) {
                    continue;
                }
                if read(&visits.order, to) == NOWHERE {
                    visits.visit(edges, to);
                } else if at(&visits.on_hold, to) {
                    visits.lower(state, read(&visits.order, to));
                }
                continue;
            }
            visits.walk.pop();
            if read(&visits.low, state) == read(&visits.order, state) {
                let group = u32::try_from(sizes.len()).unwrap_or(NOWHERE);
                let mut size = 0_u32;
                while let Some(member) = visits.held.pop() {
                    put(&mut visits.on_hold, member, false);
                    put(&mut of, member, group);
                    size = size.saturating_add(1);
                    if member == state {
                        break;
                    }
                }
                sizes.push(size);
            }
            if let Some(&(parent, _)) = visits.walk.last() {
                visits.lower(parent, read(&visits.low, state));
            }
        }
    }
    Groups { of, sizes }
}

enum Depths {
    Levels { starts: Vec<u32>, states: u32 },
    Each(Vec<u32>),
}

impl Depths {
    fn of(store: &Store) -> Self {
        let states = store.len();
        let mut starts: Vec<u32> = Vec::new();
        for id in 0..states {
            let level = match store.parent(id) {
                None => 0,
                Some(parent) => level_of(&starts, parent).saturating_add(1),
            };
            let deepest = starts.len().checked_sub(1);
            match (deepest, u32::try_from(id)) {
                (Some(deepest), _) if level == deepest => {}
                (None, Ok(id)) if level == 0 => starts.push(id),
                (Some(deepest), Ok(id)) if level == deepest.saturating_add(1) => starts.push(id),
                _ => return Self::each(store),
            }
        }
        Self::Levels {
            starts,
            states: u32::try_from(states).unwrap_or(NOWHERE),
        }
    }

    fn each(store: &Store) -> Self {
        let states = store.len();
        let mut depth = vec![0_u32; states];
        for id in 0..states {
            if let Some(parent) = store.parent(id) {
                let above = depth.get(parent).copied().unwrap_or(0).saturating_add(1);
                if let Some(place) = depth.get_mut(id) {
                    *place = above;
                }
            }
        }
        Self::Each(depth)
    }

    fn of_state(&self, state: u32) -> u32 {
        match self {
            Self::Levels { starts, .. } => {
                let level = level_of(starts, usize::try_from(state).unwrap_or(usize::MAX));
                u32::try_from(level).unwrap_or(NOWHERE)
            }
            Self::Each(depth) => read(depth, state),
        }
    }

    fn states(&self) -> u32 {
        match self {
            Self::Levels { states, .. } => *states,
            Self::Each(depth) => u32::try_from(depth.len()).unwrap_or(NOWHERE),
        }
    }
}

fn level_of(starts: &[u32], id: usize) -> usize {
    starts
        .partition_point(|start| usize::try_from(*start).is_ok_and(|start| start <= id))
        .saturating_sub(1)
}

struct Lasso {
    states: Vec<u32>,
    actions: Vec<Option<u32>>,
    repeats_from: Option<usize>,
    stops_with_ways_out: bool,
}

enum Hunted {
    Nothing,
    Run(Lasso),
    Lost,
}

struct Hunt<'h> {
    edges: &'h Edges,
    store: &'h Store,
    fair: &'h [Part],
    possible: &'h [Bits],
    stops: Stops,
    depth: &'h Depths,
}

#[derive(Clone, Copy)]
enum Stops {
    WhereNothingChangesTheState,
    WhereNothingFairChangesTheState,
}

struct Bits {
    words: Vec<u64>,
}

impl Bits {
    fn new(len: usize) -> Self {
        Self {
            words: vec![0; len.div_ceil(BITS_IN_A_WORD)],
        }
    }

    fn get(&self, at: usize) -> bool {
        let (word, bit) = (at / BITS_IN_A_WORD, at % BITS_IN_A_WORD);
        self.words.get(word).is_some_and(|found| {
            found
                .checked_shr(u32::try_from(bit).unwrap_or(0))
                .unwrap_or(0)
                & 1
                == 1
        })
    }

    fn of_flags(flags: &[bool]) -> Self {
        let mut bits = Self::new(flags.len());
        for (at, flag) in flags.iter().enumerate() {
            if *flag {
                bits.set(at);
            }
        }
        bits
    }

    fn holds(&self, state: u32) -> bool {
        self.get(usize::try_from(state).unwrap_or(usize::MAX))
    }

    fn mark(&mut self, state: u32) {
        self.set(usize::try_from(state).unwrap_or(usize::MAX));
    }

    fn set(&mut self, at: usize) {
        let (word, bit) = (at / BITS_IN_A_WORD, at % BITS_IN_A_WORD);
        let mask = 1_u64
            .checked_shl(u32::try_from(bit).unwrap_or(0))
            .unwrap_or(0);
        if let Some(found) = self.words.get_mut(word) {
            *found |= mask;
        }
    }
}

struct Part {
    actions: Vec<u32>,
    alike: Vec<Alike>,
    arrows: Option<Bits>,
    possible: Option<Bits>,
}

impl Part {
    fn counts(&self, (edges, store): (&Edges, &Store), at: usize, edge: &Edge) -> bool {
        match &self.arrows {
            Some(flags) => flags.get(at),
            None => {
                self.actions.contains(&edge.action)
                    || self
                        .alike
                        .iter()
                        .any(|each| each.counts((edges, store), edge))
            }
        }
    }
}

impl Alike {
    fn counts(&self, (edges, store): (&Edges, &Store), edge: &Edge) -> bool {
        let reached = self.actions.contains(&edge.action)
            || (self.any_target
                && edges
                    .toward(edge.from, edge.to)
                    .any(|(_, other)| self.actions.contains(&other.action)));
        reached && changes(store, edge, &self.over)
    }
}

fn changes(store: &Store, edge: &Edge, over: &[usize]) -> bool {
    over.is_empty()
        || !store.same_in(
            usize::try_from(edge.from).unwrap_or(usize::MAX),
            usize::try_from(edge.to).unwrap_or(usize::MAX),
            over,
        )
}

struct Alike {
    actions: Vec<u32>,
    over: Vec<usize>,
    any_target: bool,
}

impl Hunt<'_> {
    fn stays(&self, state: u32) -> bool {
        let nothing_fair_could_happen = !self.possible.iter().any(|flags| flags.holds(state));
        match self.stops {
            Stops::WhereNothingFairChangesTheState => nothing_fair_could_happen,
            Stops::WhereNothingChangesTheState => {
                !self.edges.leaves(state) && nothing_fair_could_happen
            }
        }
    }

    fn doomed(&self, inside: &[bool], groups: &Groups) -> Vec<bool> {
        let count = groups.sizes.len();
        let index = |group: u32| usize::try_from(group).unwrap_or(usize::MAX);
        let mut put_off: Vec<Bits> = self.fair.iter().map(|_| Bits::new(count)).collect();
        let mut taken: Vec<Bits> = self.fair.iter().map(|_| Bits::new(count)).collect();
        let all = u32::try_from(inside.len()).unwrap_or(NOWHERE);
        for state in 0..all {
            let group = read(&groups.of, state);
            if group == NOWHERE || read(&groups.sizes, group) < 2 {
                continue;
            }
            for (number, part) in self.fair.iter().enumerate() {
                let can = self
                    .possible
                    .get(number)
                    .is_some_and(|flags| flags.holds(state));
                if !can && let Some(flags) = put_off.get_mut(number) {
                    flags.set(index(group));
                }
                let inside_the_group = self.edges.indexed(state).any(|(at, edge)| {
                    read(&groups.of, edge.to) == group
                        && part.counts((self.edges, self.store), at, &edge)
                });
                if inside_the_group && let Some(flags) = taken.get_mut(number) {
                    flags.set(index(group));
                }
            }
        }
        (0..all)
            .map(|state| {
                let group = read(&groups.of, state);
                if group == NOWHERE {
                    return false;
                }
                if self.stays(state) {
                    return true;
                }
                if read(&groups.sizes, group) < 2 {
                    return false;
                }
                (0..self.fair.len()).all(|number| {
                    let unfair_to_wait = put_off
                        .get(number)
                        .is_some_and(|flags| flags.get(index(group)));
                    let happens = taken
                        .get(number)
                        .is_some_and(|flags| flags.get(index(group)));
                    unfair_to_wait || happens
                })
            })
            .collect()
    }

    fn way_in(&self, inside: &[bool], triggers: &Bits, doomed: &[bool]) -> Option<Vec<u32>> {
        let all = u32::try_from(inside.len()).unwrap_or(NOWHERE);
        let mut sources: Vec<u32> = (0..all)
            .filter(|state| triggers.holds(*state) && at(inside, *state))
            .collect();
        sources.sort_unstable_by_key(|state| (self.depth.of_state(*state), *state));
        let mut sources = sources.into_iter().peekable();
        let mut seen = vec![false; inside.len()];
        let mut via = vec![NOWHERE; inside.len()];
        let mut frontier: Vec<u32> = Vec::new();
        let mut level = self.depth.of_state(*sources.peek()?);
        loop {
            while let Some(source) = sources.next_if(|state| self.depth.of_state(*state) <= level) {
                if !at(&seen, source) {
                    put(&mut seen, source, true);
                    frontier.push(source);
                }
            }
            frontier.sort_unstable();
            if let Some(found) = frontier.iter().copied().find(|state| at(doomed, *state)) {
                let mut chain = vec![found];
                let mut state = found;
                while read(&via, state) != NOWHERE {
                    state = read(&via, state);
                    chain.push(state);
                }
                chain.reverse();
                return Some(chain);
            }
            let next_level = level.saturating_add(1);
            let mut next = Vec::new();
            while let Some(source) =
                sources.next_if(|state| self.depth.of_state(*state) <= next_level)
            {
                if !at(&seen, source) {
                    put(&mut seen, source, true);
                    next.push(source);
                }
            }
            for state in &frontier {
                for &to in self.edges.targets(*state) {
                    if at(inside, to) && !at(&seen, to) {
                        put(&mut seen, to, true);
                        put(&mut via, to, *state);
                        next.push(to);
                    }
                }
            }
            if next.is_empty() {
                level = self.depth.of_state(*sources.peek()?);
            } else {
                level = next_level;
            }
            frontier = next;
        }
    }

    fn route(
        &self,
        from: u32,
        group: u32,
        groups: &Groups,
        arrived: impl Fn(u32) -> bool,
    ) -> Option<Vec<u32>> {
        let mut via: FxHashMap<u32, u32> = FxHashMap::default();
        let mut queue = VecDeque::from([from]);
        let mut found = None;
        'search: while let Some(state) = queue.pop_front() {
            for &to in self.edges.targets(state) {
                if read(&groups.of, to) != group {
                    continue;
                }
                if arrived(to) {
                    found = Some((to, state));
                    break 'search;
                }
                if to != from && !via.contains_key(&to) {
                    via.insert(to, state);
                    queue.push_back(to);
                }
            }
        }
        let (goal, mut state) = found?;
        let mut chain = vec![goal, state];
        while state != from {
            state = *via.get(&state)?;
            chain.push(state);
        }
        chain.reverse();
        Some(chain)
    }

    fn extend(&self, lasso: &mut Lasso, chain: &[u32]) {
        for pair in chain.windows(2) {
            if let [from, to] = pair {
                lasso.states.push(*to);
                lasso.actions.push(self.edges.first_action(*from, *to));
            }
        }
    }

    fn turn(&self, lasso: &mut Lasso, groups: &Groups) -> Option<()> {
        let home = *lasso.states.last()?;
        let group = read(&groups.of, home);
        let begin = lasso.states.len().saturating_sub(1);
        for (number, part) in self.fair.iter().enumerate() {
            let can = |state: u32| {
                self.possible
                    .get(number)
                    .is_some_and(|flags| flags.holds(state))
            };
            let here = *lasso.states.last()?;
            let waited = lasso.states.iter().skip(begin).any(|state| !can(*state));
            let happened = lasso
                .states
                .windows(2)
                .zip(lasso.actions.iter().skip(1))
                .skip(begin)
                .any(|(pair, taken)| {
                    let (Some(action), [from, to]) = (taken, pair) else {
                        return false;
                    };
                    let edge = Edge {
                        from: *from,
                        to: *to,
                        action: *action,
                    };
                    self.edges
                        .position(edge)
                        .is_some_and(|at| part.counts((self.edges, self.store), at, &edge))
                });
            if waited || happened {
                continue;
            }
            let all = u32::try_from(groups.of.len()).unwrap_or(NOWHERE);
            let waits_somewhere =
                (0..all).any(|state| read(&groups.of, state) == group && !can(state));
            if waits_somewhere {
                let chain = self.route(here, group, groups, |state| !can(state))?;
                self.extend(lasso, &chain);
                continue;
            }
            let takes = |state: u32| {
                self.edges
                    .indexed(state)
                    .find(|(at, edge)| {
                        part.counts((self.edges, self.store), *at, edge)
                            && read(&groups.of, edge.to) == group
                    })
                    .map(|(_, edge)| edge)
            };
            if takes(here).is_none() {
                let chain = self.route(here, group, groups, |state| takes(state).is_some())?;
                self.extend(lasso, &chain);
            }
            let edge = takes(*lasso.states.last()?)?;
            lasso.states.push(edge.to);
            lasso.actions.push(Some(edge.action));
        }
        let here = *lasso.states.last()?;
        if here != home || lasso.states.len().saturating_sub(1) == begin {
            let chain = self.route(here, group, groups, |state| state == home)?;
            self.extend(lasso, &chain);
        }
        lasso.repeats_from = Some(begin);
        Some(())
    }

    fn entered(&self, chain: &[u32]) -> Option<Lasso> {
        let mut before = Vec::new();
        let mut state = *chain.first()?;
        before.push(state);
        while let Some(parent) = usize::try_from(state)
            .ok()
            .and_then(|id| self.store.parent(id))
        {
            state = u32::try_from(parent).ok()?;
            before.push(state);
        }
        before.reverse();
        let mut lasso = Lasso {
            actions: vec![None; before.len()],
            states: before,
            repeats_from: None,
            stops_with_ways_out: false,
        };
        self.extend(&mut lasso, chain);
        Some(lasso)
    }

    fn lasso(&self, judged: &Judged) -> Hunted {
        let inside: Vec<bool> = (0..self.depth.states())
            .map(|state| !judged.reached.holds(state))
            .collect();
        let groups = groups(self.edges, &inside);
        let doomed = self.doomed(&inside, &groups);
        let Some(chain) = self.way_in(&inside, &judged.starts_here, &doomed) else {
            return Hunted::Nothing;
        };
        let Some(mut lasso) = self.entered(&chain) else {
            return Hunted::Lost;
        };
        let last = lasso.states.last().copied().unwrap_or(NOWHERE);
        if self.stays(last) {
            lasso.stops_with_ways_out = self.edges.leaves(last);
            return Hunted::Run(lasso);
        }
        if self.turn(&mut lasso, &groups).is_none() {
            return Hunted::Lost;
        }
        Hunted::Run(lasso)
    }
}

struct Kept {
    edges: Edges,
    depth: Depths,
    fair: Vec<Part>,
    possible: Vec<Bits>,
}

impl Kept {
    fn possible(&self, (store, actions): (&Store, usize), fair: &mut [Part]) -> Vec<Bits> {
        let states = usize::try_from(self.depth.states()).unwrap_or(0);
        let mut found: Vec<Bits> = fair
            .iter_mut()
            .map(|part| part.possible.take().unwrap_or_else(|| Bits::new(states)))
            .collect();
        let mut direct: Vec<Vec<usize>> = vec![Vec::new(); actions];
        for (number, part) in fair.iter().enumerate() {
            if part.arrows.is_some() {
                continue;
            }
            let plain = part.actions.iter();
            let unwatched = part
                .alike
                .iter()
                .filter(|each| each.over.is_empty())
                .flat_map(|each| &each.actions);
            for action in plain.chain(unwatched) {
                if let Some(parts) = usize::try_from(*action)
                    .ok()
                    .and_then(|action| direct.get_mut(action))
                    && !parts.contains(&number)
                {
                    parts.push(number);
                }
            }
        }
        if direct.iter().any(|parts| !parts.is_empty()) {
            self.edges.each_taken(|edge| {
                let parts = usize::try_from(edge.action)
                    .ok()
                    .and_then(|action| direct.get(action));
                for number in parts.into_iter().flatten() {
                    if let Some(flags) = found.get_mut(*number) {
                        flags.mark(edge.from);
                    }
                }
            });
        }
        for (part, flags) in fair.iter_mut().zip(&mut found) {
            let watched = part.alike.iter().any(|each| !each.over.is_empty());
            if part.arrows.is_none() && !watched {
                continue;
            }
            if part.arrows.is_none() {
                let mut counted = Bits::new(self.edges.len());
                for (at, edge) in self.edges.every() {
                    if part.counts((&self.edges, store), at, &edge) {
                        counted.set(at);
                    }
                }
                part.arrows = Some(counted);
            }
            for (at, edge) in self.edges.every() {
                if part.counts((&self.edges, store), at, &edge) {
                    flags.mark(edge.from);
                }
            }
        }
        found
    }

    fn hunt<'k>(
        &'k self,
        store: &'k Store,
        fair: &'k [Part],
        possible: &'k [Bits],
        stops: Stops,
    ) -> Hunt<'k> {
        Hunt {
            edges: &self.edges,
            store,
            fair,
            possible,
            stops,
            depth: &self.depth,
        }
    }
}

struct Walked<'w> {
    number: usize,
    part: &'w [usize],
    steps: Vec<&'w FairStep>,
    narrowed: bool,
}

struct Fair {
    parts: Vec<Part>,
    possible: Vec<Bits>,
}

pub(crate) struct Eventual {
    pub(crate) rules: Vec<RuleOutcome>,
    pub(crate) trouble: Option<(usize, String)>,
}

impl Search<'_> {
    pub(crate) fn judges_runs(&self) -> bool {
        let only_rule = self.limits.only_rule.as_deref();
        self.model
            .runs
            .eventually
            .iter()
            .any(|rule| asked(only_rule, &rule.id))
    }

    fn asked(&self) -> Vec<&Eventually> {
        let only_rule = self.limits.only_rule.as_deref();
        self.model
            .runs
            .eventually
            .iter()
            .filter(|rule| asked(only_rule, &rule.id))
            .collect()
    }

    fn quick_tests<'a>(&self, rules: &[&'a Eventually]) -> (Vec<(Option<Quick>, Quick)>, Flat) {
        let slots = self.store.slots();
        let mut on_flat: Vec<&Expression> = Vec::new();
        let mut quick = |code: &'a Code| {
            if let Some(test) = code.packed_test(&slots, &[]) {
                Quick::Packed(test)
            } else {
                on_flat.push(code.expression());
                Quick::Flat(on_flat.len().saturating_sub(1))
            }
        };
        let mut tests: Vec<(Option<Quick>, Quick)> = rules
            .iter()
            .map(|rule| (rule.after.as_ref().map(&mut quick), quick(&rule.reaches)))
            .collect();
        let flat = Flat::tests(self.model, &self.store.placed(&slots), &on_flat);
        for test in tests
            .iter_mut()
            .flat_map(|(after, reaches)| after.iter_mut().chain([reaches]))
        {
            if let Quick::Flat(position) = test
                && !flat.rule_compiled(*position)
            {
                *test = Quick::General;
            }
        }
        (tests, flat)
    }

    fn judge_runs(&self, rules: &[&Eventually]) -> Vec<Judged> {
        let states = self.store.len();
        let fields = self.model.fields.len();
        let (tests, flat) = self.quick_tests(rules);
        let mut machine = flat.machine();
        let mut judged: Vec<Judged> = rules
            .iter()
            .map(|_| Judged {
                starts_here: Bits::new(states),
                reached: Bits::new(states),
                faulted: None,
            })
            .collect();
        let decoder = self.store.decoder();
        let (mut row, mut values) = (Vec::new(), Vec::new());
        for id in 0..states {
            let is_row = self.store.read_state(id, &mut row, &mut values);
            let is_start = self.store.parent(id).is_none();
            let mut loaded = None;
            for ((rule, (after_test, reaches_test)), found) in
                rules.iter().zip(&tests).zip(&mut judged)
            {
                if found.faulted.is_some() {
                    continue;
                }
                let mut answer = |test: &Quick| {
                    if !is_row {
                        return None;
                    }
                    match test {
                        Quick::Packed(test) => test.holds(&row),
                        Quick::Flat(position) => {
                            if *loaded.get_or_insert_with(|| flat.load(&mut machine, &row)) {
                                flat.rule(*position, &mut machine)
                            } else {
                                None
                            }
                        }
                        Quick::General => None,
                    }
                };
                let quickly = match after_test {
                    None => Some(is_start),
                    Some(test) => answer(test),
                }
                .and_then(|starts| Some((starts, answer(reaches_test)?)));
                let (starts, reaches) = if let Some((starts, reaches)) = quickly {
                    (Ok(starts), Ok(reaches))
                } else {
                    if values.len() != fields {
                        match &decoder {
                            Some(decoder) if is_row => decoder.decode(&row, &mut values),
                            _ => {
                                self.store.read_values(id, &mut row, &mut values);
                            }
                        }
                    }
                    let mut frame = Frame::new(&values, rule.slots);
                    let starts = match &rule.after {
                        Some(after) => after.truth(&mut frame),
                        None => Ok(is_start),
                    };
                    (starts, rule.reaches.truth(&mut frame))
                };
                match (starts, reaches) {
                    (Ok(starts), Ok(reaches)) => {
                        if starts {
                            found.starts_here.set(id);
                        }
                        if reaches {
                            found.reached.set(id);
                        }
                    }
                    (Err(fault), _) | (_, Err(fault)) => found.faulted = Some((id, fault)),
                }
            }
        }
        judged
    }

    fn lasso_path(&self, lasso: &Lasso) -> Path {
        let named = |state: &u32| {
            usize::try_from(*state).map_or_default(|id| self.named(&self.store.state(id)))
        };
        let steps: Vec<Step> = lasso
            .states
            .windows(2)
            .zip(lasso.actions.iter().skip(1))
            .filter_map(|(pair, action)| {
                let [from, to] = pair else { return None };
                let from = usize::try_from(*from).ok()?;
                let to = usize::try_from(*to).ok()?;
                let only = action.and_then(|action| usize::try_from(action).ok());
                self.step_by(from, to, only)
            })
            .collect();
        Path {
            start: lasso.states.first().map_or_default(named),
            steps,
        }
    }

    fn unknown(rule: &Eventually) -> RuleOutcome {
        RuleOutcome {
            id: rule.id.clone(),
            says: rule.says.clone(),
            verdict: Verdict::Unknown,
            path: None,
            kind: RuleKind::Eventually,
            reason: None,
            repeats_from: None,
        }
    }

    fn kept(&self, taken: Option<Arrows>) -> Option<Kept> {
        let arrows = taken.unwrap_or_else(|| self.arrows.clone());
        if arrows.lost {
            return None;
        }
        let states = self.store.len();
        let edges = Edges::of(arrows, states)?;
        let depth = Depths::of(&self.store);
        let fair: Vec<Part> = self
            .model
            .runs
            .fair
            .iter()
            .filter_map(|action| u32::try_from(*action).ok())
            .map(|action| Part {
                actions: vec![action],
                alike: Vec::new(),
                arrows: None,
                possible: None,
            })
            .collect();
        let mut kept = Kept {
            edges,
            depth,
            fair: Vec::new(),
            possible: Vec::new(),
        };
        let mut fair = fair;
        kept.possible = kept.possible((&self.store, self.model.actions.len()), &mut fair);
        kept.fair = fair;
        Some(kept)
    }

    fn parts(&self, fairness: &Fairness, edges: &Edges) -> Option<Vec<Part>> {
        let actions = self.model.actions.len();
        let mut parts: Vec<Part> = Vec::with_capacity(fairness.actions.len());
        let mut walked: Vec<Walked<'_>> = Vec::new();
        for (number, part) in fairness.actions.iter().enumerate() {
            let narrowed = part.iter().any(|position| *position >= actions);
            let steps = self.steps_of(part);
            let plain: Vec<u32> = part
                .iter()
                .filter(|position| **position < actions)
                .filter_map(|position| u32::try_from(*position).ok())
                .collect();
            let alike: Option<Vec<Alike>> = steps.iter().map(|step| self.alike(step)).collect();
            let (arrows, alike) = match alike {
                _ if !narrowed => (None, Vec::new()),
                Some(alike) => (None, alike),
                None if steps.iter().any(|step| step.alone.is_some()) => {
                    walked.push(Walked {
                        number,
                        part,
                        steps,
                        narrowed,
                    });
                    (None, Vec::new())
                }
                None => (Some(self.counted(part, &steps, edges)), Vec::new()),
            };
            parts.push(Part {
                actions: plain,
                alike,
                arrows,
                possible: None,
            });
        }
        if !walked.is_empty() {
            self.walk(&walked, edges, &mut parts)?;
        }
        Some(parts)
    }

    fn alike(&self, step: &FairStep) -> Option<Alike> {
        let (actions, any_target) = match &step.alone {
            None if step.inputs.is_empty() => (vec![u32::try_from(step.action).ok()?], false),
            None => return None,
            Some(alone) => (self.matched(alone)?, true),
        };
        Some(Alike {
            actions,
            over: step.over.clone(),
            any_target,
        })
    }

    fn matched(&self, alone: &Alone) -> Option<Vec<u32>> {
        if self.trouble.is_some() || self.outside.is_some() {
            return None;
        }
        let model = self.model;
        alone
            .actions
            .iter()
            .enumerate()
            .map(|(way, action)| {
                let way_picks = picks_for(&alone.picks, way);
                let found = model
                    .actions
                    .iter()
                    .enumerate()
                    .position(|(position, known)| {
                        same_way(
                            (action, &way_picks),
                            (known, &picks_for(&model.runs.picks, position)),
                        )
                    })?;
                u32::try_from(found).ok()
            })
            .collect()
    }

    fn steps_of(&self, part: &[usize]) -> Vec<&FairStep> {
        let actions = self.model.actions.len();
        part.iter()
            .filter_map(|position| position.checked_sub(actions))
            .filter_map(|step| self.model.runs.fair_steps.get(step))
            .collect()
    }

    fn counted(&self, part: &[usize], steps: &[&FairStep], edges: &Edges) -> Bits {
        let mut flags = Bits::new(edges.len());
        for (at, edge) in edges.every() {
            let action = usize::try_from(edge.action).unwrap_or(usize::MAX);
            let counts = part.contains(&action)
                || steps
                    .iter()
                    .any(|step| step.action == action && self.takes(step, &edge));
            if counts {
                flags.set(at);
            }
        }
        flags
    }

    fn walk(&self, walked: &[Walked<'_>], edges: &Edges, parts: &mut [Part]) -> Option<()> {
        let states = self.store.len();
        let mut possible = vec![Vec::with_capacity(states); walked.len()];
        let mut arrows: Vec<Bits> = walked
            .iter()
            .map(|each| Bits::new(if each.narrowed { edges.len() } else { 0 }))
            .collect();
        let mut ways: Vec<Vec<Option<Vec<Way>>>> = Vec::with_capacity(walked.len());
        for from in 0..states {
            let before = self.store.state(from);
            ways.clear();
            for (each, flags) in walked.iter().zip(&mut possible) {
                let listed: Vec<Option<Vec<Way>>> = each
                    .steps
                    .iter()
                    .map(|step| {
                        step.alone
                            .as_ref()
                            .map(|alone| ways_through(alone, &before))
                    })
                    .collect();
                flags.push(changes_somehow(&each.steps, &listed, &before)?);
                ways.push(listed);
            }
            for (at, edge) in edges.indexed(u32::try_from(from).ok()?) {
                let action = usize::try_from(edge.action).unwrap_or(usize::MAX);
                let mut after: Option<Vec<Value>> = None;
                for ((each, listed), flags) in walked.iter().zip(&ways).zip(&mut arrows) {
                    if !each.narrowed {
                        continue;
                    }
                    let counts = each.part.contains(&action)
                        || self.taken_by_some(
                            &each.steps,
                            listed,
                            (&before, &mut after, &edge),
                            action,
                        )?;
                    if counts {
                        flags.set(at);
                    }
                }
            }
        }
        for ((each, possible), arrows) in walked.iter().zip(possible).zip(arrows) {
            if let Some(part) = parts.get_mut(each.number) {
                part.possible = Some(Bits::of_flags(&possible));
                part.arrows = each.narrowed.then_some(arrows);
            }
        }
        Some(())
    }

    fn taken_by_some(
        &self,
        steps: &[&FairStep],
        ways: &[Option<Vec<Way>>],
        (before, after, edge): (&[Value], &mut Option<Vec<Value>>, &Edge),
        action: usize,
    ) -> Option<bool> {
        for (step, listed) in steps.iter().zip(ways) {
            let counts = match listed {
                Some(listed) if listed.is_empty() => false,
                Some(listed) => {
                    let to = usize::try_from(edge.to).ok()?;
                    let after = after.get_or_insert_with(|| self.store.state(to));
                    taken_alone(listed, &step.over, before, after)?
                }
                None => step.action == action && self.takes(step, edge),
            };
            if counts {
                return Some(true);
            }
        }
        Some(false)
    }

    fn takes(&self, step: &FairStep, edge: &Edge) -> bool {
        let (Ok(from), Ok(to)) = (usize::try_from(edge.from), usize::try_from(edge.to)) else {
            return false;
        };
        let before = self.store.state(from);
        if !step.over.is_empty() {
            let after = self.store.state(to);
            let changes = step
                .over
                .iter()
                .any(|field| before.get(*field) != after.get(*field));
            if !changes {
                return false;
            }
        }
        if step.inputs.is_empty() {
            return true;
        }
        self.inputs_by(from, to, step.action)
            .into_iter()
            .filter_map(|input| self.input_values(step.action, input, &before))
            .any(|values| {
                step.inputs
                    .iter()
                    .all(|(at, value)| values.get(*at) == Some(value))
            })
    }

    fn broken(&self, rule: &Eventually, lasso: &Lasso) -> RuleOutcome {
        let reason = match lasso.repeats_from {
            Some(begin) => format!(
                "steps {} to {} can repeat forever",
                begin.saturating_add(1),
                lasso.states.len().saturating_sub(1)
            ),
            None if lasso.stops_with_ways_out => STOPS.to_owned(),
            None => STAYS.to_owned(),
        };
        RuleOutcome {
            verdict: Verdict::Broken,
            path: Some(self.lasso_path(lasso)),
            reason: Some(reason),
            repeats_from: lasso.repeats_from,
            ..Self::unknown(rule)
        }
    }

    pub(crate) fn eventually(&self, taken: Option<Arrows>) -> Eventual {
        let rules = self.asked();
        let whole = self.reason.is_none() && !self.cut_short && !rules.is_empty();
        let Some(kept) = whole.then(|| self.kept(taken)).flatten() else {
            return Eventual {
                rules: rules.iter().map(|rule| Self::unknown(rule)).collect(),
                trouble: None,
            };
        };
        let hunt = kept.hunt(
            &self.store,
            &kept.fair,
            &kept.possible,
            Stops::WhereNothingChangesTheState,
        );
        let mut trouble = None;
        let mut worked_out: Vec<(&Fairness, Option<Fair>)> = Vec::new();
        let outcomes = rules
            .iter()
            .zip(self.judge_runs(&rules))
            .map(|(rule, judged)| {
                if let Some((id, fault)) = judged.faulted {
                    trouble.get_or_insert_with(|| {
                        let fault = fault.describe();
                        (id, format!("the rule `{}` {fault} in this state", rule.id))
                    });
                    return Self::unknown(rule);
                }
                let hunted = match &rule.fair {
                    None => hunt.lasso(&judged),
                    Some(fairness) => {
                        let known = worked_out.iter().position(|(seen, _)| *seen == fairness);
                        let at = known.unwrap_or_else(|| {
                            let fair = self.parts(fairness, &kept.edges).map(|mut parts| Fair {
                                possible: kept
                                    .possible((&self.store, self.model.actions.len()), &mut parts),
                                parts,
                            });
                            worked_out.push((fairness, fair));
                            worked_out.len().saturating_sub(1)
                        });
                        let Some((
                            _,
                            Some(Fair {
                                parts: fair,
                                possible,
                            }),
                        )) = worked_out.get(at)
                        else {
                            trouble.get_or_insert_with(|| {
                                (
                                    0,
                                    format!(
                                        "the fairness of the rule `{}` is not worked out: an \
                                         action it names faults in a state",
                                        rule.id
                                    ),
                                )
                            });
                            return Self::unknown(rule);
                        };
                        let stops = if fairness.step {
                            Stops::WhereNothingChangesTheState
                        } else {
                            Stops::WhereNothingFairChangesTheState
                        };
                        kept.hunt(&self.store, fair, possible, stops).lasso(&judged)
                    }
                };
                match hunted {
                    Hunted::Run(lasso) => self.broken(rule, &lasso),
                    Hunted::Lost => Self::unknown(rule),
                    Hunted::Nothing => RuleOutcome {
                        verdict: Verdict::Holds,
                        ..Self::unknown(rule)
                    },
                }
            })
            .collect();
        Eventual {
            rules: outcomes,
            trouble,
        }
    }
}

enum Way {
    Gives(Vec<Option<Value>>),
    Faults,
}

fn changes_somehow(
    steps: &[&FairStep],
    ways: &[Option<Vec<Way>>],
    before: &[Value],
) -> Option<bool> {
    for (step, listed) in steps.iter().zip(ways) {
        let Some(listed) = listed else { continue };
        let changes = |next: &[Option<Value>]| {
            next.iter().enumerate().any(|(field, value)| {
                (step.over.is_empty() || step.over.contains(&field))
                    && value
                        .as_ref()
                        .is_some_and(|value| before.get(field) != Some(value))
            })
        };
        if moves(listed, &changes)? {
            return Some(true);
        }
    }
    Some(false)
}

fn taken_alone(ways: &[Way], over: &[usize], before: &[Value], after: &[Value]) -> Option<bool> {
    if !over.is_empty()
        && over
            .iter()
            .all(|field| before.get(*field) == after.get(*field))
    {
        return Some(false);
    }
    let gives = |next: &[Option<Value>]| {
        next.iter().enumerate().all(|(field, value)| {
            value
                .as_ref()
                .is_none_or(|value| after.get(field) == Some(value))
        })
    };
    moves(ways, &gives)
}

fn moves(ways: &[Way], wanted: &dyn Fn(&[Option<Value>]) -> bool) -> Option<bool> {
    for way in ways {
        match way {
            Way::Gives(next) => {
                if wanted(next) {
                    return Some(true);
                }
            }
            Way::Faults => return None,
        }
    }
    Some(false)
}

fn ways_through(alone: &Alone, before: &[Value]) -> Vec<Way> {
    let mut found = Vec::new();
    for (position, action) in alone.actions.iter().enumerate() {
        let mut frame = Frame::new(before, action.slots);
        if listed(alone, (position, action), 0, &mut frame, &mut found).is_none() {
            found.push(Way::Faults);
            break;
        }
    }
    found
}

fn listed(
    alone: &Alone,
    (position, action): (usize, &Action),
    input: usize,
    frame: &mut Frame<'_>,
    found: &mut Vec<Way>,
) -> Option<()> {
    let Some(each) = action.inputs.get(input) else {
        if !action.guard.truth(frame).ok()? {
            return Some(());
        }
        let mut next = Vec::with_capacity(action.updates.len());
        for update in &action.updates {
            next.push(match update {
                Some(code) => Some(code.eval(frame).ok()?),
                None => None,
            });
        }
        found.push(Way::Gives(next));
        return Some(());
    };
    let picked = alone
        .picks
        .iter()
        .find(|pick| pick.action == position && pick.input == input);
    let values: Vec<Value> = match picked {
        Some(pick) => match pick.from.eval(frame).ok()? {
            Value::Set(items) => items.iter().cloned().collect(),
            _ => return None,
        },
        None => each.values.clone(),
    };
    for value in values {
        frame.put(each.slot, value);
        listed(
            alone,
            (position, action),
            input.saturating_add(1),
            frame,
            found,
        )?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::Depths;
    use crate::store::{Lookup, Store, hash_words};
    use earnest_ir::Field;
    use earnest_value::{Domain, Symbols, Value};

    fn store_with_parents(parents: &[Option<usize>]) -> Store {
        let mut symbols = Symbols::default();
        let fields = [Field {
            name: "n".to_owned(),
            symbol: symbols.intern("n"),
            domain: Domain::Int { low: 0, high: 99 },
            starts: Vec::new(),
            guess: None,
        }];
        let mut store = Store::new(&fields, 100, Lookup::Id);
        for (number, parent) in (0_i64..).zip(parents) {
            let mut row = Vec::new();
            assert!(
                store.encode(&[Value::Int(number)], &mut row),
                "in the domain"
            );
            store.place(&row, hash_words(&row), *parent, 100);
        }
        store
    }

    fn depths(store: &Store) -> (bool, Vec<u32>) {
        let depth = Depths::of(store);
        let states = depth.states();
        let each = (0..states).map(|state| depth.of_state(state)).collect();
        (matches!(depth, Depths::Each(_)), each)
    }

    #[test]
    fn a_state_found_after_a_deeper_one_still_gets_the_depth_of_its_parent_plus_one() {
        let in_levels = store_with_parents(&[None, Some(0), Some(0), Some(1), Some(2)]);
        assert_eq!(depths(&in_levels), (false, vec![0, 1, 1, 2, 2]));
        let out_of_levels = store_with_parents(&[None, Some(0), Some(1), Some(0), Some(3)]);
        assert_eq!(depths(&out_of_levels), (true, vec![0, 1, 2, 1, 2]));
    }
}
