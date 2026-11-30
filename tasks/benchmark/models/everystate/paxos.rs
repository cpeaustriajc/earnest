use earnest::model::{Domain, Map, Model, Set, model, require};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Replica {
    R1,
    R2,
    R3,
    R4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Value {
    V1,
    V2,
    V3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Quorum {
    Q123,
    Q124,
    Q134,
    Q234,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Ballot {
    #[range(0, 2)]
    number: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Promised {
    #[range(0, 2)]
    ballot: u8,
    acceptor: Replica,
    #[range(0, 2)]
    accepted_ballot: u8,
    accepted_value: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Proposal {
    #[range(0, 2)]
    ballot: u8,
    value: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Accepted {
    #[range(0, 2)]
    ballot: u8,
    acceptor: Replica,
    value: Value,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Seen {
    #[range(0, 2)]
    max_ballot: u8,
    #[range(0, 2)]
    max_accepted_ballot: u8,
    max_accepted_value: Option<Value>,
}

const FRESH: Seen = Seen { max_ballot: 0, max_accepted_ballot: 0, max_accepted_value: None };
const REPLICAS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct Paxos {
    #[initial(Set::of([]))]
    prepares: Set<Ballot>,
    #[initial(Set::of([]))]
    promises: Set<Promised>,
    #[initial(Set::of([]))]
    proposals: Set<Proposal>,
    #[initial(Set::of([]))]
    accepts: Set<Accepted>,
    #[initial(None)]
    decision: Option<Value>,
    #[initial(Map::of([(Replica::R1, FRESH), (Replica::R2, FRESH), (Replica::R3, FRESH), (Replica::R4, FRESH)]))]
    seen: Map<Replica, Seen>,
}

fn members(quorum: Quorum) -> Set<Replica> {
    match quorum {
        Quorum::Q123 => Set::of([Replica::R1, Replica::R2, Replica::R3]),
        Quorum::Q124 => Set::of([Replica::R1, Replica::R2, Replica::R4]),
        Quorum::Q134 => Set::of([Replica::R1, Replica::R3, Replica::R4]),
        Quorum::Q234 => Set::of([Replica::R2, Replica::R3, Replica::R4]),
    }
}

#[model]
impl Paxos {
    fn seen_by(&self, acceptor: Replica) -> Seen {
        self.seen.get(acceptor).unwrap_or(FRESH)
    }

    #[action("a proposer sends a prepare message")]
    fn prepare(&self, #[range(1, 2)] ballot: u8) -> Option<Self> {
        Some(Self { prepares: self.prepares.add(Ballot { number: ballot }), ..self.clone() })
    }

    #[action("an acceptor promises a prepared ballot")]
    fn promise(&self, acceptor: Replica, #[range(1, 2)] ballot: u8) -> Option<Self> {
        let mine = self.seen_by(acceptor);
        require!(self.prepares.has(Ballot { number: ballot }) && mine.max_ballot < ballot);
        let reply = Promised { ballot, acceptor, accepted_ballot: mine.max_accepted_ballot, accepted_value: mine.max_accepted_value };
        Some(Self {
            promises: self.promises.add(reply),
            seen: self.seen.set(acceptor, Seen { max_ballot: ballot, ..mine }),
            ..self.clone()
        })
    }

    #[action("a proposer sends an accept request once a quorum promised")]
    fn propose(&self, #[range(0, 2)] ballot: u8, quorum: Quorum, value: Value) -> Option<Self> {
        require!(self.proposals.every(|p| p.ballot != ballot));
        let group = members(quorum);
        let replies = self.promises.filter(|m| m.ballot == ballot && group.has(m.acceptor));
        require!(group.every(|a| replies.some(|m| m.acceptor == a)));
        let none_accepted = replies.every(|m| m.accepted_value.is_none());
        let forced = replies.some(|m| replies.every(|n| n.accepted_ballot <= m.accepted_ballot) && m.accepted_value == Some(value));
        require!(none_accepted || forced);
        Some(Self { proposals: self.proposals.add(Proposal { ballot, value }), ..self.clone() })
    }

    #[action("an acceptor accepts a proposal")]
    fn accept(&self, acceptor: Replica, #[range(0, 2)] ballot: u8, value: Value) -> Option<Self> {
        let mine = self.seen_by(acceptor);
        require!(self.proposals.has(Proposal { ballot, value }) && mine.max_ballot <= ballot);
        Some(Self {
            accepts: self.accepts.add(Accepted { ballot, acceptor, value }),
            seen: self.seen.set(acceptor, Seen { max_ballot: ballot, max_accepted_ballot: ballot, max_accepted_value: Some(value) }),
            ..self.clone()
        })
    }

    #[action("a value is decided once a quorum accepted a ballot")]
    fn decide(&self, #[range(0, 2)] ballot: u8, quorum: Quorum, value: Value) -> Option<Self> {
        let group = members(quorum);
        let votes = self.accepts.filter(|m| m.ballot == ballot && group.has(m.acceptor));
        require!(group.every(|a| votes.some(|m| m.acceptor == a)));
        require!(votes.some(|m| m.value == value));
        Some(Self { decision: Some(value), ..self.clone() })
    }

    #[rule("Every replica has a record")]
    fn type_ok(&self) -> bool {
        self.seen.size() == REPLICAS
    }

    #[rule("A decision was proposed and every promise reports a consistent accepted value")]
    fn nontriviality(&self) -> bool {
        let proposed = if let Some(value) = self.decision { self.proposals.some(|p| p.value == value) } else { true };
        let consistent = self.promises.every(|m| (m.accepted_value.is_some() || m.accepted_ballot == 0) && (m.accepted_value.is_none() || m.accepted_ballot > 0));
        proposed && consistent
    }
}
