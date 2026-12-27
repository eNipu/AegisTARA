use gpui::{Context, Div, ParentElement as _, Styled as _, div};
use gpui_component::{ActiveTheme as _, button::Button, checkbox::Checkbox};

use super::app_settings::{AppSettingsEvent, AppSettingsView, col, muted, row};
use super::widgets::said;

type EditorPreferenceSetter = fn(&mut AppSettingsView, Option<bool>, &mut Context<AppSettingsView>);

impl AppSettingsView {
    /// Sets the mode for new Markdown drafts. `None` resets it.
    pub fn set_editor_source_default(&mut self, value: Option<bool>, cx: &mut Context<Self>) {
        if self.save_preference(|s| s.editor_source_default = value, cx) {
            self.emit_editor_preferences(cx);
        }
    }

    /// Sets saving after applying Markdown. `None` resets it.
    pub fn set_editor_autosave(&mut self, value: Option<bool>, cx: &mut Context<Self>) {
        if self.save_preference(|s| s.editor_autosave = value, cx) {
            self.emit_editor_preferences(cx);
        }
    }

    /// Sets the spelling check preference. `None` resets it.
    pub fn set_editor_spell_check(&mut self, value: Option<bool>, cx: &mut Context<Self>) {
        if self.save_preference(|s| s.editor_spell_check = value, cx) {
            self.emit_editor_preferences(cx);
        }
    }

    fn emit_editor_preferences(&self, cx: &mut Context<Self>) {
        cx.emit(AppSettingsEvent::EditorChanged {
            source_default: self.preferences.editor_source_default,
            autosave: self.preferences.editor_autosave,
            spell_check: self.preferences.editor_spell_check,
        });
    }

    fn editor_row(
        &self,
        id: &'static str,
        value: Option<bool>,
        set: EditorPreferenceSetter,
        cx: &mut Context<Self>,
    ) -> Div {
        let checkbox = Checkbox::new(id)
            .label(self.tr(id))
            .checked(value.unwrap_or_default())
            .on_click(cx.listener(move |s, on: &bool, _, cx| set(s, Some(*on), cx)));
        let reset = Button::new(format!("{id}-reset"))
            .label(self.tr("app-settings-preference-reset"))
            .on_click(cx.listener(move |s, _, _, cx| set(s, None, cx)));
        row(checkbox).child(reset)
    }

    pub(super) fn render_editor(&self, cx: &mut Context<Self>) -> Div {
        col()
            .child(self.editor_row(
                "app-settings-editor-source",
                self.preferences.editor_source_default,
                Self::set_editor_source_default,
                cx,
            ))
            .child(self.editor_row(
                "app-settings-editor-autosave",
                self.preferences.editor_autosave,
                Self::set_editor_autosave,
                cx,
            ))
            .child(muted(cx, self.tr("app-settings-editor-autosave-help")))
            .child(self.editor_row(
                "app-settings-editor-spell-check",
                self.preferences.editor_spell_check,
                Self::set_editor_spell_check,
                cx,
            ))
            .child(muted(cx, self.tr("app-settings-editor-spell-check-help")))
            .children(self.preference_error.as_ref().map(|error| {
                div()
                    .text_color(cx.theme().danger)
                    .child(said(error.clone()))
            }))
    }
}
