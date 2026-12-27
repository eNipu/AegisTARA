//! The Updates category of the App settings window (job 233): the release
//! running, the update address, Check for updates, Download update and
//! Show in folder. Every rule is in `aegis_client::update_panel`; the check
//! runs only when the user asks, and the saved installer is never run.

use gpui::{App, Context, Div, ParentElement as _, Styled as _, Window, div};
use gpui_component::button::Button;
use gpui_component::input::Input;
use gpui_component::{ActiveTheme as _, Disableable as _};

use super::app_settings::{AppSettingsView, col, field, muted, row, set_input};
use super::widgets::said;

impl AppSettingsView {
    /// The lines of the Updates category.
    #[must_use]
    pub fn update_lines(&self, cx: &App) -> Vec<String> {
        self.updates.read(cx).panel().lines(&self.catalog)
    }

    /// Why the last address was not saved, if it was not.
    #[must_use]
    pub fn update_error(&self) -> Option<&str> {
        self.update_error.as_deref()
    }

    /// Puts `text` in the update address box.
    pub fn set_update_address(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        set_input(&self.update_address, text, window, cx);
        cx.notify();
    }

    /// Saves the address in the box.
    pub fn save_update_address(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.update_address.read(cx).value().to_string();
        let result = self.updates.update(cx, |u, cx| u.set_address(&text, cx));
        self.update_error = result.err().map(|e| e.message(&self.catalog));
        cx.notify();
    }

    /// Checks for updates.
    pub fn check_updates(&mut self, cx: &mut Context<Self>) {
        self.updates.update(cx, |u, cx| u.check(cx));
    }

    /// Downloads the offered update.
    pub fn download_update(&mut self, cx: &mut Context<Self>) {
        self.updates.update(cx, |u, cx| u.download(cx));
    }

    pub(super) fn render_updates(&self, cx: &mut Context<Self>) -> Div {
        let updates = self.updates.read(cx);
        let (panel, runtime) = (updates.panel(), updates.has_runtime());
        let locked = panel.address_from_env() || panel.busy();
        let (can_check, can_download) = (panel.can_check() && runtime, panel.can_download());
        let saved = panel.downloaded().map(ToOwned::to_owned);
        let lines = self.update_lines(cx);
        let save = Button::new("app-settings-save-update-address")
            .label(self.tr("app-settings-save-update-address"))
            .disabled(locked)
            .on_click(cx.listener(|s, _, w, cx| s.save_update_address(w, cx)));
        let check = Button::new("app-settings-check-updates")
            .label(self.tr("app-settings-check-updates"))
            .disabled(!can_check)
            .on_click(cx.listener(|s, _, _, cx| s.check_updates(cx)));
        let download = Button::new("app-settings-download-update")
            .label(self.tr("app-settings-download-update"))
            .disabled(!can_download)
            .on_click(cx.listener(|s, _, _, cx| s.download_update(cx)));
        // Only reveals the file in the file manager; never opens or runs it.
        let show = saved.map(|path| {
            Button::new("app-settings-show-in-folder")
                .label(self.tr("app-settings-show-in-folder"))
                .on_click(move |_, _, cx| cx.reveal_path(&path))
        });
        let danger = cx.theme().danger;
        let address = row(div().flex_1().child(Input::new(&self.update_address))).child(save);
        col()
            .children(lines.into_iter().map(|l| muted(cx, l)))
            .child(field(self.tr("app-settings-update-address"), address))
            .children(
                self.update_error
                    .clone()
                    .map(|e| div().text_color(danger).child(said(e))),
            )
            .child(row(check).child(download).children(show))
    }
}
