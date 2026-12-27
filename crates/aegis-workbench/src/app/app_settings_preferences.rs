//! App-wide preferences stored independently of the open project.

use std::io;
use std::path::Path;

use aegis_client::i18n::Language;
use aegis_client::phrase::Phrase;
use aegis_client::settings::{Appearance, MAX_SETTINGS_BYTES, Settings};
use gpui::{Context, Div, ParentElement as _, Styled as _, div};
use gpui_component::ActiveTheme as _;
use gpui_component::button::{Button, ButtonVariants as _};

use super::app_settings::{AppSettingsEvent, AppSettingsView, col, field, muted};
use super::widgets::said;

const THEMES: [(&str, Appearance); 3] = [
    ("app-settings-system", Appearance::System),
    ("app-settings-light", Appearance::Light),
    ("app-settings-dark", Appearance::Dark),
];
const DENSITIES: [(&str, bool); 2] = [
    ("app-settings-comfortable", false),
    ("app-settings-compact", true),
];
const FONT_SIZES: [(&str, u16); 4] = [
    ("app-settings-size-14", 14),
    ("app-settings-size-16", 16),
    ("app-settings-size-18", 18),
    ("app-settings-size-20", 20),
];
const LANGUAGES: [(&str, Language); 2] = [
    ("app-settings-english", Language::En),
    ("app-settings-japanese", Language::Ja),
];

type PreferenceSetter<T> = fn(&mut AppSettingsView, Option<T>, &mut Context<AppSettingsView>);

pub(super) fn write_preference(
    path: &Path,
    change: impl FnOnce(&mut Settings),
) -> io::Result<Settings> {
    let mut settings = Settings::load_for_edit(path)?;
    change(&mut settings);
    if serde_json::to_string_pretty(&settings)?.len() as u64 > MAX_SETTINGS_BYTES {
        return Err(io::Error::other(Phrase::Fixed(
            "settings exceed the size limit",
        )));
    }
    settings.save(path)?;
    Ok(settings)
}

impl AppSettingsView {
    pub(super) fn preferences(&self) -> &Settings {
        &self.preferences
    }

    pub(super) fn reload_preferences(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.settings_path.as_deref()
            && let Ok(settings) = Settings::load_for_edit(path)
            && settings != self.preferences
        {
            self.preferences = settings;
            cx.notify();
        }
    }

    pub(super) fn save_preference(
        &mut self,
        change: impl FnOnce(&mut Settings),
        cx: &mut Context<Self>,
    ) -> bool {
        let error = match self.settings_path.as_deref() {
            Some(path) => match write_preference(path, change) {
                Ok(settings) => {
                    self.preferences = settings;
                    self.preference_error = None;
                    cx.notify();
                    return true;
                }
                Err(_) => "app-settings-preference-save-error",
            },
            None => "app-settings-preference-unavailable",
        };
        self.preference_error = Some(self.tr(error));
        cx.notify();
        false
    }

    /// Sets the theme immediately on success. `None` follows the OS.
    pub fn set_theme(&mut self, theme: Option<Appearance>, cx: &mut Context<Self>) {
        if self.save_preference(
            |s| s.appearance = theme.map_or("", Appearance::code).to_owned(),
            cx,
        ) {
            cx.emit(AppSettingsEvent::AppearanceChanged(
                self.preferences().appearance(),
            ));
        }
    }

    /// Sets table density for the next launch. `None` resets it.
    pub fn set_density(&mut self, compact: Option<bool>, cx: &mut Context<Self>) {
        self.save_preference(|s| s.compact_density = compact, cx);
    }

    /// Sets font size for the next launch. `None` resets it.
    pub fn set_font_size(&mut self, size: Option<u16>, cx: &mut Context<Self>) {
        self.save_preference(|s| s.font_size = size, cx);
    }

    /// Sets the interface language for the next launch. `None` follows the OS.
    pub fn set_ui_language(&mut self, language: Option<Language>, cx: &mut Context<Self>) {
        self.save_preference(
            |s| {
                s.language = match language {
                    Some(Language::Pseudo) => "pseudo",
                    Some(language) => language.code(),
                    None => "",
                }
                .to_owned();
            },
            cx,
        );
    }

    fn preference_row<T: Copy + PartialEq + 'static>(
        &self,
        label: &'static str,
        value: Option<T>,
        options: &[(&'static str, T)],
        set: PreferenceSetter<T>,
        cx: &mut Context<Self>,
    ) -> Div {
        let choices = options.iter().map(|&(id, choice)| {
            let button = Button::new(id)
                .label(self.tr(id))
                .on_click(cx.listener(move |s, _, _, cx| set(s, Some(choice), cx)));
            if value == Some(choice) {
                button.primary()
            } else {
                button
            }
        });
        let reset = Button::new(label)
            .label(self.tr("app-settings-preference-reset"))
            .on_click(cx.listener(move |s, _, _, cx| set(s, None, cx)));
        field(
            self.tr(label),
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(choices)
                .child(reset),
        )
    }

    fn preference_status(&self, cx: &Context<Self>) -> Div {
        col()
            .child(muted(cx, self.tr("app-settings-preference-restart")))
            .children(self.preference_error.as_ref().map(|error| {
                div()
                    .text_color(cx.theme().danger)
                    .child(said(error.clone()))
            }))
    }

    pub(super) fn render_appearance(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.preferences();
        col()
            .child(self.preference_row(
                "app-settings-theme",
                Some(settings.appearance()),
                &THEMES,
                Self::set_theme,
                cx,
            ))
            .child(self.preference_row(
                "app-settings-density",
                Some(settings.compact_density()),
                &DENSITIES,
                Self::set_density,
                cx,
            ))
            .child(self.preference_row(
                "app-settings-font-size",
                Some(settings.font_size()),
                &FONT_SIZES,
                Self::set_font_size,
                cx,
            ))
            .child(self.preference_status(cx))
    }

    pub(super) fn render_language(&self, cx: &mut Context<Self>) -> Div {
        let stored = self.preferences().language.trim();
        let language = (!stored.is_empty()).then(|| Language::from_code(stored));
        let current = match language {
            None => Some("app-settings-system"),
            Some(Language::Pseudo) => Some("app-settings-pseudo"),
            _ => None,
        };
        col()
            .children(current.map(|id| muted(cx, self.tr(id))))
            .child(self.preference_row(
                "app-settings-ui-language",
                language,
                &LANGUAGES,
                Self::set_ui_language,
                cx,
            ))
            .child(self.preference_status(cx))
    }
}
