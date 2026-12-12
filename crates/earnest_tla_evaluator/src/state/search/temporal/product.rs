use super::{EvaluationFailure, Fairness, FairnessKind, Formula, WitnessEnd};
use std::collections::{HashMap, VecDeque};

use std::time::Instant;

#[derive(Default)]
pub(super) struct Graph {
    memory: crate::memory::MemoryLimit,
    deadline: Option<Instant>,
    indices: HashMap<(usize, Vec<usize>, Vec<usize>), usize>,
    vertices: Vec<Vertex>,
    finite_end: Option<usize>,
}

struct Vertex {
    state: usize,
    required: Vec<usize>,
    events: Vec<usize>,
    parent: Option<usize>,
    outgoing: Vec<usize>,
    incoming: Vec<usize>,
}

impl Graph {
    pub(super) fn new(
        started: Instant,
        limit: Option<std::time::Duration>,
        parents: &[super::super::Parent],
        remaining: &[usize],
        memory: crate::memory::MemoryLimit,
    ) -> Self {
        let mut graph = Self {
            memory,
            deadline: limit.and_then(|duration| started.checked_add(duration)),
            ..Self::default()
        };
        for (index, parent) in parents.iter().enumerate() {
            if graph.expired() {
                break;
            }
            if parent.index().is_none() {
                graph.insert(
                    index,
                    remaining.to_vec(),
                    Vec::new(),
                    None,
                    WitnessEnd::Source,
                );
            }
        }
        graph
    }

    pub(super) fn expired(&self) -> bool {
        self.memory.exhausted()
            || self
                .deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
    }

    pub(super) fn len(&self) -> usize {
        self.vertices.len()
    }
    pub(super) fn state(&self, index: usize) -> usize {
        self.vertices[index].state
    }
    pub(super) fn required(&self, index: usize) -> &[usize] {
        &self.vertices[index].required
    }

    pub(super) fn insert(
        &mut self,
        state: usize,
        required: Vec<usize>,
        events: Vec<usize>,
        parent: Option<usize>,
        end: WitnessEnd,
    ) {
        let accepts = required.is_empty();
        let index = *self
            .indices
            .entry((state, required.clone(), events.clone()))
            .or_insert_with(|| {
                self.vertices.push(Vertex {
                    state,
                    required,
                    events,
                    parent,
                    outgoing: Vec::new(),
                    incoming: Vec::new(),
                });
                self.vertices.len() - 1
            });
        if accepts && self.finite_end.is_none() {
            self.finite_end = match end {
                WitnessEnd::Source => parent,
                WitnessEnd::Target => Some(index),
            };
        }
        if let Some(source) = parent
            && self.vertices[index].incoming.last() != Some(&source)
        {
            self.vertices[source].outgoing.push(index);
            self.vertices[index].incoming.push(source);
        }
    }

    fn finish_order(&self, excluded: &[bool]) -> Vec<usize> {
        let mut seen = excluded.to_vec();
        let mut order = Vec::with_capacity(self.len());
        for root in 0..self.len() {
            if seen[root] {
                continue;
            }
            seen[root] = true;
            let mut stack = vec![(root, self.vertices[root].outgoing.iter())];
            while let Some((index, children)) = stack.last_mut() {
                if self.expired() {
                    return Vec::new();
                }
                if let Some(&child) = children.next() {
                    if !seen[child] {
                        seen[child] = true;
                        stack.push((child, self.vertices[child].outgoing.iter()));
                    }
                } else {
                    order.push(*index);
                    stack.pop();
                }
            }
        }
        order
    }

    fn prefix(&self, index: usize) -> Vec<usize> {
        let mut path = Vec::new();
        let mut current = Some(index);
        while let Some(vertex) = current {
            path.push(self.state(vertex));
            current = self.vertices[vertex].parent;
        }
        path.reverse();
        path
    }

    pub(super) fn counterexample<'name>(
        &self,
        name: &'name str,
        formulas: &[Formula<'_>],
        fairness: &[Fairness],
    ) -> Result<Option<super::Witness<'name>>, EvaluationFailure> {
        if self.expired() {
            return Ok(None);
        }
        if fairness.is_empty()
            && !formulas.iter().any(|formula| {
                matches!(formula, Formula::Always(_))
                    || matches!(formula, Formula::DeferredError(slot) if slot.get().is_some())
            })
        {
            return Ok(self.finite_end.map(|end| super::Witness {
                name,
                path: self.prefix(end),
                start: None,
            }));
        }
        let mut excluded = vec![false; self.len()];
        loop {
            let mut removed = false;
            if let Some((path, start, root)) =
                self.find_cycle(formulas, fairness, &mut excluded, &mut removed)
            {
                for &index in self.required(root) {
                    if let Formula::DeferredError(slot) = &formulas[index]
                        && let Some(error) = slot.get()
                    {
                        return Err(error.as_ref().clone());
                    }
                }
                return Ok(Some(super::Witness {
                    name,
                    path,
                    start: Some(start),
                }));
            }
            if !removed || self.expired() {
                return Ok(None);
            }
        }
    }

    fn find_cycle(
        &self,
        formulas: &[Formula<'_>],
        fairness: &[Fairness],
        excluded: &mut [bool],
        removed: &mut bool,
    ) -> Option<(Vec<usize>, usize, usize)> {
        let mut component = vec![None; self.len()];
        'component: for root in self.finish_order(excluded).into_iter().rev() {
            if component[root].is_some() {
                continue;
            }
            component[root] = Some(root);
            let mut stack = vec![root];
            let mut members = Vec::new();
            while let Some(index) = stack.pop() {
                if self.expired() {
                    return None;
                }
                members.push(index);
                for &previous in &self.vertices[index].incoming {
                    if !excluded[previous] && component[previous].is_none() {
                        component[previous] = Some(root);
                        stack.push(previous);
                    }
                }
            }
            if members.len() == 1 && !self.vertices[root].outgoing.contains(&root) {
                continue;
            }
            let mut witnesses = Vec::new();
            for obligation in self.required(root) {
                if matches!(formulas[*obligation], Formula::Eventually(_)) {
                    let Some(&witness) = members
                        .iter()
                        .find(|&&index| !self.required(index).contains(obligation))
                    else {
                        continue 'component;
                    };
                    witnesses.push(witness);
                }
            }
            for condition in fairness {
                if self.expired() {
                    return None;
                }
                let occurred =
                    |index: usize| self.vertices[index].events.contains(&condition.taken);
                let enabled =
                    |index: usize| self.vertices[index].events.contains(&condition.enabled);
                if let Some(&taken) = members.iter().filter(|&&index| occurred(index)).min() {
                    witnesses.push(taken);
                } else if condition.kind == FairnessKind::Weak {
                    let Some(&disabled) = members.iter().find(|&&index| !enabled(index)) else {
                        continue 'component;
                    };
                    witnesses.push(disabled);
                } else if members.iter().any(|&index| enabled(index)) {
                    for &index in &members {
                        if enabled(index) {
                            excluded[index] = true;
                        }
                    }
                    *removed = true;
                    continue 'component;
                }
            }
            let anchor = witnesses.iter().copied().min().unwrap_or(root);
            if self.required(anchor).iter().any(|&obligation| {
                matches!(formulas[obligation], Formula::Eventually(_))
                    && !self.required(root).contains(&obligation)
            }) {
                witnesses.push(root);
            }
            let mut path = self.prefix(anchor);
            let mut start = path.len() - 1;
            let mut source = anchor;
            for target in witnesses {
                if self.expired() {
                    return None;
                }
                if source != target {
                    path.extend(self.route(source, target, &component));
                    source = target;
                }
            }
            if source != anchor || path.len() == start + 1 {
                path.extend(self.route(source, anchor, &component));
            }
            path.pop();
            while start > 0 && path.last() == path.get(start - 1) {
                path.pop();
                start -= 1;
            }
            return Some((path, start, root));
        }
        None
    }

    fn route(&self, source: usize, target: usize, component: &[Option<usize>]) -> Vec<usize> {
        let mut queue = VecDeque::from([source]);
        let mut parent = HashMap::new();
        while let Some(index) = queue.pop_front() {
            if self.expired() {
                return Vec::new();
            }
            for &child in &self.vertices[index].outgoing {
                if child == target {
                    let mut route = vec![self.state(target)];
                    let mut previous = index;
                    while previous != source {
                        route.push(self.state(previous));
                        previous = parent[&previous];
                    }
                    route.reverse();
                    return route;
                }
                if component[child] == component[source]
                    && let std::collections::hash_map::Entry::Vacant(entry) = parent.entry(child)
                {
                    entry.insert(index);
                    queue.push_back(child);
                }
            }
        }
        unreachable!("vertices in one strongly connected component are mutually reachable")
    }
}
