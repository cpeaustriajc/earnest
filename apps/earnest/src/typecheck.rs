use crate::quint::{front_end, with_front_end};
use earnest_quint::Typechecked;

pub(crate) fn typechecked(shown: &str) -> Option<Typechecked> {
    with_front_end(|| {
        let written = front_end(shown).ok()?.typecheck().ok()?.to_string();
        Typechecked::read(&written)
    })
}
