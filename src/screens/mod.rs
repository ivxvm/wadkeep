pub mod file_manager;
pub mod main_screen;
pub mod proton_picker;

use ratatui::{
    Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout, Rect,
    },
    style::Stylize,
    text::Line,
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

/// Renders a one-line hotkey bar like `Up/Down, J/K, Tab: Navigate    A: Add  D: Delete`.
/// Each group is a list of `(key, label)` pairs; groups are spread evenly across `area`.
/// When the full bar doesn't fit, labels are dropped and only keys are shown.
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
                        spans.push(format!(" {key}: ").bg(theme.hint_bg).fg(theme.hotkey_fg));
                        spans.push(format!("{label} ").bg(theme.hint_bg));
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
