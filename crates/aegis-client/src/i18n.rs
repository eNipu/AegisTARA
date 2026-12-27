//! Translation for text that the client core builds itself: pages, errors
//! and reports (L10N-01), and for the workbench window: one Fluent catalog
//! per language, bundled in the binary.
//!
//! Catalogs live in `locales/{en,ja,pseudo}/main.ftl`. The pseudo-locale
//! transforms the English source so clipped or hard-coded text shows up in
//! screenshots (L10N-03); it is not shipped to users.
//!
//! A [`Catalog`] is created on demand and is not `Send`, because it is only
//! used while a report or a page is being built (on the blocking pool, or on
//! the session thread). [`Language`] is the cheap, `Copy` choice that the
//! view model and settings carry.

use std::cell::{OnceCell, RefCell};
use std::fmt;
use std::rc::Rc;

use aegis_model::{ElementNamesDef, Methodology};

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use unic_langid::LanguageIdentifier;

const EN: &str = include_str!("../locales/en/main.ftl");
const JA: &str = include_str!("../locales/ja/main.ftl");
const PSEUDO: &str = include_str!("../locales/pseudo/main.ftl");

/// The languages a report or the UI can be written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Language {
    /// English.
    #[default]
    En,
    /// Japanese.
    Ja,
    /// The pseudo-locale, for testing clipping (not shipped to users).
    Pseudo,
}

impl Language {
    /// The language tag used for the Fluent bundle and the PDF metadata.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::Ja => "ja",
            Language::Pseudo => "en",
        }
    }

    /// The name in its own language, for the setting UI.
    #[must_use]
    pub fn display_name(self) -> &'static str {
        match self {
            Language::En => "English",
            Language::Ja => "日本語",
            Language::Pseudo => "Pseudo",
        }
    }

    /// Every language a shipped app offers (the pseudo-locale is hidden
    /// behind it only for tests).
    #[must_use]
    pub fn all() -> [Language; 3] {
        [Language::En, Language::Ja, Language::Pseudo]
    }

    /// The language from a code like `"en"`, `"ja"` or `"pseudo"`.
    #[must_use]
    pub fn from_code(code: &str) -> Language {
        match code {
            "ja" => Language::Ja,
            "pseudo" => Language::Pseudo,
            _ => Language::En,
        }
    }

    /// The language the OS reports, or English. `AEGIS_LANGUAGE` overrides it
    /// for tests and air-gapped deployments.
    #[must_use]
    pub fn from_os() -> Language {
        if let Some(v) = std::env::var_os("AEGIS_LANGUAGE")
            && let Some(s) = v.to_str()
        {
            return Language::from_code(s);
        }
        let hint = [
            std::env::var("LC_ALL").ok(),
            std::env::var("LC_MESSAGES").ok(),
            std::env::var("LANG").ok(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        if hint.to_lowercase().contains("ja") {
            Language::Ja
        } else {
            Language::En
        }
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// Drops the invisible Unicode bidi-control characters that Fluent inserts
/// around interpolated values (U+2068/U+2069 and friends).
fn strip_bidi_controls(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !matches!(
                *c,
                '\u{200E}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
            )
        })
        .collect()
}

/// The words that differ between methodologies, for use in sentences: what
/// one calls a "damage scenario" is a "harm" in another. Every message can
/// use them as `$pack-…` values; `$Pack-…` starts with a capital letter.
struct Terms {
    /// "damage", without the word "scenario".
    damage: String,
    damage_scenario: String,
    damage_scenarios: String,
    feasibility: String,
    goal: String,
    goals: String,
}

impl Terms {
    fn standard(language: Language) -> Self {
        let words = match language {
            Language::Ja => [
                "損害",
                "ダメージシナリオ",
                "ダメージシナリオ",
                "実現可能性",
                "目標",
                "目標",
            ],
            Language::En | Language::Pseudo => [
                "damage",
                "damage scenario",
                "damage scenarios",
                "feasibility",
                "goal",
                "goals",
            ],
        };
        let [
            damage,
            damage_scenario,
            damage_scenarios,
            feasibility,
            goal,
            goals,
        ] = words.map(str::to_owned);
        Self {
            damage,
            damage_scenario,
            damage_scenarios,
            feasibility,
            goal,
            goals,
        }
    }

    /// The standard words, except where the methodology has its own.
    fn of(m: &Methodology, language: Language) -> Self {
        let mut out = Self::standard(language);
        let (own, default) = (m.element_names_for_lang("en"), ElementNamesDef::default());
        let shown = m.element_names_for_lang(language.code());
        if own.damage_scenario != default.damage_scenario {
            out.damage = lower(&shown.damage_scenario.singular);
            out.damage_scenario = out.damage.clone();
            out.damage_scenarios = lower(&shown.damage_scenario.plural);
        }
        if own.feasibility != default.feasibility {
            out.feasibility = lower(&shown.feasibility);
        }
        if own.cybersecurity_goal != default.cybersecurity_goal {
            out.goal = lower(&shown.cybersecurity_goal.singular);
            out.goals = lower(&shown.cybersecurity_goal.plural);
        }
        out
    }

    /// The words by the name messages use, in the order `FluentArgs` keeps.
    fn named(self) -> Vec<(&'static str, String)> {
        let upper = |word: &str| first(word, str::to_uppercase);
        vec![
            ("Pack-damage", upper(&self.damage)),
            ("Pack-damage-scenario", upper(&self.damage_scenario)),
            ("Pack-damage-scenarios", upper(&self.damage_scenarios)),
            ("Pack-feasibility", upper(&self.feasibility)),
            ("Pack-goal", upper(&self.goal)),
            ("Pack-goals", upper(&self.goals)),
            ("pack-damage", self.damage),
            ("pack-damage-scenario", self.damage_scenario),
            ("pack-damage-scenarios", self.damage_scenarios),
            ("pack-feasibility", self.feasibility),
            ("pack-goal", self.goal),
            ("pack-goals", self.goals),
        ]
    }
}

/// `word` with its first letter changed by `case`.
pub(crate) fn first(word: &str, case: fn(&str) -> String) -> String {
    let at = word.chars().next().map_or(0, char::len_utf8);
    let (head, tail) = word.split_at(at);
    case(head) + tail
}

fn lower(word: &str) -> String {
    first(word, str::to_lowercase)
}

/// A loaded Fluent catalog for one language.
pub struct Catalog {
    language: Language,
    bundle: FluentBundle<FluentResource>,
    terms: RefCell<Vec<(&'static str, String)>>,
}

impl Catalog {
    /// Loads the bundled catalog for `language`.
    #[must_use]
    pub fn load(language: Language) -> Catalog {
        let text = match language {
            Language::En => EN,
            Language::Ja => JA,
            Language::Pseudo => PSEUDO,
        };
        let lang: LanguageIdentifier = language
            .code()
            .parse()
            .unwrap_or_else(|_| "en".parse().expect("the fallback language tag parses"));
        let mut bundle = FluentBundle::new(vec![lang]);
        let resource =
            FluentResource::try_new(text.to_owned()).expect("the bundled Fluent catalog parses");
        bundle
            .add_resource(resource)
            .expect("the bundled Fluent catalog loads");
        Catalog {
            language,
            bundle,
            terms: RefCell::new(Terms::standard(language).named()),
        }
    }

    /// Uses the words of `m` in every message from now on. Call it when a
    /// project is opened: the texts then match the names in its tables.
    pub fn speak(&self, m: &Methodology) {
        self.terms.replace(Terms::of(m, self.language).named());
    }

    /// The language this catalog was loaded for.
    #[must_use]
    pub const fn language(&self) -> Language {
        self.language
    }

    /// Looks up a message with no arguments. Missing keys return the key in
    /// brackets, so a gap is visible instead of a silent empty string.
    #[must_use]
    pub fn tr(&self, id: &str) -> String {
        self.tr_with(id, &[])
    }

    /// Looks up a message and fills its placeholders. Each argument is a
    /// `(name, value)` pair; values are strings (numbers are formatted by
    /// the caller so a locale can choose its own separators).
    ///
    /// Fluent wraps interpolated values in Unicode bidi-isolation marks
    /// (U+2068/U+2069); they are stripped here so reports, captions and file
    /// names match what the reader sees (they are invisible but would break
    /// byte-for-byte comparisons).
    #[must_use]
    pub fn tr_with(&self, id: &str, args: &[(&str, &str)]) -> String {
        self.format(id, args).unwrap_or_else(|| format!("[{id}]"))
    }

    /// The message `id` with no arguments, if the catalog has it.
    pub(crate) fn find(&self, id: &str) -> Option<String> {
        self.format(id, &[])
    }

    fn format(&self, id: &str, args: &[(&str, &str)]) -> Option<String> {
        let pattern = self.bundle.get_message(id)?.value()?;
        let terms = self.terms.borrow();
        let mut fluent_args = FluentArgs::with_capacity(terms.len() + args.len());
        for (name, word) in terms.iter() {
            fluent_args.set(*name, word.as_str());
        }
        for (name, value) in args {
            fluent_args.set(*name, *value);
        }
        let mut errors = Vec::new();
        let value = self
            .bundle
            .format_pattern(pattern, Some(&fluent_args), &mut errors)
            .into_owned();
        let value = strip_bidi_controls(&value);
        (!value.is_empty()).then_some(value)
    }
}

/// The catalog of `language` with the standard words, loaded once per thread.
/// It is shared, so nobody may call [`Catalog::speak`] on it.
pub(crate) fn shared(language: Language) -> Rc<Catalog> {
    thread_local! {
        static LOADED: [OnceCell<Rc<Catalog>>; 3] = const { [const { OnceCell::new() }; 3] };
    }
    LOADED.with(|loaded| {
        Rc::clone(loaded[language as usize].get_or_init(|| Rc::new(Catalog::load(language))))
    })
}

/// The shared English catalog, for callers that have no language to pass.
pub(crate) fn english() -> Rc<Catalog> {
    shared(Language::En)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_loads_and_answers_a_key() {
        for lang in Language::all() {
            let c = Catalog::load(lang);
            let title = c.tr_with("report-title", &[("project", "Brake ECU")]);
            assert!(
                !title.is_empty() && title.contains("Brake ECU"),
                "{lang}: {title}"
            );
        }
    }

    #[test]
    fn a_missing_key_is_visible_not_silent() {
        let c = Catalog::load(Language::En);
        assert_eq!(c.tr("no-such-message"), "[no-such-message]");
    }

    #[test]
    fn messages_use_the_words_of_the_methodology() {
        let cra = Methodology::eu_cra().expect("built-in");
        let iso = Methodology::iso21434_r155().expect("built-in");
        for (language, iso_text, cra_text) in [
            (Language::En, "Deciding damage", "Deciding harm"),
            (Language::Ja, "決定する損害", "決定する被害"),
        ] {
            let c = Catalog::load(language);
            assert_eq!(c.tr("deciding-damage"), iso_text);
            c.speak(&cra);
            assert_eq!(c.tr("deciding-damage"), cra_text);
            c.speak(&iso);
            assert_eq!(c.tr("deciding-damage"), iso_text);
        }
        let c = Catalog::load(Language::En);
        c.speak(&cra);
        assert_eq!(c.tr("feasibility"), "Likelihood");
        assert_eq!(c.tr("goals"), "Security requirements");
    }

    #[test]
    fn the_os_language_falls_back_to_english() {
        assert_eq!(Language::from_code("ja"), Language::Ja);
        assert_eq!(Language::from_code("de"), Language::En);
        assert_eq!(Language::from_code(""), Language::En);
    }
}
