use earnest::model::{Domain, Map, Model, Sequence, Set, model, require};

const MAX_CLOCK: u8 = 6;
const CHANNEL_CAPACITY: usize = 3;
const PROCESSES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Proc {
    P1,
    P2,
    P3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Kind {
    Req,
    Ack,
    Rel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Msg {
    kind: Kind,
    #[range(0, 6)]
    clock: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Link {
    from: Proc,
    to: Proc,
}

const ACK: Msg = Msg { kind: Kind::Ack, clock: 0 };
const REL: Msg = Msg { kind: Kind::Rel, clock: 0 };

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct LamportMutex {
    #[initial(Map::of([(Proc::P1, 1), (Proc::P2, 1), (Proc::P3, 1)]))]
    #[range(1, 6)]
    clock: Map<Proc, u8>,
    #[initial(Map::of([
        (Link { from: Proc::P1, to: Proc::P1 }, 0),
        (Link { from: Proc::P1, to: Proc::P2 }, 0),
        (Link { from: Proc::P1, to: Proc::P3 }, 0),
        (Link { from: Proc::P2, to: Proc::P1 }, 0),
        (Link { from: Proc::P2, to: Proc::P2 }, 0),
        (Link { from: Proc::P2, to: Proc::P3 }, 0),
        (Link { from: Proc::P3, to: Proc::P1 }, 0),
        (Link { from: Proc::P3, to: Proc::P2 }, 0),
        (Link { from: Proc::P3, to: Proc::P3 }, 0),
    ]))]
    #[range(0, 6)]
    req: Map<Link, u8>,
    #[initial(Map::of([(Proc::P1, Set::of([])), (Proc::P2, Set::of([])), (Proc::P3, Set::of([]))]))]
    ack: Map<Proc, Set<Proc>>,
    #[initial(Map::of([
        (Link { from: Proc::P1, to: Proc::P2 }, Sequence::of([])),
        (Link { from: Proc::P1, to: Proc::P3 }, Sequence::of([])),
        (Link { from: Proc::P2, to: Proc::P1 }, Sequence::of([])),
        (Link { from: Proc::P2, to: Proc::P3 }, Sequence::of([])),
        (Link { from: Proc::P3, to: Proc::P1 }, Sequence::of([])),
        (Link { from: Proc::P3, to: Proc::P2 }, Sequence::of([])),
    ]))]
    network: Map<Link, Sequence<Msg, 3>>,
    #[initial(Set::of([]))]
    crit: Set<Proc>,
}

fn rank(p: Proc) -> u8 {
    match p {
        Proc::P1 => 0,
        Proc::P2 => 1,
        Proc::P3 => 2,
    }
}

fn after(p: Proc) -> Proc {
    match p {
        Proc::P1 => Proc::P2,
        Proc::P2 => Proc::P3,
        Proc::P3 => Proc::P1,
    }
}

fn before(p: Proc) -> Proc {
    match p {
        Proc::P1 => Proc::P3,
        Proc::P2 => Proc::P1,
        Proc::P3 => Proc::P2,
    }
}

fn link(from: Proc, to: Proc) -> Link {
    Link { from, to }
}

#[model]
impl LamportMutex {
    fn requested(&self, from: Proc, to: Proc) -> u8 {
        self.req.get(link(from, to)).unwrap_or(0)
    }

    fn beats(&self, p: Proc, q: Proc) -> bool {
        self.requested(p, q) == 0
            || self.requested(p, p) < self.requested(p, q)
            || (self.requested(p, p) == self.requested(p, q) && rank(p) < rank(q))
    }

    fn blocked_by_clock(&self, l: Link) -> bool {
        self.network.get(l).is_some_and(|inbox| {
            inbox.first().is_some_and(|m| {
                m.kind == Kind::Req && self.clock.get(l.to).is_some_and(|mine| m.clock >= MAX_CLOCK || mine >= MAX_CLOCK)
            })
        })
    }

    #[action("a process requests the critical section")]
    fn request(&self, p: Proc) -> Option<Self> {
        require!(self.requested(p, p) == 0);
        let tick = self.clock.get(p)?;
        let first = self.network.get(link(p, after(p)))?;
        let second = self.network.get(link(p, before(p)))?;
        let sent = self
            .network
            .set(link(p, after(p)), first.push(Msg { kind: Kind::Req, clock: tick }))
            .set(link(p, before(p)), second.push(Msg { kind: Kind::Req, clock: tick }));
        Some(Self {
            req: self.req.set(link(p, p), tick),
            network: sent,
            ack: self.ack.set(p, Set::of([p])),
            ..self.clone()
        })
    }

    #[action("a process receives a request and acknowledges it")]
    fn receive_request(&self, p: Proc, q: Proc) -> Option<Self> {
        require!(p != q);
        let inbox = self.network.get(link(q, p))?;
        let head = inbox.first()?;
        require!(head.kind == Kind::Req);
        let mine = self.clock.get(p)?;
        let ticked = if head.clock > mine { head.clock + 1 } else { mine + 1 };
        require!(ticked <= MAX_CLOCK);
        let outbox = self.network.get(link(p, q))?;
        Some(Self {
            req: self.req.set(link(p, q), head.clock),
            clock: self.clock.set(p, ticked),
            network: self.network.set(link(q, p), inbox.shift()).set(link(p, q), outbox.push(ACK)),
            ..self.clone()
        })
    }

    #[action("a process receives an acknowledgement")]
    fn receive_ack(&self, p: Proc, q: Proc) -> Option<Self> {
        require!(p != q);
        let inbox = self.network.get(link(q, p))?;
        let head = inbox.first()?;
        require!(head.kind == Kind::Ack);
        let acked = self.ack.get(p)?;
        Some(Self {
            ack: self.ack.set(p, acked.add(q)),
            network: self.network.set(link(q, p), inbox.shift()),
            ..self.clone()
        })
    }

    #[action("a process enters the critical section")]
    fn enter(&self, p: Proc) -> Option<Self> {
        let acked = self.ack.get(p)?;
        require!(acked.size() == PROCESSES);
        require!(self.beats(p, after(p)) && self.beats(p, before(p)));
        Some(Self { crit: self.crit.add(p), ..self.clone() })
    }

    #[action("a process leaves the critical section and releases")]
    fn exit(&self, p: Proc) -> Option<Self> {
        require!(self.crit.has(p));
        let first = self.network.get(link(p, after(p)))?;
        let second = self.network.get(link(p, before(p)))?;
        let sent = self
            .network
            .set(link(p, after(p)), first.push(REL))
            .set(link(p, before(p)), second.push(REL));
        Some(Self {
            crit: self.crit.delete(p),
            network: sent,
            req: self.req.set(link(p, p), 0),
            ack: self.ack.set(p, Set::of([])),
            ..self.clone()
        })
    }

    #[action("a process receives a release")]
    fn receive_release(&self, p: Proc, q: Proc) -> Option<Self> {
        require!(p != q);
        let inbox = self.network.get(link(q, p))?;
        let head = inbox.first()?;
        require!(head.kind == Kind::Rel);
        Some(Self {
            req: self.req.set(link(p, q), 0),
            network: self.network.set(link(q, p), inbox.shift()),
            ..self.clone()
        })
    }

    #[rule("Every variable has its whole domain")]
    fn type_ok(&self) -> bool {
        self.clock.size() == PROCESSES
            && self.req.size() == PROCESSES * PROCESSES
            && self.ack.size() == PROCESSES
            && self.network.size() == PROCESSES * (PROCESSES - 1)
    }

    #[rule("No channel holds more than three messages")]
    fn bounded_network(&self) -> bool {
        self.network.keys().every(|l| self.network.get(l).is_some_and(|s| s.size() <= CHANNEL_CAPACITY))
    }

    #[rule("At most one process is in the critical section")]
    fn mutex(&self) -> bool {
        self.crit.size() <= 1
    }

    #[end("Only the clock bound stops a receive")]
    fn clock_bound(&self) -> bool {
        self.network.keys().some(|l| self.blocked_by_clock(l))
    }
}
