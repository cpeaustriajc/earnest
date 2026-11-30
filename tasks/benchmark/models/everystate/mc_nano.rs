use earnest::model::{Domain, Map, Model, Set, model, require};

const GENESIS_BALANCE: i8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Hash {
    H1,
    H2,
    H3,
    H4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Private {
    Prv1,
    Prv2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Public {
    Pub1,
    Pub2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Node {
    N1,
    N2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub enum Kind {
    Genesis,
    Send,
    Open,
    Receive,
    Change,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Block {
    kind: Kind,
    previous: Option<Hash>,
    source: Option<Hash>,
    account: Option<Public>,
    rep: Option<Public>,
    destination: Option<Public>,
    #[range(0, 3)]
    balance: i8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Signature {
    data: Hash,
    signed_with: Private,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Signed {
    block: Block,
    signature: Signature,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Slot {
    node: Node,
    hash: Hash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Domain)]
pub struct Pending {
    node: Node,
    signed: Signed,
}

fn key_pair(private: Private) -> Public {
    match private {
        Private::Prv1 => Public::Pub1,
        Private::Prv2 => Public::Pub2,
    }
}

fn ownership(node: Node) -> Private {
    match node {
        Node::N1 => Private::Prv1,
        Node::N2 => Private::Prv2,
    }
}

fn is_root(kind: Kind) -> bool {
    matches!(kind, Kind::Genesis | Kind::Open)
}

fn receives(block: Block, source: Hash) -> bool {
    matches!(block.kind, Kind::Open | Kind::Receive) && block.source == Some(source)
}

fn genesis_block(account: Public) -> Block {
    Block {
        kind: Kind::Genesis,
        previous: None,
        source: None,
        account: Some(account),
        rep: None,
        destination: None,
        balance: GENESIS_BALANCE,
    }
}

fn open_block(account: Public, source: Hash, rep: Public) -> Block {
    Block {
        kind: Kind::Open,
        previous: None,
        source: Some(source),
        account: Some(account),
        rep: Some(rep),
        destination: None,
        balance: 0,
    }
}

fn send_block(previous: Hash, balance: i8, destination: Public) -> Block {
    Block {
        kind: Kind::Send,
        previous: Some(previous),
        source: None,
        account: None,
        rep: None,
        destination: Some(destination),
        balance,
    }
}

fn receive_block(previous: Hash, source: Hash) -> Block {
    Block {
        kind: Kind::Receive,
        previous: Some(previous),
        source: Some(source),
        account: None,
        rep: None,
        destination: None,
        balance: 0,
    }
}

fn change_block(previous: Hash, rep: Public) -> Block {
    Block {
        kind: Kind::Change,
        previous: Some(previous),
        source: None,
        account: None,
        rep: Some(rep),
        destination: None,
        balance: 0,
    }
}

fn well_formed(block: Block) -> bool {
    match block.kind {
        Kind::Genesis => {
            block.previous.is_none()
                && block.source.is_none()
                && block.account.is_some()
                && block.rep.is_none()
                && block.destination.is_none()
                && block.balance == GENESIS_BALANCE
        }
        Kind::Send => {
            block.previous.is_some()
                && block.source.is_none()
                && block.account.is_none()
                && block.rep.is_none()
                && block.destination.is_some()
        }
        Kind::Open => {
            block.previous.is_none()
                && block.source.is_some()
                && block.account.is_some()
                && block.rep.is_some()
                && block.destination.is_none()
                && block.balance == 0
        }
        Kind::Receive => {
            block.previous.is_some()
                && block.source.is_some()
                && block.account.is_none()
                && block.rep.is_none()
                && block.destination.is_none()
                && block.balance == 0
        }
        Kind::Change => {
            block.previous.is_some()
                && block.source.is_none()
                && block.account.is_none()
                && block.rep.is_some()
                && block.destination.is_none()
                && block.balance == 0
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Model)]
pub struct Nano {
    hash_function: Map<Hash, Block>,
    #[initial(None)]
    last_hash: Option<Hash>,
    ledger: Map<Slot, Signed>,
    received: Set<Pending>,
}

#[model]
impl Nano {
    fn first_free(&self) -> Option<Hash> {
        if !self.hash_function.has(Hash::H1) {
            Some(Hash::H1)
        } else if !self.hash_function.has(Hash::H2) {
            Some(Hash::H2)
        } else if !self.hash_function.has(Hash::H3) {
            Some(Hash::H3)
        } else if !self.hash_function.has(Hash::H4) {
            Some(Hash::H4)
        } else {
            None
        }
    }

    fn undefined_hashes_exist(&self) -> bool {
        self.first_free().is_some()
    }

    fn hash_of(&self, block: Block) -> Option<Hash> {
        if self.hash_function.get(Hash::H1) == Some(block) {
            Some(Hash::H1)
        } else if self.hash_function.get(Hash::H2) == Some(block) {
            Some(Hash::H2)
        } else if self.hash_function.get(Hash::H3) == Some(block) {
            Some(Hash::H3)
        } else if self.hash_function.get(Hash::H4) == Some(block) {
            Some(Hash::H4)
        } else {
            self.first_free()
        }
    }

    fn entry(&self, node: Node, hash: Hash) -> Option<Signed> {
        self.ledger.get(Slot { node, hash })
    }

    fn block_at(&self, node: Node, hash: Hash) -> Option<Block> {
        self.entry(node, hash)
            .map_or(None, |signed| Some(signed.block))
    }

    fn has_block(&self, node: Node, hash: Hash) -> bool {
        self.ledger.has(Slot { node, hash })
    }

    fn kind_at(&self, node: Node, hash: Hash) -> Option<Kind> {
        self.block_at(node, hash)
            .map_or(None, |block| Some(block.kind))
    }

    fn owner_1(&self, node: Node, hash: Hash) -> Option<Public> {
        self.block_at(node, hash).map_or(None, |block| {
            if is_root(block.kind) {
                block.account
            } else {
                None
            }
        })
    }

    fn owner_2(&self, node: Node, hash: Hash) -> Option<Public> {
        self.block_at(node, hash).map_or(None, |block| {
            if is_root(block.kind) {
                block.account
            } else {
                block
                    .previous
                    .map_or(None, |previous| self.owner_1(node, previous))
            }
        })
    }

    fn owner_3(&self, node: Node, hash: Hash) -> Option<Public> {
        self.block_at(node, hash).map_or(None, |block| {
            if is_root(block.kind) {
                block.account
            } else {
                block
                    .previous
                    .map_or(None, |previous| self.owner_2(node, previous))
            }
        })
    }

    fn owner_of(&self, node: Node, hash: Hash) -> Option<Public> {
        self.block_at(node, hash).map_or(None, |block| {
            if is_root(block.kind) {
                block.account
            } else {
                block
                    .previous
                    .map_or(None, |previous| self.owner_3(node, previous))
            }
        })
    }

    fn weigh_1(&self, block: Block) -> i8 {
        match block.kind {
            Kind::Genesis | Kind::Send => block.balance,
            _ => 0,
        }
    }

    fn balance_1(&self, node: Node, hash: Hash) -> i8 {
        self.block_at(node, hash)
            .map_or(0, |block| self.weigh_1(block))
    }

    fn sent_1(&self, node: Node, hash: Hash) -> i8 {
        self.block_at(node, hash).map_or(0, |send| {
            send.previous
                .map_or(0, |previous| self.balance_1(node, previous))
                - send.balance
        })
    }

    fn weigh_2(&self, node: Node, block: Block) -> i8 {
        match block.kind {
            Kind::Genesis | Kind::Send => block.balance,
            Kind::Open => block.source.map_or(0, |source| self.sent_1(node, source)),
            Kind::Receive => {
                block
                    .previous
                    .map_or(0, |previous| self.balance_1(node, previous))
                    + block.source.map_or(0, |source| self.sent_1(node, source))
            }
            Kind::Change => block
                .previous
                .map_or(0, |previous| self.balance_1(node, previous)),
        }
    }

    fn balance_2(&self, node: Node, hash: Hash) -> i8 {
        self.block_at(node, hash)
            .map_or(0, |block| self.weigh_2(node, block))
    }

    fn sent_2(&self, node: Node, hash: Hash) -> i8 {
        self.block_at(node, hash).map_or(0, |send| {
            send.previous
                .map_or(0, |previous| self.balance_2(node, previous))
                - send.balance
        })
    }

    fn weigh_3(&self, node: Node, block: Block) -> i8 {
        match block.kind {
            Kind::Genesis | Kind::Send => block.balance,
            Kind::Open => block.source.map_or(0, |source| self.sent_2(node, source)),
            Kind::Receive => {
                block
                    .previous
                    .map_or(0, |previous| self.balance_2(node, previous))
                    + block.source.map_or(0, |source| self.sent_2(node, source))
            }
            Kind::Change => block
                .previous
                .map_or(0, |previous| self.balance_2(node, previous)),
        }
    }

    fn balance_3(&self, node: Node, hash: Hash) -> i8 {
        self.block_at(node, hash)
            .map_or(0, |block| self.weigh_3(node, block))
    }

    fn sent_3(&self, node: Node, hash: Hash) -> i8 {
        self.block_at(node, hash).map_or(0, |send| {
            send.previous
                .map_or(0, |previous| self.balance_3(node, previous))
                - send.balance
        })
    }

    fn weigh_4(&self, node: Node, block: Block) -> i8 {
        match block.kind {
            Kind::Genesis | Kind::Send => block.balance,
            Kind::Open => block.source.map_or(0, |source| self.sent_3(node, source)),
            Kind::Receive => {
                block
                    .previous
                    .map_or(0, |previous| self.balance_3(node, previous))
                    + block.source.map_or(0, |source| self.sent_3(node, source))
            }
            Kind::Change => block
                .previous
                .map_or(0, |previous| self.balance_3(node, previous)),
        }
    }

    fn balance_at(&self, node: Node, hash: Hash) -> i8 {
        self.block_at(node, hash)
            .map_or(0, |block| self.weigh_4(node, block))
    }

    fn is_account_open(&self, node: Node, account: Public) -> bool {
        self.ledger.keys().some(|slot| {
            slot.node == node
                && self
                    .block_at(node, slot.hash)
                    .is_some_and(|block| is_root(block.kind) && block.account == Some(account))
        })
    }

    fn is_send_received(&self, node: Node, source: Hash) -> bool {
        self.ledger.keys().some(|slot| {
            slot.node == node
                && self
                    .block_at(node, slot.hash)
                    .is_some_and(|block| receives(block, source))
        })
    }

    fn valid_open(&self, node: Node, block: Block) -> bool {
        block.source.is_some_and(|source| {
            self.kind_at(node, source) == Some(Kind::Send)
                && self
                    .block_at(node, source)
                    .is_some_and(|send| send.destination == block.account)
        })
    }

    fn valid_send(&self, node: Node, block: Block) -> bool {
        block.previous.is_some_and(|previous| {
            self.has_block(node, previous) && block.balance <= self.balance_at(node, previous)
        })
    }

    fn valid_receive(&self, node: Node, block: Block) -> bool {
        block.previous.is_some_and(|previous| {
            self.has_block(node, previous)
                && block.source.is_some_and(|source| {
                    self.kind_at(node, source) == Some(Kind::Send)
                        && self
                            .block_at(node, source)
                            .is_some_and(|send| send.destination == self.owner_of(node, previous))
                })
        })
    }

    fn valid_change(&self, node: Node, block: Block) -> bool {
        block
            .previous
            .is_some_and(|previous| self.has_block(node, previous))
    }

    fn broadcast(&self, signed: Signed) -> Set<Pending> {
        self.received
            .add(Pending {
                node: Node::N1,
                signed,
            })
            .add(Pending {
                node: Node::N2,
                signed,
            })
    }

    fn created(&self, block: Block, hash: Hash, signer: Private) -> Self {
        let signed = Signed {
            block,
            signature: Signature {
                data: hash,
                signed_with: signer,
            },
        };
        Self {
            hash_function: self.hash_function.set(hash, block),
            last_hash: Some(hash),
            received: self.broadcast(signed),
            ..self.clone()
        }
    }

    fn processed(&self, node: Node, signed: Signed, hash: Hash) -> Self {
        Self {
            hash_function: self.hash_function.set(hash, signed.block),
            last_hash: Some(hash),
            ledger: self.ledger.set(Slot { node, hash }, signed),
            received: self.received.delete(Pending { node, signed }),
            ..self.clone()
        }
    }

    fn pending_signed(&self, node: Node, hash: Hash, signer: Private) -> Option<Signed> {
        self.hash_function.get(hash).map_or(None, |block| {
            let signed = Signed {
                block,
                signature: Signature {
                    data: hash,
                    signed_with: signer,
                },
            };
            if self.received.has(Pending { node, signed }) {
                Some(signed)
            } else {
                None
            }
        })
    }

    #[action("a key creates the genesis block")]
    fn create_genesis_block(&self, private: Private) -> Option<Self> {
        require!(self.undefined_hashes_exist());
        require!(self.last_hash.is_none());
        let block = genesis_block(key_pair(private));
        let hash = self.hash_of(block)?;
        let signed = Signed {
            block,
            signature: Signature {
                data: hash,
                signed_with: private,
            },
        };
        Some(Self {
            hash_function: self.hash_function.set(hash, block),
            last_hash: Some(hash),
            ledger: self
                .ledger
                .set(
                    Slot {
                        node: Node::N1,
                        hash,
                    },
                    signed,
                )
                .set(
                    Slot {
                        node: Node::N2,
                        hash,
                    },
                    signed,
                ),
            ..self.clone()
        })
    }

    #[action("a node creates an open block")]
    fn create_open_block(&self, node: Node, rep: Public, source: Hash) -> Option<Self> {
        require!(self.undefined_hashes_exist());
        let private = ownership(node);
        let block = open_block(key_pair(private), source, rep);
        require!(self.valid_open(node, block));
        let hash = self.hash_of(block)?;
        Some(self.created(block, hash, private))
    }

    #[action("a node creates a send block")]
    fn create_send_block(
        &self,
        node: Node,
        previous: Hash,
        recipient: Public,
        #[range(0, 3)] balance: i8,
    ) -> Option<Self> {
        require!(self.undefined_hashes_exist());
        let private = ownership(node);
        require!(self.has_block(node, previous));
        require!(self.owner_of(node, previous) == Some(key_pair(private)));
        let block = send_block(previous, balance, recipient);
        require!(self.valid_send(node, block));
        let hash = self.hash_of(block)?;
        Some(self.created(block, hash, private))
    }

    #[action("a node creates a receive block")]
    fn create_receive_block(&self, node: Node, previous: Hash, source: Hash) -> Option<Self> {
        require!(self.undefined_hashes_exist());
        let private = ownership(node);
        require!(self.has_block(node, previous));
        require!(self.owner_of(node, previous) == Some(key_pair(private)));
        let block = receive_block(previous, source);
        require!(self.valid_receive(node, block));
        let hash = self.hash_of(block)?;
        Some(self.created(block, hash, private))
    }

    #[action("a node creates a change block")]
    fn create_change_rep_block(&self, node: Node, previous: Hash, rep: Public) -> Option<Self> {
        require!(self.undefined_hashes_exist());
        let private = ownership(node);
        require!(self.has_block(node, previous));
        require!(self.owner_of(node, previous) == Some(key_pair(private)));
        let block = change_block(previous, rep);
        require!(self.valid_change(node, block));
        let hash = self.hash_of(block)?;
        Some(self.created(block, hash, private))
    }

    #[action("a node processes a received open block")]
    fn process_open_block(&self, node: Node, sent: Hash, signer: Private) -> Option<Self> {
        require!(self.undefined_hashes_exist());
        let signed = self.pending_signed(node, sent, signer)?;
        let block = signed.block;
        require!(block.kind == Kind::Open);
        require!(self.valid_open(node, block));
        let account = block.account?;
        require!(!self.is_account_open(node, account));
        let hash = self.hash_of(block)?;
        require!(key_pair(signer) == account);
        require!(signed.signature.data == hash);
        Some(self.processed(node, signed, hash))
    }

    #[action("a node processes a received send block")]
    fn process_send_block(&self, node: Node, sent: Hash, signer: Private) -> Option<Self> {
        require!(self.undefined_hashes_exist());
        let signed = self.pending_signed(node, sent, signer)?;
        let block = signed.block;
        require!(block.kind == Kind::Send);
        require!(self.valid_send(node, block));
        let hash = self.hash_of(block)?;
        let previous = block.previous?;
        require!(self.owner_of(node, previous) == Some(key_pair(signer)));
        require!(signed.signature.data == hash);
        Some(self.processed(node, signed, hash))
    }

    #[action("a node processes a received receive block")]
    fn process_receive_block(&self, node: Node, sent: Hash, signer: Private) -> Option<Self> {
        require!(self.undefined_hashes_exist());
        let signed = self.pending_signed(node, sent, signer)?;
        let block = signed.block;
        require!(block.kind == Kind::Receive);
        require!(self.valid_receive(node, block));
        let source = block.source?;
        require!(!self.is_send_received(node, source));
        let hash = self.hash_of(block)?;
        let previous = block.previous?;
        require!(self.owner_of(node, previous) == Some(key_pair(signer)));
        require!(signed.signature.data == hash);
        Some(self.processed(node, signed, hash))
    }

    #[action("a node processes a received change block")]
    fn process_change_rep_block(&self, node: Node, sent: Hash, signer: Private) -> Option<Self> {
        require!(self.undefined_hashes_exist());
        let signed = self.pending_signed(node, sent, signer)?;
        let block = signed.block;
        require!(block.kind == Kind::Change);
        require!(self.valid_change(node, block));
        let hash = self.hash_of(block)?;
        let previous = block.previous?;
        require!(self.owner_of(node, previous) == Some(key_pair(signer)));
        require!(signed.signature.data == hash);
        Some(self.processed(node, signed, hash))
    }

    #[action("the hashes are used up and the chain stutters")]
    fn stutter_when_hashes_depleted(&self) -> Option<Self> {
        require!(!self.undefined_hashes_exist());
        Some(self.clone())
    }

    #[rule("Every block, signature and ledger entry is well formed")]
    fn type_invariant(&self) -> bool {
        self.hash_function.keys().every(|hash| {
            self.hash_function
                .get(hash)
                .is_some_and(|block| well_formed(block))
        }) && self.ledger.keys().every(|slot| {
            self.entry(slot.node, slot.hash)
                .is_some_and(|signed| well_formed(signed.block))
        }) && self
            .received
            .every(|pending| well_formed(pending.signed.block))
    }

    #[rule("Every ledger entry is signed by its account over its own hash")]
    fn safety_invariant(&self) -> bool {
        self.ledger.keys().every(|slot| {
            self.entry(slot.node, slot.hash).is_some_and(|signed| {
                self.owner_of(slot.node, slot.hash) == Some(key_pair(signed.signature.signed_with))
                    && signed.signature.data == slot.hash
            })
        })
    }
}
