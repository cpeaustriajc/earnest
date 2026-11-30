use earnest::model::{Domain, Map, Model, model, require};

const PROCESSES: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Process {
    P1,
    P2,
    P3,
    P4,
    P5,
    P6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Label {
    A0,
    A1,
    A2,
    A3,
    A4,
    A5,
    A6,
    A7,
    A8,
    A9,
    A10,
    A11,
    A12,
}

fn in_lock_section(label: Label) -> bool {
    matches!(
        label,
        Label::A2 | Label::A3 | Label::A4 | Label::A5 | Label::A8 | Label::A9 | Label::A10 | Label::A11
    )
}

fn in_rendezvous(label: Label) -> bool {
    matches!(label, Label::A3 | Label::A4 | Label::A5 | Label::A6 | Label::A7 | Label::A8)
}

fn in_first_barrier(label: Label) -> bool {
    matches!(
        label,
        Label::A0 | Label::A1 | Label::A2 | Label::A3 | Label::A4 | Label::A5 | Label::A6
    )
}

fn in_second_barrier(label: Label) -> bool {
    matches!(
        label,
        Label::A7 | Label::A8 | Label::A9 | Label::A10 | Label::A11 | Label::A12
    )
}

fn entering_first(label: Label) -> bool {
    matches!(label, Label::A0 | Label::A1 | Label::A2 | Label::A3 | Label::A4)
}

fn entering_second(label: Label) -> bool {
    matches!(label, Label::A7 | Label::A8 | Label::A9 | Label::A10)
}

fn flushing_first(label: Label) -> bool {
    matches!(label, Label::A5 | Label::A6)
}

fn flushing_second(label: Label) -> bool {
    matches!(label, Label::A11 | Label::A12)
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct Barriers {
    #[initial(Map::of([
        (Process::P1, Label::A0),
        (Process::P2, Label::A0),
        (Process::P3, Label::A0),
        (Process::P4, Label::A0),
        (Process::P5, Label::A0),
        (Process::P6, Label::A0),
    ]))]
    labels: Map<Process, Label>,
    #[range(0, 1)]
    #[initial(1)]
    lock: u8,
    #[range(0, 6)]
    #[initial(0)]
    gate_1: u8,
    #[range(0, 6)]
    #[initial(0)]
    gate_2: u8,
    #[range(0, 6)]
    #[initial(0)]
    rdv: u8,
}

#[model]
impl Barriers {
    fn label(&self, who: Process) -> Label {
        self.labels.get(who).unwrap_or(Label::A0)
    }

    fn goto(&self, who: Process, label: Label) -> Map<Process, Label> {
        self.labels.set(who, label)
    }

    fn at(&self, who: Process, label: Label) -> bool {
        self.label(who) == label
    }

    #[action("a process does its own work")]
    fn a0(&self, who: Process) -> Option<Self> {
        require!(self.at(who, Label::A0));
        Some(Self { labels: self.goto(who, Label::A1), ..self.clone() })
    }

    #[action("a process takes the lock")]
    fn a1(&self, who: Process) -> Option<Self> {
        require!(self.at(who, Label::A1) && self.lock == 1);
        Some(Self { labels: self.goto(who, Label::A2), lock: 0, ..self.clone() })
    }

    #[action("a process joins the first chamber")]
    fn a2(&self, who: Process) -> Option<Self> {
        require!(self.at(who, Label::A2));
        Some(Self { labels: self.goto(who, Label::A3), rdv: self.rdv + 1, ..self.clone() })
    }

    #[action("a process checks whether the first chamber is full")]
    fn a3(&self, who: Process) -> Option<Self> {
        require!(self.at(who, Label::A3));
        let next = if self.rdv == PROCESSES { Label::A4 } else { Label::A5 };
        Some(Self { labels: self.goto(who, next), ..self.clone() })
    }

    #[action("a process opens the first gate")]
    fn a4(&self, who: Process) -> Option<Self> {
        require!(self.at(who, Label::A4));
        Some(Self { labels: self.goto(who, Label::A5), gate_1: self.gate_1 + PROCESSES, ..self.clone() })
    }

    #[action("a process releases the lock after the first chamber")]
    fn a5(&self, who: Process) -> Option<Self> {
        require!(self.at(who, Label::A5));
        Some(Self { labels: self.goto(who, Label::A6), lock: 1, ..self.clone() })
    }

    #[action("a process passes the first gate")]
    fn a6(&self, who: Process) -> Option<Self> {
        require!(self.at(who, Label::A6) && self.gate_1 > 0);
        Some(Self { labels: self.goto(who, Label::A7), gate_1: self.gate_1 - 1, ..self.clone() })
    }

    #[action("a process takes the lock for the second chamber")]
    fn a7(&self, who: Process) -> Option<Self> {
        require!(self.at(who, Label::A7) && self.lock == 1);
        Some(Self { labels: self.goto(who, Label::A8), lock: 0, ..self.clone() })
    }

    #[action("a process leaves the rendezvous count")]
    fn a8(&self, who: Process) -> Option<Self> {
        require!(self.at(who, Label::A8));
        Some(Self { labels: self.goto(who, Label::A9), rdv: self.rdv - 1, ..self.clone() })
    }

    #[action("a process checks whether the second chamber is full")]
    fn a9(&self, who: Process) -> Option<Self> {
        require!(self.at(who, Label::A9));
        let next = if self.rdv == 0 { Label::A10 } else { Label::A11 };
        Some(Self { labels: self.goto(who, next), ..self.clone() })
    }

    #[action("a process opens the second gate")]
    fn a10(&self, who: Process) -> Option<Self> {
        require!(self.at(who, Label::A10));
        Some(Self { labels: self.goto(who, Label::A11), gate_2: self.gate_2 + PROCESSES, ..self.clone() })
    }

    #[action("a process releases the lock after the second chamber")]
    fn a11(&self, who: Process) -> Option<Self> {
        require!(self.at(who, Label::A11));
        Some(Self { labels: self.goto(who, Label::A12), lock: 1, ..self.clone() })
    }

    #[action("a process passes the second gate")]
    fn a12(&self, who: Process) -> Option<Self> {
        require!(self.at(who, Label::A12) && self.gate_2 > 0);
        Some(Self { labels: self.goto(who, Label::A0), gate_2: self.gate_2 - 1, ..self.clone() })
    }

    #[rule("Every process has a label")]
    fn type_ok(&self) -> bool {
        self.labels.size() == usize::from(PROCESSES)
    }

    #[rule("Only one process holds the lock, and it is taken")]
    fn lock_inv(&self) -> bool {
        self.labels.keys().filter(|w| in_lock_section(self.label(w))).size() <= 1 && (!self.labels.keys().some(|w| in_lock_section(self.label(w))) || self.lock == 0)
    }

    #[rule("The gates and the rendezvous count stay consistent")]
    fn inv(&self) -> bool {
        usize::from(self.rdv) == self.labels.keys().filter(|w| in_rendezvous(self.label(w))).size()
            && (self.gate_1 == 0 || self.labels.keys().some(|w| flushing_first(self.label(w))))
            && (self.gate_2 == 0 || self.labels.keys().some(|w| flushing_second(self.label(w))))
            && (self.gate_1 == 0 || self.gate_2 == 0)
            && (!self.labels.keys().some(|w| entering_first(self.label(w))) || !self.labels.keys().some(|w| entering_second(self.label(w))))
            && (!self.labels.keys().some(|w| entering_second(self.label(w))) || !self.labels.keys().some(|w| entering_first(self.label(w))))
            && usize::from(self.gate_1) <= self.labels.keys().filter(|w| in_first_barrier(self.label(w))).size()
            && (!self.labels.keys().some(|w| entering_first(self.label(w))) || self.gate_1 == 0)
            && self.labels.keys().every(|who| {
                !self.at(who, Label::A4)
                    || (self.rdv == PROCESSES
                        && self.labels.keys().every(|other| other == who || self.at(other, Label::A6)))
            })
            && usize::from(self.gate_2) <= self.labels.keys().filter(|w| in_second_barrier(self.label(w))).size()
            && (!self.labels.keys().some(|w| entering_second(self.label(w))) || self.gate_2 == 0)
            && self.labels.keys().every(|who| {
                !self.at(who, Label::A10)
                    || (self.rdv == 0
                        && self.labels.keys().every(|other| other == who || self.at(other, Label::A12)))
            })
    }

    #[rule("An open gate holds as many as wait at it")]
    fn flush_inv(&self) -> bool {
        (self.gate_1 == 0 || usize::from(self.gate_1) == self.labels.keys().filter(|w| in_first_barrier(self.label(w))).size())
            && (self.gate_2 == 0 || usize::from(self.gate_2) == self.labels.keys().filter(|w| in_second_barrier(self.label(w))).size())
    }
}
