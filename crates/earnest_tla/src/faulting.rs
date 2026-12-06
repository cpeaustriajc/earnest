use crate::helper::Helper;
use crate::names::Names;

pub(crate) const MISSING_FAULT: &str = "a key, a position or a case that is not there";
pub(crate) const UNDEFINED_FAULT: &str = "a power or a run of numbers that is not defined";

pub(crate) fn faults(helper: Helper) -> bool {
    matches!(
        helper,
        Helper::MapMustGet
            | Helper::MapReplace
            | Helper::SequenceNth
            | Helper::SequenceHead
            | Helper::SequenceTail
            | Helper::SequenceSlice
            | Helper::SequenceReplaceAt
            | Helper::Power
            | Helper::Ascending
    )
}

fn guarded(head: &str, holds: &str, then: &str, fault: &str) -> String {
    format!("{head} == IF {holds} THEN {then} ELSE Fault(\"{fault}\")")
}

pub(crate) fn definition(helper: Helper, names: &mut Names) -> String {
    let name = helper.name();
    match helper {
        Helper::MapMustGet | Helper::MapReplace => {
            let map = names.claim("map");
            let key = names.claim("key");
            let holds = format!("{key} \\in DOMAIN {map}");
            if helper == Helper::MapMustGet {
                let head = format!("{name}({map}, {key})");
                return guarded(&head, &holds, &format!("{map}[{key}]"), MISSING_FAULT);
            }
            let value = names.claim("value");
            let head = format!("{name}({map}, {key}, {value})");
            let then = format!("[{map} EXCEPT ![{key}] = {value}]");
            guarded(&head, &holds, &then, MISSING_FAULT)
        }
        Helper::SequenceNth | Helper::SequenceReplaceAt => {
            let sequence = names.claim("seq");
            let index = names.claim("index");
            let holds = format!("({index} >= 0) /\\ ({index} < Len({sequence}))");
            if helper == Helper::SequenceNth {
                let head = format!("{name}({sequence}, {index})");
                return guarded(
                    &head,
                    &holds,
                    &format!("{sequence}[{index} + 1]"),
                    MISSING_FAULT,
                );
            }
            let item = names.claim("item");
            let head = format!("{name}({sequence}, {index}, {item})");
            let then = format!("[{sequence} EXCEPT ![{index} + 1] = {item}]");
            guarded(&head, &holds, &then, MISSING_FAULT)
        }
        Helper::SequenceHead | Helper::SequenceTail => {
            let sequence = names.claim("seq");
            let head = format!("{name}({sequence})");
            let taken = if helper == Helper::SequenceHead {
                "Head"
            } else {
                "Tail"
            };
            let holds = format!("Len({sequence}) > 0");
            guarded(
                &head,
                &holds,
                &format!("{taken}({sequence})"),
                MISSING_FAULT,
            )
        }
        Helper::SequenceSlice => {
            let sequence = names.claim("seq");
            let from = names.claim("from");
            let to = names.claim("to");
            let head = format!("{name}({sequence}, {from}, {to})");
            let holds = format!("(0 <= {from}) /\\ ({from} <= {to}) /\\ ({to} <= Len({sequence}))");
            let then = format!("SubSeq({sequence}, {from} + 1, {to})");
            guarded(&head, &holds, &then, MISSING_FAULT)
        }
        Helper::Power => {
            let base = names.claim("base");
            let exponent = names.claim("exponent");
            let head = format!("{name}({base}, {exponent})");
            let holds = format!("({exponent} >= 0) /\\ (({base} # 0) \\/ ({exponent} # 0))");
            guarded(
                &head,
                &holds,
                &format!("{base}^{exponent}"),
                UNDEFINED_FAULT,
            )
        }
        _ => {
            let low = names.claim("lo");
            let high = names.claim("hi");
            let index = names.claim("index");
            let head = format!("{name}({low}, {high})");
            let then = format!("[{index} \\in 1..({high} - {low}) |-> {low} + {index} - 1]");
            guarded(&head, &format!("{low} <= {high}"), &then, UNDEFINED_FAULT)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::definition;
    use crate::helper::{EVERY_HELPER, Helper};
    use crate::names::Names;

    fn defined(helper: Helper) -> String {
        let mut names = Names::of_a_module(EVERY_HELPER.iter().map(|each| each.name()));
        definition(helper, &mut names)
    }

    #[test]
    fn a_must_get_faults_on_a_key_the_map_lacks() {
        assert_eq!(
            defined(Helper::MapMustGet),
            "MapMustGet(map, key) == IF key \\in DOMAIN map THEN map[key] \
             ELSE Fault(\"a key, a position or a case that is not there\")"
        );
    }

    #[test]
    fn a_replace_changes_a_key_the_map_has() {
        assert_eq!(
            defined(Helper::MapReplace),
            "MapReplace(map, key, value) == IF key \\in DOMAIN map THEN \
             [map EXCEPT ![key] = value] ELSE Fault(\"a key, a position or a case that is not \
             there\")"
        );
    }

    #[test]
    fn a_position_counts_from_zero_and_faults_outside_the_sequence() {
        assert_eq!(
            defined(Helper::SequenceNth),
            "SeqNth(seq, index) == IF (index >= 0) /\\ (index < Len(seq)) THEN seq[index + 1] \
             ELSE Fault(\"a key, a position or a case that is not there\")"
        );
    }

    #[test]
    fn head_and_tail_fault_on_an_empty_sequence() {
        assert_eq!(
            defined(Helper::SequenceHead),
            "SeqHead(seq) == IF Len(seq) > 0 THEN Head(seq) \
             ELSE Fault(\"a key, a position or a case that is not there\")"
        );
        assert_eq!(
            defined(Helper::SequenceTail),
            "SeqTail(seq) == IF Len(seq) > 0 THEN Tail(seq) \
             ELSE Fault(\"a key, a position or a case that is not there\")"
        );
    }

    #[test]
    fn a_slice_counts_from_zero_and_leaves_out_its_end() {
        assert_eq!(
            defined(Helper::SequenceSlice),
            "SeqSlice(seq, from, to) == IF (0 <= from) /\\ (from <= to) /\\ (to <= Len(seq)) \
             THEN SubSeq(seq, from + 1, to) \
             ELSE Fault(\"a key, a position or a case that is not there\")"
        );
    }

    #[test]
    fn a_power_faults_where_it_is_undefined() {
        assert_eq!(
            defined(Helper::Power),
            "Power(base, exponent) == IF (exponent >= 0) /\\ ((base # 0) \\/ (exponent # 0)) \
             THEN base^exponent ELSE Fault(\"a power or a run of numbers that is not defined\")"
        );
    }

    #[test]
    fn an_ascending_run_leaves_out_its_end() {
        assert_eq!(
            defined(Helper::Ascending),
            "Ascending(lo, hi) == IF lo <= hi THEN [index \\in 1..(hi - lo) |-> lo + index - 1] \
             ELSE Fault(\"a power or a run of numbers that is not defined\")"
        );
    }

    #[test]
    fn every_helper_that_can_fault_needs_the_fault() {
        assert_eq!(Helper::SequenceSlice.needs(), Some(Helper::Fault));
        assert_eq!(Helper::Ascending.needs(), Some(Helper::Fault));
    }
}
