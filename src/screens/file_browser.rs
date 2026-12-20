use ratatui::{
    Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout,
    },
    widgets::FrameExt,
};

use crate::{
    State,
    components::file_explorer::render_path_input,
    components::hints::{render_hints, split_off_hints},
    is_folder_browser,
};

pub fn render_file_browser_screen(state: &State, frame: &mut Frame) {
    let select_hints: &[(&str, &str)] = if is_folder_browser(&state.active_screen) {
        &[("Enter", "Select"), ("Del", "Clear")]
    } else {
        &[("Enter", "Select")]
    };
    let hints: &[&[(&str, &str)]] = &[
        &[("Up/Down, Tab", "Navigate")],
        &[("Left", "Parent Dir"), ("Right", "Open Dir")],
        &[("Type", "Edit Path"), ("Backspace", "Erase")],
        select_hints,
        &[("Ctrl+H", "Toggle Hidden"), ("Esc", "Back")],
    ];
    let [main_area, hints_area] = split_off_hints(frame.area(), hints);
    let [path_area, explorer_area] = Layout::vertical([Length(5), Fill(1)]).areas(main_area);
    render_path_input(
        frame,
        path_area,
        &state.theme,
        &state.file_explorer,
        &state.file_explorer_path,
    );
    frame.render_widget_ref(state.file_explorer.widget(), explorer_area);
    render_hints(frame, hints_area, &state.theme, hints);
}
