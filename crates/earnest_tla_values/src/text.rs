use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

/// A string with its place in an [`InternTable`].
///
/// TLC orders strings, model values and record fields by the order they were first interned in,
/// not alphabetically, so two texts compare by that place. Texts from different tables must not
/// be compared.
#[derive(Clone)]
pub struct Text {
    content: Rc<str>,
    token: u32,
}

impl Text {
    /// The characters of the text.
    #[must_use]
    pub fn content(&self) -> &str {
        &self.content
    }

    /// The place of the text in its table: the number of texts interned before it.
    #[must_use]
    pub fn token(&self) -> u32 {
        self.token
    }
}

impl PartialEq for Text {
    fn eq(&self, other: &Self) -> bool {
        self.token == other.token
    }
}

impl Eq for Text {}

impl PartialOrd for Text {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Text {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.token.cmp(&other.token)
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:?}#{}", self.content, self.token)
    }
}

impl fmt::Display for Text {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.content)
    }
}

/// Gives each distinct string one [`Text`], numbered in the order strings are first seen, as
/// TLC's `UniqueString` table does.
///
/// To order strings as TLC does, intern them in the order TLC first meets them: the names and
/// string literals of the modules as SANY reads them, then the values TLC makes while it runs.
#[derive(Clone, Debug, Default)]
pub struct InternTable {
    texts: Rc<HashMap<Rc<str>, Text>>,
}

impl InternTable {
    /// An empty table.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The text for `content`: the one already in the table, or a new one placed after every
    /// other.
    ///
    /// # Panics
    ///
    /// Panics if the table already holds more than `u32::MAX` texts.
    pub fn intern(&mut self, content: &str) -> Text {
        if let Some(text) = self.texts.get(content) {
            return text.clone();
        }
        let token = u32::try_from(self.texts.len()).expect("too many texts in one table");
        let shared: Rc<str> = Rc::from(content);
        let text = Text {
            content: Rc::clone(&shared),
            token,
        };
        Rc::make_mut(&mut self.texts).insert(shared, text.clone());
        text
    }

    /// The number of texts in the table.
    #[must_use]
    pub fn len(&self) -> usize {
        self.texts.len()
    }

    /// Whether the table holds no text.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }
}
