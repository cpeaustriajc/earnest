use earnest::model::{Domain, Map, Model, Set, model, require};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Participant {
    P1,
    P2,
    P3,
    P4,
    P5,
    P6,
    P7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Stage {
    Working,
    Prepared,
    Committed,
    Aborted,
}

const PARTICIPANTS: usize = 7;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct Commit {
    #[initial(Map::of([
        (Participant::P1, Stage::Working),
        (Participant::P2, Stage::Working),
        (Participant::P3, Stage::Working),
        (Participant::P4, Stage::Working),
        (Participant::P5, Stage::Working),
        (Participant::P6, Stage::Working),
        (Participant::P7, Stage::Working),
    ]))]
    stages: Map<Participant, Stage>,
    #[initial(false)]
    coordinator_done: bool,
    #[initial(Set::of([]))]
    prepared: Set<Participant>,
    #[initial(Set::of([]))]
    prepared_sent: Set<Participant>,
    #[initial(false)]
    commit_sent: bool,
    #[initial(false)]
    abort_sent: bool,
}

#[model]
impl Commit {
    fn stage(&self, who: Participant) -> Stage {
        self.stages.get(who).unwrap_or(Stage::Working)
    }

    #[action("the coordinator receives a prepared message")]
    fn coordinator_receive(&self, who: Participant) -> Option<Self> {
        require!(!self.coordinator_done && self.prepared_sent.has(who));
        Some(Self { prepared: self.prepared.add(who), ..self.clone() })
    }

    #[action("the coordinator commits once everyone is prepared")]
    fn coordinator_commit(&self) -> Option<Self> {
        require!(!self.coordinator_done && self.prepared.size() == PARTICIPANTS);
        Some(Self { coordinator_done: true, commit_sent: true, ..self.clone() })
    }

    #[action("the coordinator aborts")]
    fn coordinator_abort(&self) -> Option<Self> {
        require!(!self.coordinator_done);
        Some(Self { coordinator_done: true, abort_sent: true, ..self.clone() })
    }

    #[action("a working participant prepares")]
    fn prepare(&self, who: Participant) -> Option<Self> {
        require!(self.stage(who) == Stage::Working);
        Some(Self { stages: self.stages.set(who, Stage::Prepared), prepared_sent: self.prepared_sent.add(who), ..self.clone() })
    }

    #[action("a participant learns the commit")]
    fn decide_commit(&self, who: Participant) -> Option<Self> {
        require!(self.commit_sent);
        Some(Self { stages: self.stages.set(who, Stage::Committed), ..self.clone() })
    }

    #[action("a participant learns the abort")]
    fn decide_abort(&self, who: Participant) -> Option<Self> {
        require!(self.abort_sent);
        Some(Self { stages: self.stages.set(who, Stage::Aborted), ..self.clone() })
    }

    #[rule("Every participant has a stage")]
    fn type_ok(&self) -> bool {
        self.stages.size() == PARTICIPANTS
    }

    #[rule("No participant aborts while another commits")]
    fn consistent(&self) -> bool {
        !(self.stages.keys().some(|a| self.stage(a) == Stage::Aborted) && self.stages.keys().some(|c| self.stage(c) == Stage::Committed))
    }

    #[end("Any state may end a run")]
    fn any(&self) -> bool {
        true
    }
}
