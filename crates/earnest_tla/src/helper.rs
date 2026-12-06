use crate::names::Names;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Helper {
    Fault,
    Remainder,
    Division,
    FlooredRemainder,
    FlooredDivision,
    TruncatedRemainder,
    TruncatedDivision,
    EmptyMap,
    MapSet,
    MapDelete,
    MapGet,
    MapGetOptional,
    SequenceGet,
    SequenceGetOptional,
    SequenceFirst,
    SequenceFirstOptional,
    SequenceLast,
    SequenceLastOptional,
    SequenceShift,
    SequencePop,
    SequenceIncludes,
    SequenceItems,
    TextRank,
    MapMustGet,
    MapReplace,
    SequenceNth,
    SequenceHead,
    SequenceTail,
    SequenceSlice,
    SequenceReplaceAt,
    Power,
    Ascending,
}

pub(crate) const EVERY_HELPER: [Helper; 32] = [
    Helper::Fault,
    Helper::Remainder,
    Helper::Division,
    Helper::FlooredRemainder,
    Helper::FlooredDivision,
    Helper::TruncatedRemainder,
    Helper::TruncatedDivision,
    Helper::EmptyMap,
    Helper::MapSet,
    Helper::MapDelete,
    Helper::MapGet,
    Helper::MapGetOptional,
    Helper::SequenceGet,
    Helper::SequenceGetOptional,
    Helper::SequenceFirst,
    Helper::SequenceFirstOptional,
    Helper::SequenceLast,
    Helper::SequenceLastOptional,
    Helper::SequenceShift,
    Helper::SequencePop,
    Helper::SequenceIncludes,
    Helper::SequenceItems,
    Helper::TextRank,
    Helper::MapMustGet,
    Helper::MapReplace,
    Helper::SequenceNth,
    Helper::SequenceHead,
    Helper::SequenceTail,
    Helper::SequenceSlice,
    Helper::SequenceReplaceAt,
    Helper::Power,
    Helper::Ascending,
];

pub(crate) const REMAINDER_FAULT: &str = "a remainder with a negative number or a divisor below 1";
pub(crate) const DIVISION_FAULT: &str = "a division with a negative number or a divisor below 1";
pub(crate) const BY_ZERO_FAULT: &str = "a division or a remainder by zero";

impl Helper {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Fault => "Fault",
            Self::Remainder => "Remainder",
            Self::Division => "Division",
            Self::FlooredRemainder => "FlooredRemainder",
            Self::FlooredDivision => "FlooredDivision",
            Self::TruncatedRemainder => "TruncatedRemainder",
            Self::TruncatedDivision => "TruncatedDivision",
            Self::EmptyMap => "EmptyMap",
            Self::MapSet => "MapSet",
            Self::MapDelete => "MapDelete",
            Self::MapGet => "MapGet",
            Self::MapGetOptional => "MapGetOptional",
            Self::SequenceGet => "SeqGet",
            Self::SequenceGetOptional => "SeqGetOptional",
            Self::SequenceFirst => "SeqFirst",
            Self::SequenceFirstOptional => "SeqFirstOptional",
            Self::SequenceLast => "SeqLast",
            Self::SequenceLastOptional => "SeqLastOptional",
            Self::SequenceShift => "SeqShift",
            Self::SequencePop => "SeqPop",
            Self::SequenceIncludes => "SeqIncludes",
            Self::SequenceItems => "SeqItems",
            Self::TextRank => "TextRank",
            Self::MapMustGet => "MapMustGet",
            Self::MapReplace => "MapReplace",
            Self::SequenceNth => "SeqNth",
            Self::SequenceHead => "SeqHead",
            Self::SequenceTail => "SeqTail",
            Self::SequenceSlice => "SeqSlice",
            Self::SequenceReplaceAt => "SeqReplaceAt",
            Self::Power => "Power",
            Self::Ascending => "Ascending",
        }
    }

    pub(crate) fn needs(self) -> Option<Self> {
        match self {
            Self::Remainder
            | Self::Division
            | Self::FlooredRemainder
            | Self::FlooredDivision
            | Self::TruncatedRemainder
            | Self::TruncatedDivision => Some(Self::Fault),
            other if crate::faulting::faults(other) => Some(Self::Fault),
            _ => None,
        }
    }

    pub(crate) fn definition(self, module: &Names, texts: &[String]) -> String {
        let mut names = module.clone();
        let name = self.name();
        match self {
            Self::Fault => {
                let message = names.claim("message");
                format!("{name}({message}) == Assert(FALSE, {message})")
            }
            Self::Remainder => {
                let left = names.claim("left");
                let right = names.claim("right");
                format!(
                    "{name}({left}, {right}) == IF ({left} >= 0) /\\ ({right} >= 1) \
                     THEN {left} % {right} ELSE Fault(\"{REMAINDER_FAULT}\")"
                )
            }
            Self::Division => {
                let left = names.claim("left");
                let right = names.claim("right");
                format!(
                    "{name}({left}, {right}) == IF ({left} >= 0) /\\ ({right} >= 1) \
                     THEN {left} \\div {right} ELSE Fault(\"{DIVISION_FAULT}\")"
                )
            }
            Self::FlooredRemainder => {
                let left = names.claim("left");
                let right = names.claim("right");
                format!(
                    "{name}({left}, {right}) == IF {right} > 0 THEN {left} % {right} \
                     ELSE IF {right} < 0 THEN -((-{left}) % (-{right})) \
                     ELSE Fault(\"{BY_ZERO_FAULT}\")"
                )
            }
            Self::FlooredDivision => {
                let left = names.claim("left");
                let right = names.claim("right");
                format!(
                    "{name}({left}, {right}) == IF {right} > 0 THEN {left} \\div {right} \
                     ELSE IF {right} < 0 THEN (-{left}) \\div (-{right}) \
                     ELSE Fault(\"{BY_ZERO_FAULT}\")"
                )
            }
            Self::TruncatedRemainder => {
                let left = names.claim("left");
                let right = names.claim("right");
                format!(
                    "{name}({left}, {right}) == IF {right} > 0 THEN \
                     (IF {left} >= 0 THEN {left} % {right} ELSE -((-{left}) % {right})) \
                     ELSE IF {right} < 0 THEN \
                     (IF {left} >= 0 THEN {left} % (-{right}) ELSE -((-{left}) % (-{right}))) \
                     ELSE Fault(\"{BY_ZERO_FAULT}\")"
                )
            }
            Self::TruncatedDivision => {
                let left = names.claim("left");
                let right = names.claim("right");
                format!(
                    "{name}({left}, {right}) == IF {right} > 0 THEN \
                     (IF {left} >= 0 THEN {left} \\div {right} ELSE -((-{left}) \\div {right})) \
                     ELSE IF {right} < 0 THEN \
                     (IF {left} >= 0 THEN -({left} \\div (-{right})) ELSE (-{left}) \\div (-{right})) \
                     ELSE Fault(\"{BY_ZERO_FAULT}\")"
                )
            }
            Self::TextRank => {
                let text = names.claim("text");
                let index = names.claim("index");
                let listed = texts
                    .iter()
                    .map(|each| crate::scribe::quoted(each))
                    .collect::<Vec<String>>()
                    .join(", ");
                let last = texts.len();
                format!(
                    "{name}({text}) == CHOOSE {index} \\in 1..{last} : <<{listed}>>[{index}] = {text}"
                )
            }
            Self::EmptyMap => {
                let key = names.claim("key");
                format!("{name} == [{key} \\in {{}} |-> {key}]")
            }
            Self::MapSet | Self::MapDelete | Self::MapGet | Self::MapGetOptional => {
                on_a_map(self, &mut names)
            }
            Self::SequenceGet | Self::SequenceGetOptional => {
                let sequence = names.claim("seq");
                let index = names.claim("index");
                let found = wrapped(self, &format!("{sequence}[{index} + 1]"));
                format!(
                    "{name}({sequence}, {index}) == IF ({index} >= 0) /\\ ({index} < Len({sequence})) \
                     THEN {found} ELSE <<>>"
                )
            }
            other if crate::faulting::faults(other) => {
                crate::faulting::definition(other, &mut names)
            }
            _ => on_a_sequence(self, &mut names),
        }
    }
}

fn wrapped(helper: Helper, found: &str) -> String {
    match helper {
        Helper::MapGetOptional
        | Helper::SequenceGetOptional
        | Helper::SequenceFirstOptional
        | Helper::SequenceLastOptional => found.to_owned(),
        _ => format!("<<{found}>>"),
    }
}

fn on_a_map(helper: Helper, names: &mut Names) -> String {
    let name = helper.name();
    let map = names.claim("map");
    let key = names.claim("key");
    match helper {
        Helper::MapSet => {
            let value = names.claim("value");
            let other = names.claim("other");
            format!(
                "{name}({map}, {key}, {value}) == [{other} \\in (DOMAIN {map}) \\cup {{{key}}} \
                 |-> IF {other} = {key} THEN {value} ELSE {map}[{other}]]"
            )
        }
        Helper::MapDelete => {
            let other = names.claim("other");
            format!(
                "{name}({map}, {key}) == [{other} \\in (DOMAIN {map}) \\ {{{key}}} \
                 |-> {map}[{other}]]"
            )
        }
        _ => {
            let found = wrapped(helper, &format!("{map}[{key}]"));
            format!("{name}({map}, {key}) == IF {key} \\in DOMAIN {map} THEN {found} ELSE <<>>")
        }
    }
}

fn on_a_sequence(helper: Helper, names: &mut Names) -> String {
    let name = helper.name();
    let sequence = names.claim("seq");
    match helper {
        Helper::SequenceFirst | Helper::SequenceFirstOptional => {
            let found = wrapped(helper, &format!("Head({sequence})"));
            format!("{name}({sequence}) == IF Len({sequence}) = 0 THEN <<>> ELSE {found}")
        }
        Helper::SequenceLast | Helper::SequenceLastOptional => {
            let found = wrapped(helper, &format!("{sequence}[Len({sequence})]"));
            format!("{name}({sequence}) == IF Len({sequence}) = 0 THEN <<>> ELSE {found}")
        }
        Helper::SequenceShift => {
            format!(
                "{name}({sequence}) == IF Len({sequence}) = 0 THEN {sequence} ELSE Tail({sequence})"
            )
        }
        Helper::SequencePop => format!(
            "{name}({sequence}) == IF Len({sequence}) = 0 THEN {sequence} ELSE SubSeq({sequence}, 1, Len({sequence}) - 1)"
        ),
        Helper::SequenceIncludes => {
            let item = names.claim("item");
            let index = names.claim("index");
            format!(
                "{name}({sequence}, {item}) == \\E {index} \\in DOMAIN {sequence} : {sequence}[{index}] = {item}"
            )
        }
        _ => {
            let index = names.claim("index");
            format!(
                "{name}({sequence}) == {{{sequence}[{index}] : {index} \\in DOMAIN {sequence}}}"
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EVERY_HELPER, Helper};
    use crate::names::Names;

    fn module() -> Names {
        Names::of_a_module(EVERY_HELPER.iter().map(|helper| helper.name()))
    }

    fn defined(helper: Helper) -> String {
        helper.definition(&module(), &[])
    }

    #[test]
    fn a_fault_stops_the_checker_with_its_message() {
        assert_eq!(
            defined(Helper::Fault),
            "Fault(message) == Assert(FALSE, message)"
        );
    }

    #[test]
    fn a_remainder_is_a_fault_where_the_engine_has_one() {
        assert_eq!(
            defined(Helper::Remainder),
            "Remainder(left, right) == IF (left >= 0) /\\ (right >= 1) THEN left % right \
             ELSE Fault(\"a remainder with a negative number or a divisor below 1\")"
        );
    }

    #[test]
    fn a_floored_remainder_takes_a_positive_divisor_only_and_faults_on_zero() {
        assert_eq!(
            defined(Helper::FlooredRemainder),
            "FlooredRemainder(left, right) == IF right > 0 THEN left % right ELSE IF right < 0 \
             THEN -((-left) % (-right)) ELSE Fault(\"a division or a remainder by zero\")"
        );
    }

    #[test]
    fn a_floored_division_takes_a_positive_divisor_only_and_faults_on_zero() {
        assert_eq!(
            defined(Helper::FlooredDivision),
            "FlooredDivision(left, right) == IF right > 0 THEN left \\div right ELSE IF right \
             < 0 THEN (-left) \\div (-right) ELSE Fault(\"a division or a remainder by zero\")"
        );
    }

    #[test]
    fn the_empty_map_is_the_function_of_no_key() {
        assert_eq!(
            defined(Helper::EmptyMap),
            "EmptyMap == [key \\in {} |-> key]"
        );
    }

    #[test]
    fn setting_a_key_adds_it_to_the_keys_and_keeps_the_other_values() {
        assert_eq!(
            defined(Helper::MapSet),
            "MapSet(map, key, value) == [other \\in (DOMAIN map) \\cup {key} |-> \
             IF other = key THEN value ELSE map[other]]"
        );
    }

    #[test]
    fn deleting_a_key_takes_it_from_the_keys() {
        assert_eq!(
            defined(Helper::MapDelete),
            "MapDelete(map, key) == [other \\in (DOMAIN map) \\ {key} |-> map[other]]"
        );
    }

    #[test]
    fn a_map_read_is_null_for_a_missing_key_and_wraps_a_plain_value() {
        assert_eq!(
            defined(Helper::MapGet),
            "MapGet(map, key) == IF key \\in DOMAIN map THEN <<map[key]>> ELSE <<>>"
        );
        assert_eq!(
            defined(Helper::MapGetOptional),
            "MapGetOptional(map, key) == IF key \\in DOMAIN map THEN map[key] ELSE <<>>"
        );
    }

    #[test]
    fn a_position_counts_from_zero_and_is_null_outside_the_sequence() {
        assert_eq!(
            defined(Helper::SequenceGet),
            "SeqGet(seq, index) == IF (index >= 0) /\\ (index < Len(seq)) \
             THEN <<seq[index + 1]>> ELSE <<>>"
        );
        assert_eq!(
            defined(Helper::SequenceGetOptional),
            "SeqGetOptional(seq, index) == IF (index >= 0) /\\ (index < Len(seq)) \
             THEN seq[index + 1] ELSE <<>>"
        );
    }

    #[test]
    fn the_first_and_last_items_are_null_when_there_is_none() {
        assert_eq!(
            defined(Helper::SequenceFirst),
            "SeqFirst(seq) == IF Len(seq) = 0 THEN <<>> ELSE <<Head(seq)>>"
        );
        assert_eq!(
            defined(Helper::SequenceFirstOptional),
            "SeqFirstOptional(seq) == IF Len(seq) = 0 THEN <<>> ELSE Head(seq)"
        );
        assert_eq!(
            defined(Helper::SequenceLast),
            "SeqLast(seq) == IF Len(seq) = 0 THEN <<>> ELSE <<seq[Len(seq)]>>"
        );
        assert_eq!(
            defined(Helper::SequenceLastOptional),
            "SeqLastOptional(seq) == IF Len(seq) = 0 THEN <<>> ELSE seq[Len(seq)]"
        );
    }

    #[test]
    fn taking_an_item_from_an_empty_sequence_leaves_it_empty() {
        assert_eq!(
            defined(Helper::SequenceShift),
            "SeqShift(seq) == IF Len(seq) = 0 THEN seq ELSE Tail(seq)"
        );
        assert_eq!(
            defined(Helper::SequencePop),
            "SeqPop(seq) == IF Len(seq) = 0 THEN seq ELSE SubSeq(seq, 1, Len(seq) - 1)"
        );
    }

    #[test]
    fn a_sequence_includes_an_item_at_some_position() {
        assert_eq!(
            defined(Helper::SequenceIncludes),
            "SeqIncludes(seq, item) == \\E index \\in DOMAIN seq : seq[index] = item"
        );
        assert_eq!(
            defined(Helper::SequenceItems),
            "SeqItems(seq) == {seq[index] : index \\in DOMAIN seq}"
        );
    }

    #[test]
    fn a_text_ranks_by_its_place_among_the_texts_in_code_point_order() {
        let texts = ["a".to_owned(), "b".to_owned()];
        assert_eq!(
            Helper::TextRank.definition(&module(), &texts),
            "TextRank(text) == CHOOSE index \\in 1..2 : <<\"a\", \"b\">>[index] = text"
        );
    }

    #[test]
    fn a_parameter_steps_aside_for_a_name_the_module_has_taken() {
        let mut names = module();
        assert_eq!(names.claim("seq"), "seq");
        assert_eq!(
            Helper::SequenceShift.definition(&names, &[]),
            "SeqShift(seq_2) == IF Len(seq_2) = 0 THEN seq_2 ELSE Tail(seq_2)"
        );
    }

    #[test]
    fn a_helper_that_uses_another_names_it() {
        assert_eq!(Helper::Remainder.needs(), Some(Helper::Fault));
        assert_eq!(Helper::SequencePop.needs(), None);
    }

    #[test]
    fn every_helper_is_listed_once_in_the_order_it_is_written() {
        let mut sorted = EVERY_HELPER.to_vec();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted, EVERY_HELPER.to_vec());
    }
}
