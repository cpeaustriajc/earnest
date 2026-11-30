use earnest::model::{Domain, Map, Model, model, require};

const PROCESSES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Process {
    P0,
    P1,
    P2,
    P3,
    P4,
    P5,
    P6,
    P7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Step {
    A1,
    A2,
    B,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Register {
    Zero,
    ZeroOrOne,
    One,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Cell {
    step: Step,
    register: Register,
    #[range(0, 1)]
    read: u8,
}

const START: Cell = Cell { step: Step::A1, register: Register::Zero, read: 0 };

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct SimpleRegular {
    #[initial(Map::of([
        (Process::P0, START),
        (Process::P1, START),
        (Process::P2, START),
        (Process::P3, START),
        (Process::P4, START),
        (Process::P5, START),
        (Process::P6, START),
        (Process::P7, START),
    ]))]
    cells: Map<Process, Cell>,
}

fn before(who: Process) -> Process {
    match who {
        Process::P0 => Process::P7,
        Process::P1 => Process::P0,
        Process::P2 => Process::P1,
        Process::P3 => Process::P2,
        Process::P4 => Process::P3,
        Process::P5 => Process::P4,
        Process::P6 => Process::P5,
        Process::P7 => Process::P6,
    }
}

fn holds(register: Register, value: u8) -> bool {
    if value == 0 { register != Register::One } else { register != Register::Zero }
}

#[model]
impl SimpleRegular {
    fn cell(&self, who: Process) -> Cell {
        self.cells.get(who).unwrap_or(START)
    }

    #[action("a process starts writing its register")]
    fn a1(&self, who: Process) -> Option<Self> {
        let me = self.cell(who);
        require!(me.step == Step::A1);
        Some(Self { cells: self.cells.set(who, Cell { step: Step::A2, register: Register::ZeroOrOne, ..me }) })
    }

    #[action("a process finishes writing its register")]
    fn a2(&self, who: Process) -> Option<Self> {
        let me = self.cell(who);
        require!(me.step == Step::A2);
        Some(Self { cells: self.cells.set(who, Cell { step: Step::B, register: Register::One, ..me }) })
    }

    #[action("a process reads the register of its neighbour")]
    fn b(&self, who: Process, #[range(0, 1)] value: u8) -> Option<Self> {
        let me = self.cell(who);
        require!(me.step == Step::B && holds(self.cell(before(who)).register, value));
        Some(Self { cells: self.cells.set(who, Cell { step: Step::Done, read: value, ..me }) })
    }

    fn finished(&self) -> bool {
        self.cells.keys().every(|who| self.cell(who).step == Step::Done)
    }

    fn some_read_one(&self) -> bool {
        self.cells.keys().some(|who| self.cell(who).read == 1)
    }

    #[rule("When every process is done, some process read 1")]
    fn p_correct(&self) -> bool {
        !self.finished() || self.some_read_one()
    }

    #[rule("Every process has a cell")]
    fn type_ok(&self) -> bool {
        self.cells.size() == PROCESSES
    }

    #[rule("The invariant of the proof holds")]
    fn inv(&self) -> bool {
        self.cells.size() == PROCESSES
            && self.cells.keys().every(|who| {
                let me = self.cell(who);
                (me.step != Step::B && me.step != Step::Done) || me.register == Register::One
            })
            && (!self.finished() || self.some_read_one())
    }

    #[end("Every process is done")]
    fn all_done(&self) -> bool {
        self.finished()
    }
}
