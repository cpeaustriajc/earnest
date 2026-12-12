use super::{EvaluationFailure, State, invalid};
use earnest_tla_values::Fingerprint;
use std::collections::{HashMap, hash_map::Entry};

#[derive(Default)]
pub(super) struct Visited {
    first: HashMap<Fingerprint, usize>,
    collisions: HashMap<usize, usize>,
}

pub(super) enum Admission {
    New,
    Known(usize),
    Full,
}

impl Visited {
    pub(super) fn len(&self) -> usize {
        self.first.len() + self.collisions.len()
    }

    pub(super) fn admit(
        &mut self,
        candidate: &State,
        stored: &[State],
        limit: usize,
        runtime: &mut crate::evaluate::RuntimeState,
    ) -> Result<Admission, EvaluationFailure> {
        let fingerprint = candidate
            .values()
            .iter()
            .try_fold(runtime.polynomial.start(), |previous, value| {
                runtime.extend_fingerprint(previous, value)
            })
            .map_err(|error| invalid(&error))?;
        let full = self.len() >= limit;
        match self.first.entry(fingerprint) {
            Entry::Vacant(entry) => {
                if full {
                    return Ok(Admission::Full);
                }
                entry.insert(stored.len());
            }
            Entry::Occupied(entry) => {
                let mut index = *entry.get();
                loop {
                    if same_state(candidate, &stored[index])? {
                        return Ok(Admission::Known(index));
                    }
                    match self.collisions.entry(index) {
                        Entry::Occupied(next) => index = *next.get(),
                        Entry::Vacant(next) => {
                            if full {
                                return Ok(Admission::Full);
                            }
                            next.insert(stored.len());
                            break;
                        }
                    }
                }
            }
        }
        Ok(Admission::New)
    }
}

fn same_state(left: &State, right: &State) -> Result<bool, EvaluationFailure> {
    for (first, second) in left.values().iter().zip(right.values()) {
        if !first.equals(second).map_err(|error| invalid(&error))? {
            return Ok(false);
        }
    }
    Ok(left.values().len() == right.values().len())
}
