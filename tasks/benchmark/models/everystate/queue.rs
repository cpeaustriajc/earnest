use earnest::model::{Domain, Model, Sequence, model, require};

const CAPACITY: usize = 4;
const RECEIVED_BOUND: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Item {
    A,
    B,
    C,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct Queue {
    queue: Sequence<Item, 4>,
    received: Sequence<Item, 5>,
}

#[model]
impl Queue {
    #[action("a producer appends an item")]
    fn produce(&self, item: Item) -> Option<Self> {
        require!(self.queue.size() < CAPACITY);
        Some(Self { queue: self.queue.push(item), ..self.clone() })
    }

    #[action("the consumer takes the head of the queue")]
    fn consume(&self) -> Option<Self> {
        require!(self.received.size() < RECEIVED_BOUND);
        let head = self.queue.first()?;
        Some(Self { received: self.received.push(head), queue: self.queue.shift() })
    }

    #[rule("The queue holds at most its capacity")]
    fn type_ok(&self) -> bool {
        self.queue.size() <= CAPACITY
    }

    #[end("Any state may end a run")]
    fn any(&self) -> bool {
        true
    }
}
