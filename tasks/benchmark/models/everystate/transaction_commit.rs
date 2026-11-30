use earnest::model::{Domain, Map, Model, model, require};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Manager {
    R1,
    R2,
    R3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Stage {
    Working,
    Prepared,
    Committed,
    Aborted,
}

const MANAGERS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct TransactionCommit {
    #[initial(Map::of([
        (Manager::R1, Stage::Working),
        (Manager::R2, Stage::Working),
        (Manager::R3, Stage::Working),
    ]))]
    stages: Map<Manager, Stage>,
}

#[model]
impl TransactionCommit {
    fn stage(&self, who: Manager) -> Stage {
        self.stages.get(who).unwrap_or(Stage::Working)
    }

    fn can_commit(&self) -> bool {
        self.stages.keys().every(|m| matches!(self.stage(m), Stage::Prepared | Stage::Committed))
    }

    fn not_committed(&self) -> bool {
        self.stages.keys().every(|m| self.stage(m) != Stage::Committed)
    }

    #[action("a working manager prepares")]
    fn prepare(&self, who: Manager) -> Option<Self> {
        require!(self.stage(who) == Stage::Working);
        Some(Self { stages: self.stages.set(who, Stage::Prepared) })
    }

    #[action("a prepared manager commits once all are prepared")]
    fn commit(&self, who: Manager) -> Option<Self> {
        require!(self.stage(who) == Stage::Prepared && self.can_commit());
        Some(Self { stages: self.stages.set(who, Stage::Committed) })
    }

    #[action("a manager aborts while nobody has committed")]
    fn abort(&self, who: Manager) -> Option<Self> {
        require!(matches!(self.stage(who), Stage::Working | Stage::Prepared) && self.not_committed());
        Some(Self { stages: self.stages.set(who, Stage::Aborted) })
    }

    #[rule("Every manager has a stage")]
    fn type_ok(&self) -> bool {
        self.stages.size() == MANAGERS
    }

    #[rule("No manager aborts while another commits")]
    fn consistent(&self) -> bool {
        !(self.stages.keys().some(|a| self.stage(a) == Stage::Aborted) && self.stages.keys().some(|c| self.stage(c) == Stage::Committed))
    }

    #[end("Any state may end a run")]
    fn any(&self) -> bool {
        true
    }
}
