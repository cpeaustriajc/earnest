use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Arrow {
    pub(crate) from: u32,
    pub(crate) to: u32,
    pub(crate) action: u32,
}

impl Arrow {
    pub(crate) fn from(&self) -> usize {
        usize::try_from(self.from).unwrap_or(usize::MAX)
    }

    pub(crate) fn to(&self) -> usize {
        usize::try_from(self.to).unwrap_or(usize::MAX)
    }

    pub(crate) fn action(&self) -> usize {
        usize::try_from(self.action).unwrap_or(usize::MAX)
    }
}

#[derive(Clone, Debug)]
enum Actions {
    Narrow(Vec<u8>),
    Wide(Vec<u32>),
}

impl Default for Actions {
    fn default() -> Self {
        Self::Narrow(Vec::new())
    }
}

impl Actions {
    #[inline]
    fn push(&mut self, action: u32) {
        if let Self::Narrow(narrow) = self {
            if let Ok(small) = u8::try_from(action) {
                narrow.push(small);
                return;
            }
            self.widen();
        }
        if let Self::Wide(wide) = self {
            wide.push(action);
        }
    }

    #[cold]
    #[inline(never)]
    fn widen(&mut self) {
        if let Self::Narrow(narrow) = self {
            *self = Self::Wide(narrow.iter().copied().map(u32::from).collect());
        }
    }

    fn get(&self, at: usize) -> u32 {
        match self {
            Self::Narrow(narrow) => narrow.get(at).copied().map_or(u32::MAX, u32::from),
            Self::Wide(wide) => wide.get(at).copied().unwrap_or(u32::MAX),
        }
    }

    fn set(&mut self, at: usize, action: u32) {
        match self {
            Self::Narrow(narrow) => {
                if let (Some(place), Ok(small)) = (narrow.get_mut(at), u8::try_from(action)) {
                    *place = small;
                }
            }
            Self::Wide(wide) => {
                if let Some(place) = wide.get_mut(at) {
                    *place = action;
                }
            }
        }
    }

    fn truncate(&mut self, kept: usize) {
        match self {
            Self::Narrow(narrow) => narrow.truncate(kept),
            Self::Wide(wide) => wide.truncate(kept),
        }
    }
}

fn index(number: u32) -> usize {
    usize::try_from(number).unwrap_or(usize::MAX)
}

/// The arrows a search took, each a state, the state an action led to from it and the action.
///
/// They come in the order the search took them, which leaves the states in the order of their
/// ids; while they do, each arrow costs its target and its action, and the state it leaves is
/// kept once for all its arrows.
#[derive(Clone, Debug, Default)]
pub(crate) struct Arrows {
    ends: Vec<u32>,
    to: Vec<u32>,
    actions: Actions,
    scattered: Option<Vec<Arrow>>,
    pub(crate) lost: bool,
}

impl Arrows {
    #[inline]
    pub(crate) fn push(&mut self, from: usize, to: usize, action: usize) {
        let count = u32::try_from(self.to.len().saturating_add(1));
        let held = self.ends.len();
        if let (Ok(to), Ok(action), Ok(count), None) = (
            u32::try_from(to),
            u32::try_from(action),
            count,
            &self.scattered,
        ) {
            if from.checked_add(1) == Some(held)
                && let Some(end) = self.ends.last_mut()
            {
                *end = count;
                self.to.push(to);
                self.actions.push(action);
                return;
            }
            if from == held {
                self.ends.push(count);
                self.to.push(to);
                self.actions.push(action);
                return;
            }
        }
        self.push_first(from, to, action);
    }

    #[inline(never)]
    fn push_first(&mut self, from: usize, to: usize, action: usize) {
        let (Ok(from), Ok(to), Ok(action)) = (
            u32::try_from(from),
            u32::try_from(to),
            u32::try_from(action),
        ) else {
            self.lost = true;
            return;
        };
        let arrow = Arrow { from, to, action };
        if let Some(list) = &mut self.scattered {
            list.push(arrow);
            return;
        }
        let Some(count) = u32::try_from(self.to.len())
            .ok()
            .and_then(|count| count.checked_add(1))
        else {
            self.lost = true;
            return;
        };
        let at = index(from);
        if at.saturating_add(1) < self.ends.len() {
            self.scatter().push(arrow);
            return;
        }
        let before = count.saturating_sub(1);
        while self.ends.len() <= at {
            self.ends.push(before);
        }
        self.to.push(to);
        self.actions.push(action);
        if let Some(end) = self.ends.get_mut(at) {
            *end = count;
        }
    }

    #[cold]
    fn scatter(&mut self) -> &mut Vec<Arrow> {
        let list: Vec<Arrow> = self.iter().collect();
        self.ends = Vec::new();
        self.to = Vec::new();
        self.actions = Actions::default();
        self.scattered.insert(list)
    }

    fn span(&self, from: usize) -> Range<usize> {
        let start = from
            .checked_sub(1)
            .and_then(|before| self.ends.get(before))
            .map_or(0, |end| index(*end));
        let end = self.ends.get(from).map_or(start, |end| index(*end));
        start..end
    }

    /// Every arrow, in the order the search took them.
    pub(crate) fn iter(&self) -> impl Iterator<Item = Arrow> + '_ {
        let listed = self.scattered.iter().flatten().copied();
        let held = (0..self.ends.len()).flat_map(move |from| {
            let from_id = u32::try_from(from).unwrap_or(u32::MAX);
            self.span(from).map(move |at| Arrow {
                from: from_id,
                to: self.to.get(at).copied().unwrap_or(u32::MAX),
                action: self.actions.get(at),
            })
        });
        listed.chain(held)
    }

    pub(crate) fn keep_only(&mut self, kept: impl Fn(&Arrow) -> bool) {
        if let Some(list) = &mut self.scattered {
            list.retain(kept);
            return;
        }
        let mut written = 0_usize;
        let mut start = 0_usize;
        for from in 0..self.ends.len() {
            let end = self.ends.get(from).map_or(start, |end| index(*end));
            for at in start..end {
                let arrow = Arrow {
                    from: u32::try_from(from).unwrap_or(u32::MAX),
                    to: self.to.get(at).copied().unwrap_or(u32::MAX),
                    action: self.actions.get(at),
                };
                if kept(&arrow) {
                    if let Some(place) = self.to.get_mut(written) {
                        *place = arrow.to;
                    }
                    self.actions.set(written, arrow.action);
                    written = written.saturating_add(1);
                }
            }
            start = end;
            if let Some(place) = self.ends.get_mut(from) {
                *place = u32::try_from(written).unwrap_or(u32::MAX);
            }
        }
        self.to.truncate(written);
        self.actions.truncate(written);
        while self.ends.last().is_some_and(|last| {
            let before = self
                .ends
                .len()
                .checked_sub(2)
                .and_then(|at| self.ends.get(at));
            before.map_or(*last == 0, |before| before == last)
        }) {
            self.ends.pop();
        }
    }
}

/// The arrows between distinct states, each once, by the state they leave and then by their
/// target and action, as the search of runs walks them.
pub(crate) struct Edges {
    first: Vec<u32>,
    to: Vec<u32>,
    actions: Actions,
}

impl Edges {
    pub(crate) fn of(arrows: Arrows, states: usize) -> Option<Self> {
        let Arrows {
            ends,
            mut to,
            mut actions,
            scattered,
            ..
        } = arrows;
        if let Some(mut list) = scattered {
            list.retain(|arrow| arrow.from != arrow.to);
            list.sort_unstable();
            list.dedup();
            return Self::listed(&list, states);
        }
        let first = match &mut actions {
            Actions::Narrow(narrow) => compact(&ends, &mut to, narrow, states)?,
            Actions::Wide(wide) => compact(&ends, &mut to, wide, states)?,
        };
        Some(Self { first, to, actions })
    }

    fn listed(list: &[Arrow], states: usize) -> Option<Self> {
        let mut first = vec![0_u32; states.saturating_add(1)];
        let mut to = Vec::with_capacity(list.len());
        let mut actions = Actions::default();
        for arrow in list {
            if let Some(count) = first.get_mut(arrow.from().saturating_add(1)) {
                *count = count.checked_add(1)?;
                to.push(arrow.to);
                actions.push(arrow.action);
            }
        }
        let mut total = 0_u32;
        for count in &mut first {
            total = total.checked_add(*count)?;
            *count = total;
        }
        Some(Self { first, to, actions })
    }

    pub(crate) fn len(&self) -> usize {
        self.to.len()
    }

    pub(crate) fn span(&self, from: u32) -> Range<usize> {
        let at = index(from);
        let start = self.first.get(at).map_or(0, |start| index(*start));
        let end = self
            .first
            .get(at.saturating_add(1))
            .map_or(start, |end| index(*end));
        start..end.max(start)
    }

    fn edge(&self, from: u32, at: usize) -> Arrow {
        Arrow {
            from,
            to: self.to.get(at).copied().unwrap_or(u32::MAX),
            action: self.actions.get(at),
        }
    }

    pub(crate) fn target(&self, at: usize) -> Option<u32> {
        self.to.get(at).copied()
    }

    pub(crate) fn targets(&self, from: u32) -> &[u32] {
        self.to.get(self.span(from)).unwrap_or_default()
    }

    pub(crate) fn leaves(&self, from: u32) -> bool {
        !self.span(from).is_empty()
    }

    /// Calls `found` with every edge, as [`Edges::every`] gives them, in one tight loop.
    pub(crate) fn each_taken(&self, mut found: impl FnMut(Arrow)) {
        match &self.actions {
            Actions::Narrow(narrow) => self.each_in(narrow, &mut found),
            Actions::Wide(wide) => self.each_in(wide, &mut found),
        }
    }

    fn each_in<A: Copy + Into<u32>>(&self, actions: &[A], found: &mut impl FnMut(Arrow)) {
        let mut start = 0_usize;
        for (from, end) in self.first.iter().skip(1).enumerate() {
            let end = index(*end);
            let (Some(targets), Some(taken), Ok(from)) = (
                self.to.get(start..end),
                actions.get(start..end),
                u32::try_from(from),
            ) else {
                start = end;
                continue;
            };
            for (to, action) in targets.iter().zip(taken) {
                found(Arrow {
                    from,
                    to: *to,
                    action: (*action).into(),
                });
            }
            start = end;
        }
    }

    pub(crate) fn indexed(&self, from: u32) -> impl Iterator<Item = (usize, Arrow)> + '_ {
        self.span(from).map(move |at| (at, self.edge(from, at)))
    }

    pub(crate) fn every(&self) -> impl Iterator<Item = (usize, Arrow)> + '_ {
        let states = u32::try_from(self.first.len().saturating_sub(1)).unwrap_or(0);
        (0..states).flat_map(move |from| self.indexed(from))
    }

    pub(crate) fn toward(&self, from: u32, to: u32) -> impl Iterator<Item = (usize, Arrow)> + '_ {
        let span = self.span(from);
        let targets = self.to.get(span.clone()).unwrap_or_default();
        let begin = span
            .start
            .saturating_add(targets.partition_point(|target| *target < to));
        (begin..span.end)
            .map(move |at| (at, self.edge(from, at)))
            .take_while(move |(_, edge)| edge.to == to)
    }

    pub(crate) fn position(&self, edge: Arrow) -> Option<usize> {
        self.toward(edge.from, edge.to)
            .find(|(_, found)| found.action == edge.action)
            .map(|(at, _)| at)
    }

    pub(crate) fn first_action(&self, from: u32, to: u32) -> Option<u32> {
        self.toward(from, to).next().map(|(_, edge)| edge.action)
    }
}

fn compact<A: Copy + Ord>(
    ends: &[u32],
    to: &mut Vec<u32>,
    actions: &mut Vec<A>,
    states: usize,
) -> Option<Vec<u32>> {
    let mut first = Vec::with_capacity(states.saturating_add(1));
    first.push(0_u32);
    let mut pairs: Vec<(u32, A)> = Vec::new();
    let (mut start, mut written) = (0_usize, 0_usize);
    for from in 0..states {
        let end = ends.get(from).map_or(start, |end| index(*end));
        let from_id = u32::try_from(from).ok()?;
        let (Some(targets), Some(taken)) = (to.get(start..end), actions.get(start..end)) else {
            first.push(u32::try_from(written).ok()?);
            start = end;
            continue;
        };
        let in_order = targets.iter().all(|target| *target != from_id)
            && targets
                .iter()
                .zip(taken)
                .zip(targets.iter().zip(taken).skip(1))
                .all(|(before, after)| before < after);
        if in_order && written == start {
            written = end;
        } else {
            pairs.clear();
            pairs.extend(
                targets
                    .iter()
                    .copied()
                    .zip(taken.iter().copied())
                    .filter(|(target, _)| *target != from_id),
            );
            pairs.sort_unstable();
            pairs.dedup();
            for (target, action) in &pairs {
                if let (Some(place), Some(kind)) = (to.get_mut(written), actions.get_mut(written)) {
                    *place = *target;
                    *kind = *action;
                }
                written = written.saturating_add(1);
            }
        }
        first.push(u32::try_from(written).ok()?);
        start = end;
    }
    to.truncate(written);
    actions.truncate(written);
    Some(first)
}

#[cfg(test)]
mod tests {
    use super::{Arrow, Arrows, Edges};

    fn arrow(from: u32, to: u32, action: u32) -> Arrow {
        Arrow { from, to, action }
    }

    fn taken(arrows: &[(usize, usize, usize)]) -> Arrows {
        let mut kept = Arrows::default();
        for (from, to, action) in arrows {
            kept.push(*from, *to, *action);
        }
        kept
    }

    fn every(edges: &Edges) -> Vec<Arrow> {
        edges.every().map(|(_, edge)| edge).collect()
    }

    #[test]
    fn arrows_come_back_in_the_order_they_were_taken_in_order_or_not() {
        let in_order = [(0, 1, 2), (0, 0, 1), (2, 1, 300), (2, 0, 0), (5, 2, 1)];
        let kept = taken(&in_order);
        let back: Vec<(usize, usize, usize)> = kept
            .iter()
            .map(|each| (each.from(), each.to(), each.action()))
            .collect();
        assert_eq!(back, in_order, "in the order of the states they leave");
        let out_of_order = [(3, 1, 0), (1, 2, 1), (3, 0, 2), (0, 3, 1)];
        let kept = taken(&out_of_order);
        let back: Vec<(usize, usize, usize)> = kept
            .iter()
            .map(|each| (each.from(), each.to(), each.action()))
            .collect();
        assert_eq!(back, out_of_order, "out of that order");
    }

    #[test]
    fn edges_are_sorted_once_each_without_loops_however_the_arrows_came() {
        let wanted = vec![
            arrow(0, 1, 0),
            arrow(0, 1, 2),
            arrow(0, 2, 1),
            arrow(2, 0, 0),
            arrow(3, 2, 400),
        ];
        let in_order = [
            (0, 2, 1),
            (0, 1, 2),
            (0, 0, 0),
            (0, 1, 0),
            (0, 1, 2),
            (2, 0, 0),
            (2, 2, 1),
            (3, 2, 400),
        ];
        let edges = Edges::of(taken(&in_order), 4).expect("fits");
        assert_eq!(every(&edges), wanted, "taken in order");
        let mut out_of_order = in_order;
        out_of_order.reverse();
        let edges = Edges::of(taken(&out_of_order), 4).expect("fits");
        assert_eq!(every(&edges), wanted, "taken out of order");
        assert_eq!(edges.first_action(0, 1), Some(0));
        assert_eq!(edges.position(arrow(0, 2, 1)), Some(2));
        assert_eq!(edges.position(arrow(0, 2, 0)), None);
        assert_eq!(edges.targets(0), [1, 1, 2]);
        assert!(!edges.leaves(1), "state 1 has no edge");
        let toward: Vec<usize> = edges.toward(0, 1).map(|(at, _)| at).collect();
        assert_eq!(toward, [0, 1]);
    }

    #[test]
    fn keeping_only_some_arrows_keeps_their_order_and_lets_later_states_add_more() {
        let mut kept = taken(&[(0, 1, 0), (1, 2, 0), (1, 0, 1), (2, 3, 0), (3, 0, 0)]);
        kept.keep_only(|each| each.from < 2 && each.to != 2);
        let back: Vec<Arrow> = kept.iter().collect();
        assert_eq!(back, [arrow(0, 1, 0), arrow(1, 0, 1)]);
        kept.push(2, 1, 3);
        let back: Vec<Arrow> = kept.iter().collect();
        assert_eq!(back, [arrow(0, 1, 0), arrow(1, 0, 1), arrow(2, 1, 3)]);
    }
}
