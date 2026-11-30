use earnest::model::{Domain, Map, Model, Set, model, require};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Participant {
    P0,
    P1,
    P2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Vote {
    Yes,
    No,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Decision {
    Undecided,
    Commit,
    Abort,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Tally {
    Waiting,
    Yes,
    No,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Broadcast {
    NotSent,
    Commit,
    Abort,
}

const PARTICIPANTS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct AtomicCommit {
    #[initial(
        Map::of([(Participant::P0, Vote::Yes), (Participant::P1, Vote::Yes), (Participant::P2, Vote::Yes)]),
        Map::of([(Participant::P0, Vote::Yes), (Participant::P1, Vote::Yes), (Participant::P2, Vote::No)]),
        Map::of([(Participant::P0, Vote::Yes), (Participant::P1, Vote::No), (Participant::P2, Vote::Yes)]),
        Map::of([(Participant::P0, Vote::Yes), (Participant::P1, Vote::No), (Participant::P2, Vote::No)]),
        Map::of([(Participant::P0, Vote::No), (Participant::P1, Vote::Yes), (Participant::P2, Vote::Yes)]),
        Map::of([(Participant::P0, Vote::No), (Participant::P1, Vote::Yes), (Participant::P2, Vote::No)]),
        Map::of([(Participant::P0, Vote::No), (Participant::P1, Vote::No), (Participant::P2, Vote::Yes)]),
        Map::of([(Participant::P0, Vote::No), (Participant::P1, Vote::No), (Participant::P2, Vote::No)]),
    )]
    votes: Map<Participant, Vote>,
    #[initial(Map::of([(Participant::P0, Decision::Undecided), (Participant::P1, Decision::Undecided), (Participant::P2, Decision::Undecided)]))]
    decisions: Map<Participant, Decision>,
    #[initial(Set::of([Participant::P0, Participant::P1, Participant::P2]))]
    alive: Set<Participant>,
    #[initial(Set::of([]))]
    faulty: Set<Participant>,
    #[initial(Set::of([]))]
    vote_sent: Set<Participant>,
    #[initial(Set::of([]))]
    requested: Set<Participant>,
    #[initial(Map::of([(Participant::P0, Tally::Waiting), (Participant::P1, Tally::Waiting), (Participant::P2, Tally::Waiting)]))]
    tallies: Map<Participant, Tally>,
    #[initial(Map::of([(Participant::P0, Broadcast::NotSent), (Participant::P1, Broadcast::NotSent), (Participant::P2, Broadcast::NotSent)]))]
    broadcasts: Map<Participant, Broadcast>,
    #[initial(Decision::Undecided)]
    coordinator_decision: Decision,
    #[initial(true)]
    coordinator_alive: bool,
    #[initial(false)]
    coordinator_faulty: bool,
}

#[model]
impl AtomicCommit {
    fn decision(&self, who: Participant) -> Decision {
        self.decisions.get(who).unwrap_or(Decision::Undecided)
    }

    fn tally(&self, who: Participant) -> Tally {
        self.tallies.get(who).unwrap_or(Tally::Waiting)
    }

    fn broadcast(&self, who: Participant) -> Broadcast {
        self.broadcasts.get(who).unwrap_or(Broadcast::NotSent)
    }

    fn vote(&self, who: Participant) -> Vote {
        self.votes.get(who).unwrap_or(Vote::Yes)
    }

    fn all_requested(&self) -> bool {
        self.requested.size() == PARTICIPANTS
    }

    #[action("the coordinator requests a vote")]
    fn request(&self, who: Participant) -> Option<Self> {
        require!(self.coordinator_alive && !self.requested.has(who));
        Some(Self { requested: self.requested.add(who), ..self.clone() })
    }

    #[action("the coordinator records a vote")]
    fn get_vote(&self, who: Participant) -> Option<Self> {
        require!(
            self.coordinator_alive
                && self.coordinator_decision == Decision::Undecided
                && self.all_requested()
                && self.tally(who) == Tally::Waiting
                && self.vote_sent.has(who)
        );
        let tally = match self.vote(who) {
            Vote::Yes => Tally::Yes,
            Vote::No => Tally::No,
        };
        Some(Self { tallies: self.tallies.set(who, tally), ..self.clone() })
    }

    #[action("the coordinator times out on a dead participant and aborts")]
    fn detect_fault(&self, who: Participant) -> Option<Self> {
        require!(
            self.coordinator_alive
                && self.coordinator_decision == Decision::Undecided
                && self.all_requested()
                && self.tally(who) == Tally::Waiting
                && !self.alive.has(who)
                && !self.vote_sent.has(who)
        );
        Some(Self { coordinator_decision: Decision::Abort, ..self.clone() })
    }

    #[action("the coordinator commits on all yes votes")]
    fn decide_commit(&self) -> Option<Self> {
        require!(
            self.coordinator_alive
                && self.coordinator_decision == Decision::Undecided
                && self.tallies.keys().every(|p| self.tally(p) == Tally::Yes)
        );
        Some(Self { coordinator_decision: Decision::Commit, ..self.clone() })
    }

    #[action("the coordinator aborts on a no vote")]
    fn decide_abort(&self) -> Option<Self> {
        require!(
            self.coordinator_alive
                && self.coordinator_decision == Decision::Undecided
                && self.tallies.keys().every(|p| self.tally(p) != Tally::Waiting)
                && self.tallies.keys().some(|p| self.tally(p) == Tally::No)
        );
        Some(Self { coordinator_decision: Decision::Abort, ..self.clone() })
    }

    #[action("the coordinator broadcasts its decision to a participant")]
    fn coordinator_broadcast(&self, who: Participant) -> Option<Self> {
        require!(
            self.coordinator_alive
                && self.coordinator_decision != Decision::Undecided
                && self.broadcast(who) == Broadcast::NotSent
        );
        let sent = match self.coordinator_decision {
            Decision::Commit => Broadcast::Commit,
            Decision::Abort | Decision::Undecided => Broadcast::Abort,
        };
        Some(Self { broadcasts: self.broadcasts.set(who, sent), ..self.clone() })
    }

    #[action("the coordinator dies")]
    fn coordinator_die(&self) -> Option<Self> {
        require!(self.coordinator_alive);
        Some(Self { coordinator_alive: false, coordinator_faulty: true, ..self.clone() })
    }

    #[action("a participant sends its vote")]
    fn send_vote(&self, who: Participant) -> Option<Self> {
        require!(self.alive.has(who) && self.requested.has(who));
        Some(Self { vote_sent: self.vote_sent.add(who), ..self.clone() })
    }

    #[action("a participant aborts on its own no vote")]
    fn abort_on_vote(&self, who: Participant) -> Option<Self> {
        require!(
            self.alive.has(who)
                && self.decision(who) == Decision::Undecided
                && self.vote_sent.has(who)
                && self.vote(who) == Vote::No
        );
        Some(Self { decisions: self.decisions.set(who, Decision::Abort), ..self.clone() })
    }

    #[action("a participant aborts when the coordinator died before asking")]
    fn abort_on_timeout_request(&self, who: Participant) -> Option<Self> {
        require!(
            self.alive.has(who)
                && self.decision(who) == Decision::Undecided
                && !self.coordinator_alive
                && !self.requested.has(who)
        );
        Some(Self { decisions: self.decisions.set(who, Decision::Abort), ..self.clone() })
    }

    #[action("a participant follows the coordinator's broadcast")]
    fn decide(&self, who: Participant) -> Option<Self> {
        require!(
            self.alive.has(who)
                && self.decision(who) == Decision::Undecided
                && self.broadcast(who) != Broadcast::NotSent
        );
        let followed = match self.broadcast(who) {
            Broadcast::Commit => Decision::Commit,
            Broadcast::Abort | Broadcast::NotSent => Decision::Abort,
        };
        Some(Self { decisions: self.decisions.set(who, followed), ..self.clone() })
    }

    #[action("a participant dies")]
    fn participant_die(&self, who: Participant) -> Option<Self> {
        require!(self.alive.has(who));
        Some(Self { alive: self.alive.delete(who), faulty: self.faulty.add(who), ..self.clone() })
    }

    #[end("Any state may end a run")]
    fn any(&self) -> bool {
        true
    }
}
