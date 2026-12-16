pub mod file_browser;
pub mod file_manager;
mod main_layout;
pub mod main_screen;
pub mod proton_picker;
mod sectioned_list;
pub mod sourceport_picker;

use ratatui::{Frame, layout::Rect, style::Stylize, text::Line};
use serde::{Deserialize, Serialize};

use crate::theme::Theme;

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum Screen {
    #[default]
    Main,
    SourceportPicker,
    SourceportFileBrowser,
    FlatpakPicker,
    IwadFileBrowser,
    FileManager,
    ScreenshotFolderBrowser,
    ProtonPicker,
}

/// Action awaiting a repeated keypress before it's carried out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Confirmation {
    Delete,
    EmptyRun,
}

pub fn render_confirmation(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    confirmation: Confirmation,
) {
    let (prefix, key, suffix) = match confirmation {
        Confirmation::Delete => (" Press ", "D", " again to confirm "),
        Confirmation::EmptyRun => (
            " Profile is empty, press ",
            "Enter",
            " again to confirm running it ",
        ),
    };
    frame.render_widget(
        Line::from(vec![
            prefix.bg(theme.hint_bg),
            key.bg(theme.hint_bg).fg(theme.hotkey_fg),
            suffix.bg(theme.hint_bg),
        ])
        .centered(),
        area,
    );
}
