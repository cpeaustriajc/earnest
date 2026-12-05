use earnest::model::{Model, model, require, view};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
struct Dial {
    #[range(0, 5)]
    #[initial(0)]
    column: u8,
    #[range(0, 5)]
    #[initial(0)]
    row: u8,
}

#[model]
impl Dial {
    #[action("the dial turns east")]
    fn east(&self) -> Option<Self> {
        require!(self.column < 5);
        Some(Self {
            column: self.column + 1,
            ..self.clone()
        })
    }

    #[action("the dial turns north")]
    fn north(&self) -> Option<Self> {
        require!(self.row < 5);
        Some(Self {
            row: self.row + 1,
            ..self.clone()
        })
    }

    #[rule("The dial never reaches the far corner")]
    fn near(&self) -> bool {
        !(self.column == 5 && self.row == 5)
    }

    #[end("The dial is at the far corner")]
    fn far(&self) -> bool {
        self.column == 5 && self.row == 5
    }
}

#[view(title = "Dial")]
impl Dial {
    #[state]
    fn state(&self) -> String {
        format!("x{} y{}", self.column, self.row)
    }
}
