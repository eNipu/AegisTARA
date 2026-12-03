use gpui::{Context, Div, ParentElement as _, Styled as _, div};
use gpui_component::{ActiveTheme as _, Disableable as _, checkbox::Checkbox};

use super::app_settings::{AppSettingsEvent, AppSettingsView, col, muted, row};

impl AppSettingsView {
    /// Whether the read-only JSON source controls are enabled.
    #[must_use]
    pub fn developer_source_view(&self) -> bool {
        self.preferences.developer_source_view
    }

    /// Sets the developer source preference. `None` resets it to off.
    pub fn set_developer_source_view(&mut self, value: Option<bool>, cx: &mut Context<Self>) {
        let enabled = value.unwrap_or_default();
        if self.save_preference(|s| s.developer_source_view = enabled, cx) {
            cx.emit(AppSettingsEvent::DeveloperSourceChanged(enabled));
        }
    }

    /// Whether the Problems action is available.
    #[must_use]
    pub fn can_open_problems(&self) -> bool {
        self.source.workbench_open
    }

    /// Requests the Problems dock for the open project.
    pub fn open_problems(&self, cx: &mut Context<Self>) {
        if self.can_open_problems() {
            cx.emit(AppSettingsEvent::OpenProblems);
        }
    }

    pub(super) fn render_ai_providers(&self, cx: &mut Context<Self>) -> Div {
        col().child(muted(cx, self.tr("app-settings-ai-providers-availability")))
    }

    pub(super) fn render_developer(&self, cx: &mut Context<Self>) -> Div {
        let source = Checkbox::new("app-settings-developer-source")
            .label(self.tr("app-settings-developer-source"))
            .checked(self.developer_source_view())
            .on_click(
                cx.listener(|s, on: &bool, _, cx| s.set_developer_source_view(Some(*on), cx)),
            );
        let reset = self.btn("app-settings-preference-reset", cx, |s, _, cx| {
            s.set_developer_source_view(None, cx);
        });
        let problems = self
            .btn("app-settings-developer-problems", cx, |s, _, cx| {
                s.open_problems(cx);
            })
            .disabled(!self.can_open_problems());
        col()
            .child(row(source).child(reset))
            .child(muted(cx, self.tr("app-settings-developer-logs")))
            .child(row(problems))
            .children(
                self.preference_error
                    .as_ref()
                    .map(|error| div().text_color(cx.theme().danger).child(error.clone())),
            )
    }
}
