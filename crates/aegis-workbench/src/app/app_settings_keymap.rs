//! Editing next-launch shortcuts independently of the running bindings.

use std::collections::BTreeMap;

use aegis_client::command_table::{Keymap, KeymapError, command, commands, shortcut_label};
use aegis_client::settings::Settings;
use gpui::{App, Context, Div, ParentElement as _, SharedString, Styled as _, Window, div};
use gpui_component::ActiveTheme as _;
use gpui_component::button::Button;
use gpui_component::input::Input;

use super::app_settings::{AppSettingsView, col, field, muted, row, set_input};
use super::commands::launch_keymap;
use super::widgets::said;

const MAC: bool = cfg!(target_os = "macos");

fn platform_map(settings: &mut Settings) -> &mut BTreeMap<String, String> {
    if MAC {
        &mut settings.mac_keymap
    } else {
        &mut settings.other_keymap
    }
}

fn save_chord(settings: &mut Settings, id: &str, value: &str) -> Result<(), KeymapError> {
    let overrides = platform_map(settings);
    let mut candidate = overrides.clone();
    candidate.insert(id.to_owned(), value.to_owned());
    let keys = Keymap::resolve(&candidate, MAC)?;
    if let Some(chord) = keys.keys_for(id) {
        candidate.insert(id.to_owned(), chord.to_owned());
    }
    *overrides = candidate;
    Ok(())
}

impl AppSettingsView {
    fn keymap_overrides(&self) -> &BTreeMap<String, String> {
        if MAC {
            &self.preferences.mac_keymap
        } else {
            &self.preferences.other_keymap
        }
    }

    /// The validated next-launch map, or built-ins when its saved overrides are invalid.
    #[must_use]
    pub fn next_keymap(&self) -> Keymap {
        Keymap::resolve(self.keymap_overrides(), MAC).unwrap_or_else(|_| Keymap::defaults(MAC))
    }

    fn keymap_message(&self, error: KeymapError) -> SharedString {
        match error {
            KeymapError::Collision(first, second) => self
                .catalog
                .tr_with(
                    "app-settings-keymap-conflict",
                    &[("first", first), ("second", second)],
                )
                .into(),
            KeymapError::InvalidChord(_) => self.tr(if MAC {
                "app-settings-keymap-format-mac"
            } else {
                "app-settings-keymap-format-other"
            }),
            _ => self.tr("app-settings-keymap-invalid"),
        }
    }

    /// Selects the command whose shortcut the shared editor will edit.
    pub fn edit_shortcut(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.reload_preferences(cx);
        if id == "app-settings" || command(id).is_none_or(|spec| spec.keys.is_none()) {
            return;
        }
        let keys = self.next_keymap();
        self.set_shortcut_text(keys.keys_for(id).unwrap_or_default(), window, cx);
        self.keymap_selection = Some(id);
        self.keymap_error = None;
        cx.notify();
    }

    /// Sets the text in the shared shortcut editor.
    pub fn set_shortcut_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        set_input(&self.keymap_input, text, window, cx);
    }

    /// Validates and saves the shared editor's value for the selected command.
    pub fn save_shortcut(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.keymap_selection else {
            return;
        };
        self.reload_preferences(cx);
        let value = self.keymap_input.read(cx).value().to_string();
        let mut candidate = self.preferences.clone();
        let mut result = save_chord(&mut candidate, id, &value);
        if result.is_ok() {
            self.save_preference(|settings| result = save_chord(settings, id, &value), cx);
        }
        self.keymap_error = result.err().map(|error| self.keymap_message(error));
        cx.notify();
    }

    /// Removes one override, even when other entries still need repair.
    pub fn reset_shortcut(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.save_preference(
            |settings| {
                platform_map(settings).remove(id);
            },
            cx,
        ) {
            self.keymap_error = None;
            self.keymap_selection = None;
        }
    }

    fn reset_shortcuts(&mut self, cx: &mut Context<Self>) {
        if self.save_preference(|settings| platform_map(settings).clear(), cx) {
            self.keymap_error = None;
            self.keymap_selection = None;
        }
    }

    /// Localized feedback for the latest edit.
    #[must_use]
    pub fn shortcut_error(&self) -> Option<&str> {
        self.keymap_error.as_deref()
    }

    fn shortcut_line(&self, id: &str, cx: &App) -> String {
        let current = launch_keymap(cx)
            .keys_for(id)
            .map(|keys| shortcut_label(keys, MAC));
        current.unwrap_or_else(|| self.catalog.tr("app-settings-keymap-unassigned"))
    }

    pub(super) fn render_keymap(&self, cx: &mut Context<Self>) -> Div {
        let saved = Keymap::resolve(self.keymap_overrides(), MAC);
        let invalid = saved.as_ref().err().map(|&error| {
            div()
                .text_color(cx.theme().danger)
                .child(said(self.tr("app-settings-keymap-invalid")))
                .children(
                    matches!(error, KeymapError::Collision(..))
                        .then(|| div().child(said(self.keymap_message(error)))),
                )
        });
        let unknown = self
            .keymap_overrides()
            .keys()
            .find(|id| command(id).is_none())
            .cloned();
        let remove_unknown = unknown.map(|id| {
            Button::new("app-settings-keymap-remove-unknown")
                .label(self.tr("app-settings-keymap-remove-unknown"))
                .on_click(cx.listener(move |s, _, _, cx| s.reset_shortcut(&id, cx)))
        });
        let reset_all = self.btn("app-settings-keymap-reset-all", cx, |s, _, cx| {
            s.reset_shortcuts(cx)
        });
        col()
            .child(muted(cx, self.tr("app-settings-keymap-restart")))
            .children(invalid)
            .children(remove_unknown)
            .child(reset_all)
            .children(
                self.preference_error
                    .as_ref()
                    .filter(|_| self.keymap_selection.is_none())
                    .map(|error| {
                        div()
                            .text_color(cx.theme().danger)
                            .child(said(error.clone()))
                    }),
            )
            .children(commands().iter().enumerate().filter_map(|(index, spec)| {
                let id = spec.id;
                let overridden = self.keymap_overrides().contains_key(id);
                if spec.keys.is_none() && !overridden {
                    return None;
                }
                let context = match spec.context {
                    Some("Explorer") => "app-settings-keymap-explorer",
                    Some("Grid") => "app-settings-keymap-grid",
                    _ => "app-settings-keymap-global",
                };
                let current = self.shortcut_line(id, cx);
                let next = saved
                    .as_ref()
                    .ok()
                    .and_then(|map| map.keys_for(id))
                    .map(|keys| shortcut_label(keys, MAC));
                let next = next.filter(|keys| *keys != current).map(|keys| {
                    self.catalog
                        .tr_with("app-settings-keymap-next", &[("keys", &keys)])
                });
                let edit = (id != "app-settings" && spec.keys.is_some()).then(|| {
                    Button::new(("keymap-edit", index))
                        .label(self.tr("app-settings-keymap-edit"))
                        .on_click(
                            cx.listener(move |s, _, window, cx| s.edit_shortcut(id, window, cx)),
                        )
                });
                let reset = overridden.then(|| {
                    Button::new(("keymap-reset", index))
                        .label(self.tr("app-settings-keymap-reset"))
                        .on_click(cx.listener(move |s, _, _, cx| s.reset_shortcut(id, cx)))
                });
                let line = row(div().flex_1().child(said(self.tr(&spec.label_id()))))
                    .child(muted(cx, self.tr(context)))
                    .child(said(current))
                    .children(next)
                    .children(edit)
                    .children(reset);
                let editor = (self.keymap_selection == Some(id)).then(|| {
                    let save = self.btn("app-settings-keymap-save", cx, |s, _, cx| {
                        s.save_shortcut(cx)
                    });
                    col()
                        .child(field(
                            self.tr("app-settings-keymap-chord"),
                            Input::new(&self.keymap_input),
                        ))
                        .child(save)
                        .children(
                            self.keymap_error
                                .as_ref()
                                .or(self.preference_error.as_ref())
                                .map(|error| {
                                    div()
                                        .text_color(cx.theme().danger)
                                        .child(said(error.clone()))
                                }),
                        )
                });
                Some(col().child(line).children(editor))
            }))
    }
}
