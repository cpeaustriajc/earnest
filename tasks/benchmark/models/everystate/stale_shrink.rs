use earnest::model::{Domain, Map, Model, Sequence, Set, model, require};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Node {
    N1,
    N2,
    N3,
    N4,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Snapshot {
    holders: Set<Node>,
    announcers: Set<Node>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Alarm {
    #[range(0, 59)]
    at: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Verdict {
    Go,
    Wait,
    Withdraw,
}

const NODES: usize = 4;
const MIN_HOLDERS: usize = 1;
const MAX_VIEW_AGE: usize = 2;
const WAIT: u8 = 4;
const SPAN: u8 = 9;
const HORIZON: u8 = 55;

fn rank(node: Node) -> u8 {
    match node {
        Node::N1 => 1,
        Node::N2 => 2,
        Node::N3 => 3,
        Node::N4 => 4,
    }
}

fn everyone() -> Set<Node> {
    Set::of([Node::N1, Node::N2, Node::N3, Node::N4])
}

fn verdict(who: Node, view: &Snapshot) -> Verdict {
    let others = view.holders.delete(who).subtract(&view.announcers.delete(who));
    let lower = view.announcers.some(|m| rank(m) < rank(who));
    let higher = view.announcers.some(|m| rank(m) > rank(who));
    if others.size() >= MIN_HOLDERS {
        Verdict::Go
    } else if higher && !lower {
        Verdict::Wait
    } else {
        Verdict::Withdraw
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct StaleShrink {
    #[range(0, 55)]
    #[initial(0)]
    now: u8,
    #[initial(Set::of([Node::N1, Node::N2, Node::N3, Node::N4]))]
    holds: Set<Node>,
    #[initial(Map::of([
        (Node::N1, Alarm { at: 0 }),
        (Node::N2, Alarm { at: 0 }),
        (Node::N3, Alarm { at: 0 }),
        (Node::N4, Alarm { at: 0 }),
    ]))]
    intent: Map<Node, Alarm>,
    #[initial(Set::of([]))]
    announced: Set<Node>,
    #[initial(Sequence::of([]))]
    snapshots: Sequence<Snapshot, 2>,
}

#[model]
impl StaleShrink {
    fn alarm(&self, who: Node) -> u8 {
        self.intent.get(who).map_or(0, |a| a.at)
    }

    fn announcers(&self) -> Set<Node> {
        everyone().filter(|n| self.alarm(n) != 0)
    }

    fn view(&self, age: u8) -> Snapshot {
        if self.now >= age {
            self.snapshots.get(self.snapshots.size() - usize::from(age)).unwrap_or(Snapshot { holders: everyone(), announcers: Set::of([]) })
        } else {
            Snapshot { holders: everyone(), announcers: Set::of([]) }
        }
    }

    #[action("a holder announces that it intends to leave")]
    fn announce(&self, who: Node) -> Option<Self> {
        require!(self.now < SPAN && self.holds.has(who) && !self.announced.has(who));
        Some(Self {
            intent: self.intent.set(who, Alarm { at: self.now + WAIT }),
            announced: self.announced.add(who),
            ..self.clone()
        })
    }

    #[action("an announcer's timer fires and it re-checks on a stale view")]
    fn recheck(&self, who: Node, #[one_of(1, 2)] age: u8) -> Option<Self> {
        require!(self.holds.has(who) && self.alarm(who) == self.now && self.alarm(who) != 0);
        let verdict = verdict(who, &self.view(age));
        let holds = if verdict == Verdict::Go { self.holds.delete(who) } else { self.holds.clone() };
        let at = if verdict == Verdict::Wait { self.now + 1 } else { 0 };
        Some(Self { holds, intent: self.intent.set(who, Alarm { at }), ..self.clone() })
    }

    #[action("time advances once no re-check is due, and the state is published")]
    fn advance_time(&self) -> Option<Self> {
        require!(self.now < HORIZON && self.holds.every(|n| self.alarm(n) != self.now || self.alarm(n) == 0));
        let published = self.snapshots.push(Snapshot { holders: self.holds.clone(), announcers: self.announcers() });
        let kept = if published.size() > MAX_VIEW_AGE { published.shift() } else { published };
        Some(Self { now: self.now + 1, snapshots: kept, ..self.clone() })
    }

    #[rule("The clock, timers and snapshots stay in bounds")]
    fn type_ok(&self) -> bool {
        self.now <= HORIZON && self.snapshots.size() <= MAX_VIEW_AGE
    }

    #[rule("Never fewer than the minimum holders")]
    fn safety(&self) -> bool {
        self.holds.size() >= MIN_HOLDERS
    }

    #[rule("At the end, if anyone announced and a copy could be spared, someone left")]
    fn progress(&self) -> bool {
        !(self.now == HORIZON && !self.announced.is_empty() && NODES > MIN_HOLDERS) || self.holds.size() != NODES
    }

    #[end("The clock has reached the horizon")]
    fn done(&self) -> bool {
        self.now == HORIZON
    }
}
