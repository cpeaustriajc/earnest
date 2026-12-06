use earnest::model::{Domain, Map, Model, Sequence, Set, exists, forall, model, require};

const MAX_OCCUPANCY: usize = 2;
const NODES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Node {
    N1,
    N2,
    N3,
    N4,
    N5,
    N6,
    N7,
    N8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Key {
    K1,
    K2,
    K3,
    K4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Val {
    X,
    Y,
    Z,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Operator {
    Get,
    Insert,
    Update,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Ret {
    X,
    Y,
    Z,
    Ok,
    Error,
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Phase {
    Ready,
    GetValue,
    FindLeafToAdd,
    WhichToSplit,
    AddToLeaf,
    SplitLeaf,
    SplitInner,
    SplitRootLeaf,
    SplitRootInner,
    UpdateLeaf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Slot {
    node: Node,
    key: Key,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct Btree {
    #[initial(Node::N1)]
    root: Node,
    #[initial(Set::of([]))]
    inner: Set<Node>,
    #[initial(Map::of([
        (Node::N1, Set::of([])),
        (Node::N2, Set::of([])),
        (Node::N3, Set::of([])),
        (Node::N4, Set::of([])),
        (Node::N5, Set::of([])),
        (Node::N6, Set::of([])),
        (Node::N7, Set::of([])),
        (Node::N8, Set::of([])),
    ]))]
    keys_of: Map<Node, Set<Key>>,
    child_of: Map<Slot, Node>,
    last_of: Map<Node, Node>,
    val_of: Map<Slot, Val>,
    #[initial(None)]
    focus: Option<Node>,
    to_split: Sequence<Node, 8>,
    #[initial(None)]
    operator: Option<Operator>,
    #[initial(None)]
    arg_key: Option<Key>,
    #[initial(None)]
    arg_val: Option<Val>,
    #[initial(None)]
    ret: Option<Ret>,
    #[initial(Phase::Ready)]
    phase: Phase,
}

fn rank(key: Key) -> u8 {
    match key {
        Key::K1 => 1,
        Key::K2 => 2,
        Key::K3 => 3,
        Key::K4 => 4,
    }
}

fn slot(node: Node, key: Key) -> Slot {
    Slot { node, key }
}

fn returned(val: Val) -> Ret {
    match val {
        Val::X => Ret::X,
        Val::Y => Ret::Y,
        Val::Z => Ret::Z,
    }
}

fn closest_above(keys: &Set<Key>, key: Key) -> Option<Key> {
    if keys.has(Key::K1) && rank(Key::K1) > rank(key) {
        Some(Key::K1)
    } else if keys.has(Key::K2) && rank(Key::K2) > rank(key) {
        Some(Key::K2)
    } else if keys.has(Key::K3) && rank(Key::K3) > rank(key) {
        Some(Key::K3)
    } else if keys.has(Key::K4) && rank(Key::K4) > rank(key) {
        Some(Key::K4)
    } else {
        None
    }
}

fn is_pivot(keys: &Set<Key>, key: Key) -> bool {
    let smaller = keys.filter(|k| rank(k) < rank(key)).size();
    let larger = keys.filter(|k| rank(k) > rank(key)).size();
    keys.has(key) && (smaller == larger || smaller == larger + 1)
}

fn pivot_of(keys: &Set<Key>) -> Option<Key> {
    if is_pivot(keys, Key::K1) {
        Some(Key::K1)
    } else if is_pivot(keys, Key::K2) {
        Some(Key::K2)
    } else if is_pivot(keys, Key::K3) {
        Some(Key::K3)
    } else if is_pivot(keys, Key::K4) {
        Some(Key::K4)
    } else {
        None
    }
}

fn move_val(vals: &Map<Slot, Val>, from: Node, to: Node, moved: &Set<Key>, key: Key) -> Map<Slot, Val> {
    if !moved.has(key) {
        vals.clone()
    } else if let Some(v) = vals.get(slot(from, key)) {
        vals.delete(slot(from, key)).set(slot(to, key), v)
    } else {
        vals.delete(slot(from, key)).delete(slot(to, key))
    }
}

fn move_vals(vals: &Map<Slot, Val>, from: Node, to: Node, moved: &Set<Key>) -> Map<Slot, Val> {
    let first = move_val(vals, from, to, moved, Key::K1);
    let second = move_val(&first, from, to, moved, Key::K2);
    let third = move_val(&second, from, to, moved, Key::K3);
    move_val(&third, from, to, moved, Key::K4)
}

fn move_child(children: &Map<Slot, Node>, from: Node, to: Node, moved: &Set<Key>, key: Key) -> Map<Slot, Node> {
    if !moved.has(key) {
        children.clone()
    } else if let Some(c) = children.get(slot(from, key)) {
        children.delete(slot(from, key)).set(slot(to, key), c)
    } else {
        children.delete(slot(from, key)).delete(slot(to, key))
    }
}

fn move_children(children: &Map<Slot, Node>, from: Node, to: Node, moved: &Set<Key>) -> Map<Slot, Node> {
    let first = move_child(children, from, to, moved, Key::K1);
    let second = move_child(&first, from, to, moved, Key::K2);
    let third = move_child(&second, from, to, moved, Key::K3);
    move_child(&third, from, to, moved, Key::K4)
}

#[model]
impl Btree {
    fn keys(&self, node: Node) -> Set<Key> {
        self.keys_of.get(node).unwrap_or(Set::of([]))
    }

    fn at_max(&self, node: Node) -> bool {
        self.keys(node).size() == MAX_OCCUPANCY
    }

    fn is_free(&self, node: Node) -> bool {
        !self.inner.has(node) && self.keys(node).is_empty()
    }

    fn child_for(&self, node: Node, key: Key) -> Node {
        let keys = self.keys(node);
        if !self.inner.has(node) {
            node
        } else if keys.every(|k| rank(k) <= rank(key)) {
            self.last_of.get(node).unwrap_or(node)
        } else {
            closest_above(&keys, key).map_or(node, |c| self.child_of.get(slot(node, c)).unwrap_or(node))
        }
    }

    fn find_leaf(&self, key: Key) -> Node {
        let one = self.child_for(self.root, key);
        let two = self.child_for(one, key);
        let three = self.child_for(two, key);
        self.child_for(three, key)
    }

    fn is_parent(&self, parent: Node, node: Node) -> bool {
        self.last_of.get(parent) == Some(node) || exists::<Key>(|k| self.child_of.get(slot(parent, k)) == Some(node))
    }

    fn parent_of(&self, node: Node) -> Option<Node> {
        if self.is_parent(Node::N1, node) {
            Some(Node::N1)
        } else if self.is_parent(Node::N2, node) {
            Some(Node::N2)
        } else if self.is_parent(Node::N3, node) {
            Some(Node::N3)
        } else if self.is_parent(Node::N4, node) {
            Some(Node::N4)
        } else if self.is_parent(Node::N5, node) {
            Some(Node::N5)
        } else if self.is_parent(Node::N6, node) {
            Some(Node::N6)
        } else if self.is_parent(Node::N7, node) {
            Some(Node::N7)
        } else if self.is_parent(Node::N8, node) {
            Some(Node::N8)
        } else {
            None
        }
    }

    fn parent_key_of(&self, parent: Node, node: Node) -> Option<Key> {
        let keys = self.keys(parent);
        if keys.has(Key::K1) && self.child_of.get(slot(parent, Key::K1)) == Some(node) {
            Some(Key::K1)
        } else if keys.has(Key::K2) && self.child_of.get(slot(parent, Key::K2)) == Some(node) {
            Some(Key::K2)
        } else if keys.has(Key::K3) && self.child_of.get(slot(parent, Key::K3)) == Some(node) {
            Some(Key::K3)
        } else if keys.has(Key::K4) && self.child_of.get(slot(parent, Key::K4)) == Some(node) {
            Some(Key::K4)
        } else {
            None
        }
    }

    fn free_node(&self, skip: Option<Node>) -> Option<Node> {
        if self.is_free(Node::N1) && skip != Some(Node::N1) {
            Some(Node::N1)
        } else if self.is_free(Node::N2) && skip != Some(Node::N2) {
            Some(Node::N2)
        } else if self.is_free(Node::N3) && skip != Some(Node::N3) {
            Some(Node::N3)
        } else if self.is_free(Node::N4) && skip != Some(Node::N4) {
            Some(Node::N4)
        } else if self.is_free(Node::N5) && skip != Some(Node::N5) {
            Some(Node::N5)
        } else if self.is_free(Node::N6) && skip != Some(Node::N6) {
            Some(Node::N6)
        } else if self.is_free(Node::N7) && skip != Some(Node::N7) {
            Some(Node::N7)
        } else if self.is_free(Node::N8) && skip != Some(Node::N8) {
            Some(Node::N8)
        } else {
            None
        }
    }

    fn value_returned(&self, node: Node, key: Key) -> Option<Ret> {
        if !self.keys(node).has(key) {
            Some(Ret::Missing)
        } else if let Some(v) = self.val_of.get(slot(node, key)) {
            Some(returned(v))
        } else {
            None
        }
    }

    #[action("a client asks for a key")]
    fn get_req(&self, key: Key) -> Option<Self> {
        require!(self.phase == Phase::Ready);
        Some(Self {
            operator: Some(Operator::Get),
            arg_key: Some(key),
            arg_val: None,
            ret: None,
            phase: Phase::GetValue,
            ..self.clone()
        })
    }

    #[action("the tree looks the key up")]
    fn get_value(&self) -> Option<Self> {
        require!(self.phase == Phase::GetValue);
        let key = self.arg_key?;
        let node = self.find_leaf(key);
        Some(Self { ret: self.value_returned(node, key), phase: Phase::Ready, ..self.clone() })
    }

    #[action("a client asks to insert a key")]
    fn insert_req(&self, key: Key, val: Val) -> Option<Self> {
        require!(self.phase == Phase::Ready);
        Some(Self {
            operator: Some(Operator::Insert),
            arg_key: Some(key),
            arg_val: Some(val),
            ret: None,
            phase: Phase::FindLeafToAdd,
            ..self.clone()
        })
    }

    #[action("a client asks to update a key")]
    fn update_req(&self, key: Key, val: Val) -> Option<Self> {
        require!(self.phase == Phase::Ready);
        Some(Self {
            operator: Some(Operator::Update),
            arg_key: Some(key),
            arg_val: Some(val),
            ret: None,
            focus: Some(self.find_leaf(key)),
            phase: Phase::UpdateLeaf,
            ..self.clone()
        })
    }

    #[action("the tree updates the value in the focused leaf")]
    fn update_leaf(&self) -> Option<Self> {
        require!(self.phase == Phase::UpdateLeaf);
        let key = self.arg_key?;
        let val = self.arg_val?;
        let leaf = self.focus?;
        if self.keys(leaf).has(key) {
            return Some(Self {
                val_of: self.val_of.set(slot(leaf, key), val),
                ret: Some(Ret::Ok),
                phase: Phase::Ready,
                focus: None,
                ..self.clone()
            });
        }
        Some(Self { ret: Some(Ret::Error), phase: Phase::Ready, focus: None, ..self.clone() })
    }

    #[action("the tree finds the leaf to add to")]
    fn find_leaf_to_add(&self) -> Option<Self> {
        require!(self.phase == Phase::FindLeafToAdd);
        let key = self.arg_key?;
        let leaf = self.find_leaf(key);
        if self.at_max(leaf) {
            return Some(Self {
                focus: Some(leaf),
                to_split: Sequence::of([leaf]),
                phase: Phase::WhichToSplit,
                ..self.clone()
            });
        }
        Some(Self { focus: Some(leaf), to_split: Sequence::of([]), phase: Phase::AddToLeaf, ..self.clone() })
    }

    #[action("the tree picks the node to split")]
    fn which_to_split(&self) -> Option<Self> {
        require!(self.phase == Phase::WhichToSplit);
        let node = self.to_split.last()?;
        if node == self.root {
            let next = if self.inner.has(node) { Phase::SplitRootInner } else { Phase::SplitRootLeaf };
            return Some(Self { phase: next, ..self.clone() });
        }
        let parent = self.parent_of(node)?;
        if self.at_max(parent) {
            return Some(Self { to_split: self.to_split.push(parent), ..self.clone() });
        }
        let next = if self.inner.has(node) { Phase::SplitInner } else { Phase::SplitLeaf };
        Some(Self { phase: next, ..self.clone() })
    }

    #[action("the tree adds the key to the focused leaf")]
    fn add_to_leaf(&self) -> Option<Self> {
        require!(self.phase == Phase::AddToLeaf);
        let key = self.arg_key?;
        let val = self.arg_val?;
        let leaf = self.focus?;
        if self.keys(leaf).has(key) {
            return Some(Self { ret: Some(Ret::Error), phase: Phase::Ready, ..self.clone() });
        }
        Some(Self {
            ret: Some(Ret::Ok),
            keys_of: self.keys_of.set(leaf, self.keys(leaf).add(key)),
            val_of: self.val_of.set(slot(leaf, key), val),
            phase: Phase::Ready,
            ..self.clone()
        })
    }

    #[action("the tree splits a leaf below a parent with room")]
    fn split_leaf(&self) -> Option<Self> {
        require!(self.phase == Phase::SplitLeaf);
        let first = self.to_split.last()?;
        let second = self.free_node(None)?;
        let keys = self.keys(first);
        let pivot = pivot_of(&keys)?;
        let parent = self.parent_of(first)?;
        let low = keys.filter(|k| rank(k) < rank(pivot));
        let high = keys.filter(|k| rank(k) >= rank(pivot));
        let key = self.arg_key?;
        let keys_after = self
            .keys_of
            .set(parent, self.keys(parent).add(pivot))
            .set(first, low)
            .set(second, high.clone());
        let is_last = self.last_of.get(parent) == Some(first);
        let children = self.child_of.set(slot(parent, pivot), first);
        let at = self.parent_key_of(parent, first);
        let children = if is_last {
            children
        } else if let Some(a) = at {
            children.set(slot(parent, a), second)
        } else {
            children
        };
        let lasts = if is_last { self.last_of.set(parent, second) } else { self.last_of.clone() };
        Some(Self {
            keys_of: keys_after,
            child_of: children,
            last_of: lasts,
            val_of: move_vals(&self.val_of, first, second, &high),
            phase: Phase::AddToLeaf,
            focus: Some(if rank(key) < rank(pivot) { first } else { second }),
            ..self.clone()
        })
    }

    #[action("the tree splits a leaf that is the root")]
    fn split_root_leaf(&self) -> Option<Self> {
        require!(self.phase == Phase::SplitRootLeaf);
        let first = self.to_split.last()?;
        let second = self.free_node(None)?;
        let new_root = self.free_node(Some(second))?;
        let keys = self.keys(first);
        let pivot = pivot_of(&keys)?;
        let low = keys.filter(|k| rank(k) < rank(pivot));
        let high = keys.filter(|k| rank(k) >= rank(pivot));
        let key = self.arg_key?;
        Some(Self {
            root: new_root,
            inner: self.inner.add(new_root),
            keys_of: self.keys_of.set(new_root, Set::of([pivot])).set(first, low).set(second, high.clone()),
            child_of: self.child_of.set(slot(new_root, pivot), first),
            last_of: self.last_of.set(new_root, second),
            val_of: move_vals(&self.val_of, first, second, &high),
            phase: Phase::AddToLeaf,
            focus: Some(if rank(key) < rank(pivot) { first } else { second }),
            ..self.clone()
        })
    }

    #[action("the tree splits an inner node that is the root")]
    fn split_root_inner(&self) -> Option<Self> {
        require!(self.phase == Phase::SplitRootInner);
        let first = self.to_split.last()?;
        let second = self.free_node(None)?;
        let new_root = self.free_node(Some(second))?;
        let keys = self.keys(first);
        let pivot = pivot_of(&keys)?;
        let low = keys.filter(|k| rank(k) < rank(pivot));
        let high = keys.filter(|k| rank(k) > rank(pivot));
        let lasts = self.last_of.set(new_root, second);
        let lasts = if let Some(c) = self.child_of.get(slot(first, pivot)) { lasts.set(first, c) } else { lasts.delete(first) };
        let lasts = if let Some(l) = self.last_of.get(first) { lasts.set(second, l) } else { lasts.delete(second) };
        Some(Self {
            root: new_root,
            inner: self.inner.add(new_root).add(second),
            keys_of: self.keys_of.set(new_root, Set::of([pivot])).set(first, low).set(second, high.clone()),
            child_of: move_children(&self.child_of, first, second, &high).set(slot(new_root, pivot), first),
            last_of: lasts,
            to_split: Sequence::of([]),
            phase: Phase::AddToLeaf,
            ..self.clone()
        })
    }

    #[rule("Every node has a key set")]
    fn type_ok(&self) -> bool {
        self.keys_of.size() == NODES
    }

    #[rule("Every inner node has a last child")]
    fn inners_must_have_last(&self) -> bool {
        self.inner.every(|n| self.last_of.has(n))
    }

    #[rule("No leaf has a last child")]
    fn leaves_cant_have_last(&self) -> bool {
        self.last_of.keys().every(|n| self.inner.has(n))
    }

    #[rule("A child's keys sit below its parent's key")]
    fn key_order_preserved(&self) -> bool {
        self.inner.every(|n| {
            self.keys(n).every(|k| self.child_of.get(slot(n, k)).is_some_and(|c| self.keys(c).every(|kc| rank(kc) < rank(k))))
        })
    }

    #[rule("No key is in two leaves")]
    fn keys_in_leaves_are_unique(&self) -> bool {
        forall::<Node>(|a| {
            forall::<Node>(|b| {
                a == b || self.inner.has(a) || self.inner.has(b) || self.keys(a).intersect(self.keys(b)).is_empty()
            })
        })
    }

    #[rule("A free node remains")]
    fn free_nodes_remain(&self) -> bool {
        exists::<Node>(|n| self.is_free(n))
    }
}
