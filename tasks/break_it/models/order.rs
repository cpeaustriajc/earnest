use earnest::model::{Model, model, require};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct Order {
    #[range(0, 3)]
    #[initial(None)]
    number: Option<u8>,
}

#[model]
impl Order {
    #[action("the number is set")]
    fn set(&self) -> Option<Self> {
        require!(self.number.is_none());
        Some(Self { number: Some(1), ..self.clone() })
    }

    #[rule("The number is below five")]
    fn ordered(&self) -> bool {
        self.number < Some(5)
    }

    #[end("The number is set")]
    fn done(&self) -> bool {
        self.number.is_some()
    }
}
