pub mod file_browser;
pub mod file_manager;
mod main_layout;
pub mod main_screen;
pub mod proton_picker;

use ratatui::{
    Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout, Rect,
    },
    style::Stylize,
    text::{Line, Span},
};
use serde::{Deserialize, Serialize};

use crate::theme::Theme;

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum Screen {
    #[default]
    Main,
    SourceportPicker,
    IwadPicker,
    FileManager,
    ScreenshotFolderPicker,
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

pub fn hint_spans<'a>(theme: &Theme, key: &str, label: &str) -> [Span<'a>; 2] {
    [
        format!(" {key}: ").bg(theme.hint_bg).fg(theme.hotkey_fg),
        format!("{label} ").bg(theme.hint_bg),
    ]
}

/// Spreads `(key, label)` groups across `area`; shows only keys when labels don't fit.
pub fn render_hints(frame: &mut Frame, area: Rect, theme: &Theme, groups: &[&[(&str, &str)]]) {
    let build_lines = |compact: bool| -> Vec<Line> {
        groups
            .iter()
            .map(|items| {
                let mut spans = Vec::new();
                for (i, (key, label)) in items.iter().enumerate() {
                    if i > 0 {
                        spans.push(" ".into());
                    }
                    if compact {
                        spans.push(format!(" {key} ").bg(theme.hint_bg).fg(theme.hotkey_fg));
                    } else {
                        spans.extend(hint_spans(theme, key, label));
                    }
                }
                Line::from(spans)
            })
            .collect()
    };
    let mut lines = build_lines(false);
    let total_width: usize = lines.iter().map(Line::width).sum();
    if total_width as u16 >= area.width {
        lines = build_lines(true);
    }
    let mut constraints = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            constraints.push(Fill(1));
        }
        constraints.push(Length(line.width() as u16));
    }
    let areas = Layout::horizontal(constraints).split(area);
    for (line, line_area) in lines.into_iter().zip(areas.iter().step_by(2)) {
        frame.render_widget(line, *line_area);
    }
}
