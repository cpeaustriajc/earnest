use earnest::model::{Domain, Map, Model, model, require};

const MEALS_MAX: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Seat {
    S0,
    S1,
    S2,
    S3,
    S4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Phase {
    Thinking,
    Hungry,
    Eating,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Diner {
    phase: Phase,
    #[range(0, 2)]
    meals: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Fork {
    holder: Option<Seat>,
}

const THINKING: Diner = Diner { phase: Phase::Thinking, meals: 0 };
const FREE: Fork = Fork { holder: None };

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct Philosophers {
    #[initial(Map::of([(Seat::S0, THINKING), (Seat::S1, THINKING), (Seat::S2, THINKING), (Seat::S3, THINKING), (Seat::S4, THINKING)]))]
    diners: Map<Seat, Diner>,
    #[initial(Map::of([(Seat::S0, FREE), (Seat::S1, FREE), (Seat::S2, FREE), (Seat::S3, FREE), (Seat::S4, FREE)]))]
    forks: Map<Seat, Fork>,
}

fn right(seat: Seat) -> Seat {
    match seat {
        Seat::S0 => Seat::S1,
        Seat::S1 => Seat::S2,
        Seat::S2 => Seat::S3,
        Seat::S3 => Seat::S4,
        Seat::S4 => Seat::S0,
    }
}

#[model]
impl Philosophers {
    fn diner(&self, seat: Seat) -> Diner {
        self.diners.get(seat).unwrap_or(THINKING)
    }

    fn holder(&self, fork: Seat) -> Option<Seat> {
        self.forks.get(fork).map_or(None, |f| f.holder)
    }

    fn holds_both(&self, seat: Seat) -> bool {
        self.holder(seat) == Some(seat) && self.holder(right(seat)) == Some(seat)
    }

    #[action("a thinking philosopher gets hungry")]
    fn hunger(&self, seat: Seat) -> Option<Self> {
        let me = self.diner(seat);
        require!(me.phase == Phase::Thinking && me.meals < MEALS_MAX);
        Some(Self { diners: self.diners.set(seat, Diner { phase: Phase::Hungry, ..me }), ..self.clone() })
    }

    #[action("a hungry philosopher picks up the left fork")]
    fn pick_left(&self, seat: Seat) -> Option<Self> {
        require!(self.diner(seat).phase == Phase::Hungry && self.holder(seat).is_none());
        Some(Self { forks: self.forks.set(seat, Fork { holder: Some(seat) }), ..self.clone() })
    }

    #[action("a hungry philosopher picks up the right fork")]
    fn pick_right(&self, seat: Seat) -> Option<Self> {
        require!(self.diner(seat).phase == Phase::Hungry && self.holder(right(seat)).is_none());
        Some(Self { forks: self.forks.set(right(seat), Fork { holder: Some(seat) }), ..self.clone() })
    }

    #[action("a philosopher with both forks eats")]
    fn eat(&self, seat: Seat) -> Option<Self> {
        let me = self.diner(seat);
        require!(me.phase == Phase::Hungry && self.holds_both(seat));
        Some(Self { diners: self.diners.set(seat, Diner { phase: Phase::Eating, meals: me.meals + 1 }), ..self.clone() })
    }

    #[action("an eating philosopher puts both forks down")]
    fn finish(&self, seat: Seat) -> Option<Self> {
        let me = self.diner(seat);
        require!(me.phase == Phase::Eating);
        let freed = self.forks.set(seat, FREE).set(right(seat), FREE);
        Some(Self { diners: self.diners.set(seat, Diner { phase: Phase::Thinking, ..me }), forks: freed })
    }

    #[rule("Every seat has a diner and a fork")]
    fn type_ok(&self) -> bool {
        self.diners.size() == 5 && self.forks.size() == 5
    }

    #[rule("An eating philosopher holds both forks")]
    fn no_shared_fork(&self) -> bool {
        self.diners.keys().every(|seat| self.diner(seat).phase != Phase::Eating || self.holds_both(seat))
    }

    #[end("Any state may end a run")]
    fn any(&self) -> bool {
        true
    }
}
