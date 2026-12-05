use super::{Base, Clock, Mark, Move, Origin, Picking, Successors, Tally, Width, Work, every_pick};
use crate::store::{RowLayout, hash_words};
use earnest_ir::{Code, Expression};
use earnest_value::Value;
use hashbrown::HashTable;
use rustc_hash::FxBuildHasher;
use std::hash::BuildHasher;
use std::sync::Mutex;

const LEAST_PARTS: usize = 4096;
const MOST_KEY_WORDS: usize = 4;
pub(super) const MOST_BYTES: usize = 4 << 20;
const LOOKUPS_BEFORE_JUDGING: u64 = 4096;
const LOOKUPS_FOR_EACH_HIT_KEPT: u64 = 8;
const WORD_BITS: usize = 64;
const SLOT_BYTES: usize = size_of::<u32>() + 1;
const QUARTERS_FOR_ANSWERS: usize = 3;

#[derive(Debug)]
pub(super) struct Answers {
    reads: Box<[(usize, usize)]>,
    key_words: usize,
    written: Box<[u64]>,
    most_bytes: usize,
    held: Mutex<Held>,
}

#[derive(Debug, Default)]
struct Held {
    table: HashTable<u32>,
    words: Vec<u64>,
    lookups: u64,
    hits: u64,
    judged: bool,
    given_up: bool,
}

enum Recalled {
    Found(Vec<u64>),
    Missing,
    Off,
}

fn parts_and_fields(expression: &Expression, parts: &mut usize, fields: &mut Vec<usize>) {
    *parts = parts.saturating_add(1);
    if let Expression::Field(field) = expression {
        fields.push(*field);
    }
    expression.each_part(&mut |part| parts_and_fields(part, parts, fields));
}

fn entry_key(words: &[u64], at: u32, width: usize) -> Option<&[u64]> {
    let at = usize::try_from(at).ok()?;
    words.get(at..at.checked_add(width)?)
}

fn bits(count: usize) -> u64 {
    if count >= WORD_BITS {
        u64::MAX
    } else {
        (1_u64 << count) - 1
    }
}

impl Answers {
    pub(super) fn of(
        planned: &Move<'_>,
        sets: &[Option<Code>],
        layout: &RowLayout,
    ) -> Option<Self> {
        let mut parts = 0_usize;
        let mut fields = Vec::new();
        let mut written = vec![0_u64; layout.words()];
        parts_and_fields(planned.action.guard.expression(), &mut parts, &mut fields);
        for (field, code) in &planned.updates {
            if matches!(code.expression(), Expression::Field(own) if own == field) {
                continue;
            }
            parts_and_fields(code.expression(), &mut parts, &mut fields);
            let (from, width) = layout.bits_of(*field)?;
            let width = usize::try_from(width).ok()?;
            for bit in from..from.checked_add(width)? {
                *written.get_mut(bit / WORD_BITS)? |= 1_u64 << (bit % WORD_BITS);
            }
        }
        for set in sets.iter().flatten() {
            parts_and_fields(set.expression(), &mut parts, &mut fields);
        }
        if parts < LEAST_PARTS {
            return None;
        }
        fields.sort_unstable();
        fields.dedup();
        let reads = fields
            .iter()
            .map(|field| {
                let (from, width) = layout.bits_of(*field)?;
                Some((from, usize::try_from(width).ok()?))
            })
            .collect::<Option<Box<[(usize, usize)]>>>()?;
        let key_bits = reads.iter().map(|(_, width)| *width).sum::<usize>();
        let key_words = key_bits.div_ceil(WORD_BITS);
        (key_words <= MOST_KEY_WORDS).then(|| Self {
            reads,
            key_words,
            written: written.into_boxed_slice(),
            most_bytes: MOST_BYTES,
            held: Mutex::new(Held::default()),
        })
    }

    pub(super) fn share(&mut self, among: usize) {
        self.most_bytes = MOST_BYTES / among.max(1);
    }

    fn key(&self, row: &[u64]) -> Option<[u64; MOST_KEY_WORDS]> {
        let mut key = [0_u64; MOST_KEY_WORDS];
        let mut at = 0_usize;
        for (from, width) in &self.reads {
            let mut taken = 0_usize;
            while taken < *width {
                let bit = from.checked_add(taken)?;
                let shift = bit % WORD_BITS;
                let room = WORD_BITS - at % WORD_BITS;
                let piece = (WORD_BITS - shift).min(width - taken).min(room);
                let word = row.get(bit / WORD_BITS)?;
                let part = (word >> shift) & bits(piece);
                *key.get_mut(at / WORD_BITS)? |= part << (at % WORD_BITS);
                at = at.checked_add(piece)?;
                taken = taken.checked_add(piece)?;
            }
        }
        Some(key)
    }

    fn recall(&self, key: &[u64], hash: u64) -> Recalled {
        let Ok(mut held) = self.held.lock() else {
            return Recalled::Off;
        };
        if held.given_up {
            return Recalled::Off;
        }
        held.lookups = held.lookups.saturating_add(1);
        let width = self.key_words;
        let found = {
            let words = &held.words;
            held.table
                .find(hash, |at| entry_key(words, *at, width) == Some(key))
                .and_then(|at| usize::try_from(*at).ok())
                .map(|at| at.saturating_add(width))
        };
        if let Some(header) = found {
            held.hits = held.hits.saturating_add(1);
            let offers = held
                .words
                .get(header)
                .and_then(|count| usize::try_from(*count).ok())
                .and_then(|count| count.checked_mul(self.written.len().saturating_add(1)));
            let start = header.saturating_add(1);
            return offers
                .and_then(|length| held.words.get(start..start.checked_add(length)?))
                .map_or(Recalled::Off, |offers| Recalled::Found(offers.to_vec()));
        }
        if !held.judged && held.lookups >= LOOKUPS_BEFORE_JUDGING {
            held.judged = true;
            if held.hits.saturating_mul(LOOKUPS_FOR_EACH_HIT_KEPT) < held.lookups {
                *held = Held {
                    given_up: true,
                    ..Held::default()
                };
                return Recalled::Off;
            }
        }
        Recalled::Missing
    }

    fn keep(&self, key: &[u64], hash: u64, recording: &Recording<'_>) {
        let Ok(mut held) = self.held.lock() else {
            return;
        };
        if held.given_up {
            return;
        }
        let width = self.key_words;
        let Held { table, words, .. } = &mut *held;
        if table
            .find(hash, |at| entry_key(words, *at, width) == Some(key))
            .is_some()
        {
            return;
        }
        let quarter = self.most_bytes / 4;
        let most_words = quarter * QUARTERS_FOR_ANSWERS / size_of::<u64>();
        let most_entries = quarter / SLOT_BYTES;
        let added = width
            .saturating_add(1)
            .saturating_add(recording.offers.len());
        let needed = words.len().saturating_add(added);
        if needed > most_words || table.len() >= most_entries {
            return;
        }
        if needed > words.capacity() {
            let grown = words
                .capacity()
                .saturating_mul(2)
                .max(needed)
                .min(most_words);
            words.reserve_exact(grown.saturating_sub(words.len()));
        }
        let Ok(at) = u32::try_from(words.len()) else {
            return;
        };
        words.extend_from_slice(key);
        words.push(recording.count);
        words.extend_from_slice(&recording.offers);
        table.insert_unique(hash, at, |at| {
            FxBuildHasher.hash_one(entry_key(words, *at, width).unwrap_or_default())
        });
    }

    fn replay(
        &self,
        offers: &[u64],
        position: usize,
        row: &[u64],
        found: &mut Mark,
        sink: &mut dyn Successors,
        mut tally: Tally,
    ) -> Tally {
        if !tally.has_room() || sink.done() {
            return tally;
        }
        if !offers.is_empty() {
            tally.moving.enabled = true;
        }
        let mut next = row.to_vec();
        for offer in offers.chunks_exact(self.written.len().saturating_add(1)) {
            if !tally.on_time_noting_a_stop(found) {
                break;
            }
            let Some((input, kept)) = offer.split_first() else {
                break;
            };
            for ((into, (was, written)), kept) in
                next.iter_mut().zip(row.iter().zip(&self.written)).zip(kept)
            {
                *into = (was & !written) | kept;
            }
            let input = usize::try_from(*input).unwrap_or(usize::MAX);
            if sink.offer_row(position, input, &next, hash_words(&next)) {
                tally.count();
            }
            if !tally.has_room() || sink.done() {
                break;
            }
        }
        tally
    }
}

struct Recording<'r> {
    sink: &'r mut dyn Successors,
    written: &'r [u64],
    row: Vec<u64>,
    offers: Vec<u64>,
    count: u64,
    rows_only: bool,
}

impl Successors for Recording<'_> {
    fn offer(
        &mut self,
        action: usize,
        input: usize,
        base: Base<'_>,
        updates: &[(usize, Value)],
    ) -> bool {
        if self.rows_only && self.sink.encode(base, updates, &mut self.row) {
            self.count = self.count.saturating_add(1);
            self.offers.push(u64::try_from(input).unwrap_or(u64::MAX));
            self.offers.extend(
                self.row
                    .iter()
                    .zip(self.written)
                    .map(|(word, written)| word & written),
            );
            let hash = hash_words(&self.row);
            return self.sink.offer_row(action, input, &self.row, hash);
        }
        self.rows_only = false;
        self.sink.offer(action, input, base, updates)
    }

    fn offer_row(&mut self, action: usize, input: usize, row: &[u64], hash: u64) -> bool {
        self.rows_only = false;
        self.sink.offer_row(action, input, row, hash)
    }

    fn done(&self) -> bool {
        self.sink.done()
    }
}

#[inline(never)]
pub(super) fn every_pick_remembering(
    picking: &Picking,
    planned: &Move<'_>,
    origin: Origin<'_>,
    work: &mut Work,
    found: &mut Mark,
    sink: &mut dyn Successors,
    tally: Tally,
) -> Tally {
    let (Some(answers), Some(row)) = (&picking.answers, origin.base.row) else {
        return every_pick(picking, planned, origin, work, found, sink, tally);
    };
    let clear = !found.cut_short && found.clock == Clock::Running && found.width == Width::Narrow;
    let whole_key = if clear && sink.takes_rows() {
        answers.key(row)
    } else {
        None
    };
    let Some(key) = whole_key
        .as_ref()
        .and_then(|key| key.get(..answers.key_words))
    else {
        return every_pick(picking, planned, origin, work, found, sink, tally);
    };
    let hash = FxBuildHasher.hash_one(key);
    match answers.recall(key, hash) {
        Recalled::Found(offers) => {
            answers.replay(&offers, origin.position, row, found, sink, tally)
        }
        Recalled::Off => every_pick(picking, planned, origin, work, found, sink, tally),
        Recalled::Missing => {
            let mut recording = Recording {
                sink,
                written: &answers.written,
                row: Vec::new(),
                offers: Vec::new(),
                count: 0,
                rows_only: true,
            };
            let tally = every_pick(picking, planned, origin, work, found, &mut recording, tally);
            let complete = recording.rows_only
                && !found.cut_short
                && found.clock == Clock::Running
                && found.width == Width::Narrow
                && tally.has_room()
                && !recording.sink.done();
            if complete {
                answers.keep(key, hash, &recording);
            }
            tally
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Answers, Base, Held, LOOKUPS_BEFORE_JUDGING, LOOKUPS_FOR_EACH_HIT_KEPT, MOST_BYTES,
        Recalled, Recording, Successors, Value,
    };
    use rustc_hash::FxBuildHasher;
    use std::hash::BuildHasher;
    use std::sync::Mutex;

    struct Nowhere;

    impl Successors for Nowhere {
        fn offer(&mut self, _: usize, _: usize, _: Base<'_>, _: &[(usize, Value)]) -> bool {
            false
        }

        fn offer_row(&mut self, _: usize, _: usize, _: &[u64], _: u64) -> bool {
            false
        }
    }

    const KEPT: u64 = 0;

    fn holding_one_answer() -> Answers {
        let answers = Answers {
            reads: Box::new([(0, 1)]),
            key_words: 1,
            written: Box::new([0]),
            most_bytes: MOST_BYTES,
            held: Mutex::new(Held::default()),
        };
        let recording = Recording {
            sink: &mut Nowhere,
            written: &[0],
            row: Vec::new(),
            offers: Vec::new(),
            count: 0,
            rows_only: true,
        };
        answers.keep(&[KEPT], FxBuildHasher.hash_one([KEPT]), &recording);
        answers
    }

    fn recall(answers: &Answers, key: u64) -> Recalled {
        answers.recall(&[key], FxBuildHasher.hash_one([key]))
    }

    #[test]
    fn a_table_hit_at_the_lookup_that_is_judged_is_judged_at_the_next_miss() {
        let answers = holding_one_answer();
        for missing in 1..LOOKUPS_BEFORE_JUDGING {
            assert!(matches!(recall(&answers, missing), Recalled::Missing));
        }
        assert!(matches!(recall(&answers, KEPT), Recalled::Found(_)));
        assert!(
            matches!(recall(&answers, LOOKUPS_BEFORE_JUDGING), Recalled::Off),
            "one hit in more than {LOOKUPS_FOR_EACH_HIT_KEPT} lookups gives the table up"
        );
        assert!(matches!(recall(&answers, KEPT), Recalled::Off), "for good");
    }

    #[test]
    fn a_table_kept_when_judged_is_not_judged_again() {
        let answers = holding_one_answer();
        for _ in 1..LOOKUPS_BEFORE_JUDGING {
            assert!(matches!(recall(&answers, KEPT), Recalled::Found(_)));
        }
        for missing in 1..=LOOKUPS_BEFORE_JUDGING * LOOKUPS_FOR_EACH_HIT_KEPT {
            assert!(
                matches!(recall(&answers, missing), Recalled::Missing),
                "miss {missing}"
            );
        }
        assert!(matches!(recall(&answers, KEPT), Recalled::Found(_)));
    }
}
