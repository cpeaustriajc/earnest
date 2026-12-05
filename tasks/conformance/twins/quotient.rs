use earnest::model::{Model, model, require};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
struct Quotient {
    #[range(0, 9)]
    number: u8,
    #[range(0, 9)]
    #[initial(0)]
    result: u8,
    #[range(1, 3)]
    #[initial(1)]
    by: u8,
    #[initial(false)]
    done: bool,
}

#[model]
impl Quotient {
    #[action("the number is divided")]
    fn divide(&self, #[range(1, 3)] by: u8) -> Option<Self> {
        require!(!self.done);
        Some(Self {
            result: self.number / by,
            by,
            done: true,
            ..self.clone()
        })
    }

    #[action("the quotient becomes the number")]
    fn take(&self) -> Option<Self> {
        require!(self.done);
        Some(Self {
            number: self.result,
            done: false,
            ..self.clone()
        })
    }

    #[rule("The quotient is the number divided by the divisor, without a fraction")]
    fn floor(&self) -> bool {
        !self.done
            || (self.result * self.by <= self.number
                && self.number < self.result * self.by + self.by)
    }

    #[rule("The quotient is always below the number")]
    fn smaller(&self) -> bool {
        !self.done || self.result < self.number
    }
}
