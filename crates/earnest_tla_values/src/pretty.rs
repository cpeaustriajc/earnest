//! TLC's `Values.ppr`: a printed value spread over lines of at most 80 columns.
//!
//! It reformats the printed text, not the value: text TLC's parser can't read back, such as
//! `p_1` or a string holding `\"`, stays unchanged.

/// The width TLC wraps values at.
const WIDTH: i64 = 80;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Constant,
    Set,
    Sequence,
    Record,
    RecordPair,
    Function,
    FunctionPair,
    Subset,
}

struct Node {
    shape: Shape,
    first: usize,
    last: usize,
    children: Vec<Node>,
}

impl Node {
    fn length(&self) -> i64 {
        to_signed(self.last) - to_signed(self.first) + 1
    }
}

fn to_signed(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

/// TLC gives up on text it can't read back, and prints it unchanged.
struct Unreadable;

type Read<T> = Result<T, Unreadable>;

struct Reader {
    characters: Vec<char>,
}

impl Reader {
    fn at(&self, index: usize) -> Read<char> {
        self.characters.get(index).copied().ok_or(Unreadable)
    }

    fn starts_with(&self, index: usize, prefix: &str) -> bool {
        let expected: Vec<char> = prefix.chars().collect();
        let end = index + expected.len();
        self.characters.get(index..end) == Some(expected.as_slice())
    }

    fn skip_whitespace(&self, index: usize) -> Read<usize> {
        let mut position = index;
        while self.at(position)?.is_whitespace() {
            position += 1;
        }
        Ok(position)
    }

    fn value(&self, node: &Node) -> String {
        self.characters[node.first..=node.last].iter().collect()
    }

    fn parse(&self, index: usize) -> Read<Node> {
        let start = self.skip_whitespace(index)?;
        match self.at(start)? {
            '{' => self.list(start, Shape::Set, 1, '}'),
            '<' => self.sequence(start),
            '[' => self.pairs(start, Shape::Record),
            '(' => self.pairs(start, Shape::Function),
            _ if self.starts_with(start, "SUBSET") => self.subset(start),
            _ => self.constant(start),
        }
    }

    fn list(&self, start: usize, shape: Shape, opening: usize, close: char) -> Read<Node> {
        let mut position = self.skip_whitespace(start + opening)?;
        let mut children = Vec::new();
        while self.at(position)? != close {
            let element = self.parse(position)?;
            position = self.skip_whitespace(element.last + 1)?;
            if self.at(position)? == ',' {
                position += 1;
            }
            position = self.skip_whitespace(position)?;
            children.push(element);
        }
        Ok(Node {
            shape,
            first: start,
            last: position,
            children,
        })
    }

    fn sequence(&self, start: usize) -> Read<Node> {
        let mut node = self.list(start, Shape::Sequence, 2, '>')?;
        node.last += 1;
        Ok(node)
    }

    fn pairs(&self, start: usize, shape: Shape) -> Read<Node> {
        let (close, separator) = if shape == Shape::Record {
            (']', ",")
        } else {
            (')', "@@")
        };
        let mut position = self.skip_whitespace(start + 1)?;
        let mut children = Vec::new();
        while self.at(position)? != close {
            let pair = self.pair(position, shape)?;
            position = self.skip_whitespace(pair.last + 1)?;
            if self.starts_with(position, separator) {
                position += separator.chars().count();
            }
            position = self.skip_whitespace(position)?;
            children.push(pair);
        }
        Ok(Node {
            shape,
            first: start,
            last: position,
            children,
        })
    }

    fn pair(&self, start: usize, shape: Shape) -> Read<Node> {
        let (divider, pair_shape) = if shape == Shape::Record {
            ("|->", Shape::RecordPair)
        } else {
            (":>", Shape::FunctionPair)
        };
        let argument = self.parse(start)?;
        let mut position = self.skip_whitespace(argument.last + 1)?;
        if !self.starts_with(position, divider) {
            return Err(Unreadable);
        }
        position = self.skip_whitespace(position + divider.chars().count())?;
        let value = self.parse(position)?;
        Ok(Node {
            shape: pair_shape,
            first: start,
            last: value.last,
            children: vec![argument, value],
        })
    }

    fn subset(&self, start: usize) -> Read<Node> {
        let position = self.skip_whitespace(start + "SUBSET".len())?;
        let element = self.parse(position)?;
        Ok(Node {
            shape: Shape::Subset,
            first: start,
            last: element.last,
            children: vec![element],
        })
    }

    fn constant_node(first: usize, last: usize) -> Node {
        Node {
            shape: Shape::Constant,
            first,
            last,
            children: Vec::new(),
        }
    }

    fn constant(&self, start: usize) -> Read<Node> {
        let mut last = start;
        let first_character = self.at(start)?;
        if first_character == '"' {
            last += 1;
            while self.at(last)? != '"' {
                last += 1;
            }
            return Ok(Self::constant_node(start, last));
        }
        let interval = if first_character.is_ascii_digit() {
            self.interval(start)
        } else {
            None
        };
        if let Some(end) = interval {
            return Ok(Self::constant_node(start, end));
        }
        if first_character == '-' {
            last += 1;
            while self.at(last)?.is_ascii_digit() {
                last += 1;
                if last == self.characters.len() {
                    break;
                }
            }
            return Ok(Self::constant_node(start, last - 1));
        }
        if first_character.is_alphanumeric() {
            while self.at(last)?.is_alphanumeric() {
                last += 1;
                if last == self.characters.len() {
                    break;
                }
            }
            return Ok(Self::constant_node(start, last - 1));
        }
        Err(Unreadable)
    }

    fn interval(&self, start: usize) -> Option<usize> {
        let mut last = start;
        while self.characters.get(last).is_some_and(char::is_ascii_digit) {
            last += 1;
        }
        if !self.starts_with(last, "..") {
            return None;
        }
        last += 2;
        if !self.characters.get(last)?.is_ascii_digit() {
            return None;
        }
        while self.characters.get(last)?.is_ascii_digit() {
            last += 1;
            if last == self.characters.len() {
                break;
            }
        }
        Some(last - 1)
    }
}

/// The marks TLC writes around and between the parts of a value it spreads over lines.
struct Marks {
    open: &'static str,
    close: &'static str,
    pad: &'static str,
    separator: &'static str,
    divider: &'static str,
    divider_pad: &'static str,
}

const SET_MARKS: Marks = Marks {
    open: "{ ",
    close: " }",
    pad: "  ",
    separator: ",",
    divider: "",
    divider_pad: "",
};

const SEQUENCE_MARKS: Marks = Marks {
    open: "<< ",
    close: " >>",
    pad: "   ",
    separator: ",",
    divider: "",
    divider_pad: "",
};

const SUBSET_MARKS: Marks = Marks {
    open: "SUBSET ",
    close: " ",
    pad: " ",
    separator: ",",
    divider: "",
    divider_pad: "",
};

const FUNCTION_MARKS: Marks = Marks {
    open: "( ",
    close: " )",
    pad: "  ",
    separator: " @@",
    divider: " :>",
    divider_pad: "    ",
};

const RECORD_MARKS: Marks = Marks {
    open: "[ ",
    close: " ]",
    pad: "  ",
    separator: ",",
    divider: " |->",
    divider_pad: "    ",
};

fn width_of(text: &str) -> i64 {
    to_signed(text.chars().count())
}

/// Whether a pair is the last of its record or function, which ends it without a separator.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Followed,
    Last,
}

struct Formatter<'reader> {
    reader: &'reader Reader,
}

impl Formatter<'_> {
    fn format(&self, node: &Node, column_width: i64, trailer_width: i64, left_pad: &str) -> String {
        if node.length() <= column_width - trailer_width {
            return self.reader.value(node);
        }
        match node.shape {
            Shape::Set => self.simple(node, column_width, trailer_width, left_pad, &SET_MARKS),
            Shape::Sequence => {
                self.simple(node, column_width, trailer_width, left_pad, &SEQUENCE_MARKS)
            }
            Shape::Subset => {
                self.simple(node, column_width, trailer_width, left_pad, &SUBSET_MARKS)
            }
            Shape::Function => {
                self.paired(node, column_width, trailer_width, left_pad, &FUNCTION_MARKS)
            }
            Shape::Record => {
                self.paired(node, column_width, trailer_width, left_pad, &RECORD_MARKS)
            }
            Shape::Constant | Shape::RecordPair | Shape::FunctionPair => self.reader.value(node),
        }
    }

    fn simple(
        &self,
        node: &Node,
        column_width: i64,
        trailer_width: i64,
        left_pad: &str,
        marks: &Marks,
    ) -> String {
        let inner_width = column_width - width_of(marks.open).max(width_of(marks.pad));
        let inner_trailer = trailer_width + width_of(marks.close);
        let inner_pad = format!("{left_pad}{}", marks.pad);
        let mut output = String::from(marks.open);
        let count = node.children.len();
        for (i, child) in node.children.iter().enumerate() {
            if i + 1 < count {
                let separator_width = width_of(marks.separator);
                output.push_str(&self.format(child, inner_width, separator_width, &inner_pad));
                output.push_str(marks.separator);
                output.push('\n');
                output.push_str(&inner_pad);
            } else {
                output.push_str(&self.format(child, inner_width, inner_trailer, &inner_pad));
            }
        }
        output.push_str(marks.close);
        output
    }

    fn paired(
        &self,
        node: &Node,
        column_width: i64,
        trailer_width: i64,
        left_pad: &str,
        marks: &Marks,
    ) -> String {
        let inner_width = column_width - width_of(marks.open).max(width_of(marks.pad));
        let inner_trailer = trailer_width + width_of(marks.close);
        let inner_pad = format!("{left_pad}{}", marks.pad);
        let mut output = String::from(marks.open);
        let count = node.children.len();
        for (i, pair) in node.children.iter().enumerate() {
            let place = if i + 1 == count {
                Place::Last
            } else {
                Place::Followed
            };
            output.push_str(&self.pair(pair, inner_width, inner_trailer, &inner_pad, marks, place));
        }
        output.push_str(marks.close);
        output
    }

    fn pair(
        &self,
        pair: &Node,
        column_width: i64,
        trailer_width: i64,
        left_pad: &str,
        marks: &Marks,
        place: Place,
    ) -> String {
        let last = place == Place::Last;
        let [argument, value] = pair.children.as_slice() else {
            return self.reader.value(pair);
        };
        let divider_width = width_of(marks.divider);
        let separator_width = width_of(marks.separator);
        let (ending, value_trailer) = if last {
            (String::new(), trailer_width)
        } else {
            (format!("{}\n{left_pad}", marks.separator), separator_width)
        };
        let room = if last {
            column_width - trailer_width
        } else {
            column_width - separator_width
        };
        let argument_text = self.reader.value(argument);
        if argument.length() + divider_width + 1 + value.length() <= room {
            let value_text = self.reader.value(value);
            return format!("{argument_text}{} {value_text}{ending}", marks.divider);
        }
        let value_pad = format!("{left_pad}{}", marks.divider_pad);
        let value_width = column_width - width_of(marks.divider_pad);
        let value_text = self.format(value, value_width, value_trailer, &value_pad);
        let argument_part = if argument.length() + divider_width <= column_width {
            argument_text
        } else {
            self.format(
                argument,
                column_width,
                trailer_width + divider_width,
                left_pad,
            )
        };
        format!(
            "{argument_part}{}\n{value_pad}{value_text}{ending}",
            marks.divider
        )
    }
}

/// A value's printed text laid out as TLC lays it out in `PrintT` and its messages: unchanged
/// when it fits in 80 columns, else one element of a set, tuple, record or function per line.
#[must_use]
pub fn pretty(text: &str) -> String {
    let reader = Reader {
        characters: text.chars().collect(),
    };
    if reader.characters.is_empty() {
        return text.to_owned();
    }
    let Ok(tree) = reader.parse(0) else {
        return text.to_owned();
    };
    if tree.last + 1 < reader.characters.len() {
        return text.to_owned();
    }
    let formatter = Formatter { reader: &reader };
    formatter.format(&tree, WIDTH, 0, "")
}
