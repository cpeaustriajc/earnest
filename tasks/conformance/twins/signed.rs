use earnest::model::{Model, model, require};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
struct Signed {
    #[one_of(-7, 7)]
    dividend: i8,
    #[one_of(-2, 2)]
    divisor: i8,
    #[range(-4, 4)]
    #[initial(0)]
    quotient: i8,
    #[range(-2, 2)]
    #[initial(0)]
    remainder: i8,
    #[initial(false)]
    done: bool,
}

#[model]
impl Signed {
    #[action("the pair is divided")]
    fn divide(&self) -> Option<Self> {
        require!(!self.done);
        Some(Self {
            quotient: self.dividend / self.divisor,
            remainder: self.dividend % self.divisor,
            done: true,
            ..self.clone()
        })
    }

    #[end("A divided pair is done")]
    fn over(&self) -> bool {
        self.done
    }

    #[rule("The quotient and the remainder give the number back")]
    fn rebuilt(&self) -> bool {
        !self.done || self.quotient * self.divisor + self.remainder == self.dividend
    }

    #[rule("The quotient drops its fraction")]
    fn truncated(&self) -> bool {
        !self.done || self.quotient == 3 || self.quotient == -3
    }

    #[rule("The remainder has the sign of the number")]
    fn signs(&self) -> bool {
        !self.done || self.remainder * self.dividend > 0
    }

    #[rule("The quotient is the floor")]
    fn floored(&self) -> bool {
        !self.done || self.quotient != -3
    }
}
