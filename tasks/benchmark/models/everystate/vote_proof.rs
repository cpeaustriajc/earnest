use earnest::model::{Domain, Map, Model, Set, model, require};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Acceptor {
    A1,
    A2,
    A3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Value {
    V1,
    V2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Quorum {
    Q12,
    Q13,
    Q23,
    Q123,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Vote {
    #[range(0, 2)]
    ballot: i8,
    value: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Record {
    votes: Set<Vote>,
    #[range(-1, 2)]
    max_ballot: i8,
}

const NO_VOTES: Record = Record { votes: Set::of([]), max_ballot: -1 };
const ACCEPTORS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct VoteProof {
    #[initial(Map::of([(Acceptor::A1, NO_VOTES), (Acceptor::A2, NO_VOTES), (Acceptor::A3, NO_VOTES)]))]
    records: Map<Acceptor, Record>,
}

fn members(quorum: Quorum) -> Set<Acceptor> {
    match quorum {
        Quorum::Q12 => Set::of([Acceptor::A1, Acceptor::A2]),
        Quorum::Q13 => Set::of([Acceptor::A1, Acceptor::A3]),
        Quorum::Q23 => Set::of([Acceptor::A2, Acceptor::A3]),
        Quorum::Q123 => Set::of([Acceptor::A1, Acceptor::A2, Acceptor::A3]),
    }
}

fn quorums() -> Set<Quorum> {
    Set::of([Quorum::Q12, Quorum::Q13, Quorum::Q23, Quorum::Q123])
}

fn acceptors() -> Set<Acceptor> {
    Set::of([Acceptor::A1, Acceptor::A2, Acceptor::A3])
}

fn values() -> Set<Value> {
    Set::of([Value::V1, Value::V2])
}

fn ballots() -> Set<i8> {
    Set::of([0, 1, 2])
}

#[model]
impl VoteProof {
    fn record(&self, acceptor: Acceptor) -> Record {
        self.records.get(acceptor).unwrap_or(NO_VOTES)
    }

    fn voted_for(&self, acceptor: Acceptor, ballot: i8, value: Value) -> bool {
        self.record(acceptor).votes.has(Vote { ballot, value })
    }

    fn did_not_vote_in(&self, acceptor: Acceptor, ballot: i8) -> bool {
        values().every(|v| !self.voted_for(acceptor, ballot, v))
    }

    fn only_for(&self, group: &Set<Acceptor>, ballot: i8, value: Value) -> bool {
        group.every(|a| values().every(|w| !self.voted_for(a, ballot, w) || w == value))
    }

    fn silent_in(&self, group: &Set<Acceptor>, ballot: i8) -> bool {
        group.every(|a| self.did_not_vote_in(a, ballot))
    }

    fn reached(&self, group: &Set<Acceptor>, ballot: i8) -> bool {
        group.every(|a| self.record(a).max_ballot >= ballot)
    }

    fn safe_at_one(&self, value: Value) -> bool {
        quorums().some(|q| {
            let group = members(q);
            self.reached(&group, 1) && (self.silent_in(&group, 0) || self.only_for(&group, 0, value))
        })
    }

    fn safe_at_two(&self, value: Value) -> bool {
        quorums().some(|q| {
            let group = members(q);
            self.reached(&group, 2)
                && ((self.silent_in(&group, 0) && self.silent_in(&group, 1))
                    || (self.only_for(&group, 0, value) && self.silent_in(&group, 1))
                    || (self.safe_at_one(value) && self.only_for(&group, 1, value)))
        })
    }

    fn safe_at(&self, ballot: i8, value: Value) -> bool {
        if ballot == 0 {
            true
        } else if ballot == 1 {
            self.safe_at_one(value)
        } else {
            self.safe_at_two(value)
        }
    }

    #[action("an acceptor raises its maximum ballot")]
    fn increase_max_ballot(&self, acceptor: Acceptor, #[range(0, 2)] ballot: i8) -> Option<Self> {
        let mine = self.record(acceptor);
        require!(ballot > mine.max_ballot);
        Some(Self { records: self.records.set(acceptor, Record { max_ballot: ballot, ..mine }) })
    }

    #[action("an acceptor votes for a safe value")]
    fn vote_for(&self, acceptor: Acceptor, #[range(0, 2)] ballot: i8, value: Value) -> Option<Self> {
        let mine = self.record(acceptor);
        require!(mine.max_ballot <= ballot && self.did_not_vote_in(acceptor, ballot));
        require!(acceptors().every(|p| p == acceptor || values().every(|w| !self.voted_for(p, ballot, w) || w == value)));
        require!(self.safe_at(ballot, value));
        let cast = Record { votes: mine.votes.add(Vote { ballot, value }), max_ballot: ballot };
        Some(Self { records: self.records.set(acceptor, cast) })
    }

    #[rule("Every acceptor has a record")]
    fn type_ok(&self) -> bool {
        self.records.size() == ACCEPTORS
    }

    #[rule("An acceptor votes for one value per ballot")]
    fn vinv1(&self) -> bool {
        acceptors().every(|a| ballots().every(|b| values().every(|v| values().every(|w| !(self.voted_for(a, b, v) && self.voted_for(a, b, w)) || v == w))))
    }

    #[rule("Every vote is for a value that is safe at its ballot")]
    fn vinv2(&self) -> bool {
        acceptors().every(|a| ballots().every(|b| values().every(|v| !self.voted_for(a, b, v) || self.safe_at(b, v))))
    }

    #[rule("All votes in a ballot are for one value")]
    fn vinv3(&self) -> bool {
        acceptors().every(|a1| {
            acceptors().every(|a2| ballots().every(|b| values().every(|v1| values().every(|v2| !(self.voted_for(a1, b, v1) && self.voted_for(a2, b, v2)) || v1 == v2))))
        })
    }

    #[rule("An acceptor has not voted in a ballot above its maximum")]
    fn vinv4(&self) -> bool {
        acceptors().every(|a| ballots().every(|b| self.record(a).max_ballot >= b || self.did_not_vote_in(a, b)))
    }

    #[end("Any state may end a run")]
    fn any(&self) -> bool {
        true
    }
}
