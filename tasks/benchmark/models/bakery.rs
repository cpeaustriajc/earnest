use earnest::model::{Domain, Map, Model, Set, model, require};

const TOP_TICKET: u8 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Pid {
    A,
    B,
    C,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Pc {
    Idle,
    Choosing,
    Waiting,
    Critical,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Proc {
    pc: Pc,
    #[range(0, 32)]
    ticket: u8,
    #[range(0, 32)]
    seen: u8,
    unread: Set<Pid>,
    unchecked: Set<Pid>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct Bakery {
    #[initial(Map::of([
        (Pid::A, Proc { pc: Pc::Idle, ticket: 0, seen: 0, unread: Set::of([]), unchecked: Set::of([]) }),
        (Pid::B, Proc { pc: Pc::Idle, ticket: 0, seen: 0, unread: Set::of([]), unchecked: Set::of([]) }),
        (Pid::C, Proc { pc: Pc::Idle, ticket: 0, seen: 0, unread: Set::of([]), unchecked: Set::of([]) }),
    ]))]
    procs: Map<Pid, Proc>,
}

fn bigger(a: u8, b: u8) -> u8 {
    if a > b { a } else { b }
}

fn others(who: Pid) -> Set<Pid> {
    Set::of([Pid::A, Pid::B, Pid::C]).delete(who)
}

fn rank(p: Pid) -> u8 {
    match p {
        Pid::A => 0,
        Pid::B => 1,
        Pid::C => 2,
    }
}

#[model]
impl Bakery {
    fn ticket(&self, p: Pid) -> u8 {
        self.procs.get(p).map_or(0, |x| x.ticket)
    }

    fn is_critical(&self, p: Pid) -> u8 {
        self.procs.get(p).map_or(0, |x| u8::from(x.pc == Pc::Critical))
    }

    #[action("a process starts choosing a ticket")]
    fn choose(&self, who: Pid) -> Option<Self> {
        let me = self.procs.get(who)?;
        require!(me.pc == Pc::Idle);
        let next = Proc { pc: Pc::Choosing, unread: others(who), ..me };
        Some(Self { procs: self.procs.set(who, next), ..self.clone() })
    }

    #[action("a choosing process reads the ticket of another process")]
    fn read(&self, who: Pid, other: Pid) -> Option<Self> {
        let me = self.procs.get(who)?;
        require!(me.pc == Pc::Choosing && me.unread.has(other));
        let next = Proc { seen: bigger(me.seen, self.ticket(other)), unread: me.unread.delete(other), ..me };
        Some(Self { procs: self.procs.set(who, next), ..self.clone() })
    }

    #[action("a process that has read every ticket takes one above the largest")]
    fn take(&self, who: Pid) -> Option<Self> {
        let me = self.procs.get(who)?;
        require!(me.pc == Pc::Choosing && me.unread.is_empty() && me.seen < TOP_TICKET);
        let next = Proc { pc: Pc::Waiting, ticket: me.seen + 1, seen: 0, unchecked: others(who), ..me };
        Some(Self { procs: self.procs.set(who, next), ..self.clone() })
    }

    #[action("a waiting process checks another process")]
    fn check(&self, who: Pid, other: Pid) -> Option<Self> {
        let me = self.procs.get(who)?;
        require!(me.pc == Pc::Waiting && me.unchecked.has(other));
        let them = self.procs.get(other)?;
        require!(them.pc != Pc::Choosing);
        require!(
            them.ticket == 0
                || me.ticket < them.ticket
                || (me.ticket == them.ticket && rank(who) < rank(other))
        );
        let next = Proc { unchecked: me.unchecked.delete(other), ..me };
        Some(Self { procs: self.procs.set(who, next), ..self.clone() })
    }

    #[action("a process with none left to check enters the critical section")]
    fn enter(&self, who: Pid) -> Option<Self> {
        let me = self.procs.get(who)?;
        require!(me.pc == Pc::Waiting && me.unchecked.is_empty());
        Some(Self { procs: self.procs.set(who, Proc { pc: Pc::Critical, ..me }), ..self.clone() })
    }

    #[action("a process leaves the critical section and drops its ticket")]
    fn leave(&self, who: Pid) -> Option<Self> {
        let me = self.procs.get(who)?;
        require!(me.pc == Pc::Critical);
        Some(Self { procs: self.procs.set(who, Proc { pc: Pc::Idle, ticket: 0_u8, seen: 0_u8, unread: Set::of([]), unchecked: Set::of([]) }), ..self.clone() })
    }

    #[rule("At most one process is in the critical section")]
    fn mutual_exclusion(&self) -> bool {
        self.is_critical(Pid::A) + self.is_critical(Pid::B) + self.is_critical(Pid::C) <= 1
    }

    #[end("The next ticket would pass the bound")]
    fn bound_reached(&self) -> bool {
        self.procs.keys().some(|p| self.procs.get(p).is_some_and(|x| x.pc == Pc::Choosing && x.unread.is_empty() && x.seen == TOP_TICKET))
    }
}
