use ratatui::{Frame, widgets::FrameExt};

use crate::{
    State,
    components::hints::{render_hints, split_off_hints},
};

pub fn render_file_browser_screen(state: &State, frame: &mut Frame) {
    let hints: &[&[(&str, &str)]] = &[
        &[("Up/Down, J/K, Tab", "Navigate"), ("Alt+Letter", "Jump")],
        &[("Left, H", "Parent Dir"), ("Right, L", "Open Dir")],
        &[("Enter", "Select")],
        &[("Ctrl+H", "Toggle Hidden"), ("Esc, Q", "Back")],
    ];
    let [main_area, hints_area] = split_off_hints(frame.area(), hints);
    frame.render_widget_ref(state.file_explorer.widget(), main_area);
    render_hints(frame, hints_area, &state.theme, hints);
}
