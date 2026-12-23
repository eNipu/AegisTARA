//! A sentence that is written down before its language is known (L10N-01).
//!
//! The client core explains errors, undo names and notices as a [`Phrase`]:
//! the id of a catalog message and its values. The window turns it into text
//! with its own [`Catalog`]; logs and tests read the English text through
//! [`fmt::Display`]. A phrase is plain data, so it can cross threads, which a
//! catalog cannot.

use std::fmt;

use crate::i18n::{Catalog, Language, shared};

/// Text for the user, in whatever language it is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phrase {
    /// A message of the catalog with its values.
    Message {
        /// The message id in `locales/*/main.ftl`.
        id: &'static str,
        /// The values of its placeholders.
        args: Vec<(&'static str, Phrase)>,
    },
    /// A fixed English sentence, translated under its own id (see
    /// [`fixed_id`]).
    Fixed(&'static str),
    /// A word of the methodology pack, which brings its own translation.
    Label {
        /// The English word.
        en: String,
        /// The Japanese word.
        ja: String,
    },
    /// Text that is the same in every language: a number, a path, a key, or
    /// the words of another program.
    Text(String),
}

impl Phrase {
    /// The catalog message `id`, with no values yet.
    #[must_use]
    pub const fn new(id: &'static str) -> Self {
        Self::Message {
            id,
            args: Vec::new(),
        }
    }

    /// Fills the placeholder `name` with a value that needs no translation.
    #[must_use]
    pub fn with(self, name: &'static str, value: impl ToString) -> Self {
        self.with_phrase(name, Self::Text(value.to_string()))
    }

    /// Fills the placeholder `name` with another phrase.
    #[must_use]
    pub fn with_phrase(mut self, name: &'static str, value: Phrase) -> Self {
        if let Self::Message { args, .. } = &mut self {
            args.push((name, value));
        }
        self
    }

    /// The text in the language of `words`.
    #[must_use]
    pub fn text_in(&self, words: &Catalog) -> String {
        match self {
            Self::Message { id, args } => {
                let values: Vec<(&str, String)> = args
                    .iter()
                    .map(|(name, value)| (*name, value.text_in(words)))
                    .collect();
                let values: Vec<(&str, &str)> = values
                    .iter()
                    .map(|(name, value)| (*name, value.as_str()))
                    .collect();
                words.tr_with(id, &values)
            }
            // A sentence without a translation is still better than its id.
            Self::Fixed(english) => words
                .find(&fixed_id(english))
                .unwrap_or_else(|| (*english).to_owned()),
            Self::Label { en, ja } => match words.language() {
                Language::Ja => ja.clone(),
                Language::En | Language::Pseudo => en.clone(),
            },
            Self::Text(text) => text.clone(),
        }
    }

    /// The text in `language`, for a thread that has no catalog.
    #[must_use]
    pub fn text_for(&self, language: Language) -> String {
        self.text_in(&shared(language))
    }
}

/// The English text, for logs.
impl fmt::Display for Phrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fixed(english) => f.write_str(english),
            _ => f.write_str(&self.text_for(Language::En)),
        }
    }
}

/// A phrase can be the reason inside a [`std::io::Error`].
impl std::error::Error for Phrase {}

/// A fixed English sentence: [`Phrase::Fixed`].
impl From<&'static str> for Phrase {
    fn from(english: &'static str) -> Self {
        Self::Fixed(english)
    }
}

/// The catalog id of a fixed English sentence: `fixed-` and its words, in
/// lower case with single hyphens. The sentence itself stays readable in the
/// code that reports it, also in crates that know no UI language.
///
/// ```
/// use aegis_client::phrase::fixed_id;
///
/// assert_eq!(fixed_id("archive > 16 MiB"), "fixed-archive-16-mib");
/// ```
#[must_use]
pub fn fixed_id(english: &str) -> String {
    word_id("fixed", english)
}

/// A catalog id made of `prefix` and the words of `english`.
pub(crate) fn word_id(prefix: &str, english: &str) -> String {
    let mut id = prefix.to_owned();
    for word in english
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        id.push('-');
        id.push_str(&word.to_ascii_lowercase());
    }
    id
}

/// An error the user may see, explained in the language of the window. Its
/// `Display` text stays English, for logs. The text never holds the name of
/// an element of the project (rule R6).
pub trait Explain {
    /// The sentence, still without a language.
    fn phrase(&self) -> Phrase;

    /// The sentence in the language of `words`.
    fn text_in(&self, words: &Catalog) -> String {
        self.phrase().text_in(words)
    }

    /// The sentence in `language`, for a thread that has no catalog.
    fn text_for(&self, language: Language) -> String {
        self.phrase().text_for(language)
    }
}
