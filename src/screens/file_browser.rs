use ratatui::{
    Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout,
    },
    widgets::FrameExt,
};

use crate::{State, screens::render_hints};

pub fn render_file_browser_screen(state: &State, frame: &mut Frame) {
    let [main_area, hints_area] = Layout::vertical([Fill(1), Length(1)]).areas(frame.area());
    frame.render_widget_ref(state.file_explorer.widget(), main_area);
    render_hints(
        frame,
        hints_area,
        &state.theme,
        &[
            &[
                ("Up/Down, W/S, J/K, Tab", "Navigate"),
                ("Alt+Letter", "Jump"),
            ],
            &[("Left, H", "Parent Dir"), ("Right, L", "Open Dir")],
            &[("Enter", "Select")],
            &[("Ctrl+H", "Toggle Hidden"), ("Esc, Q", "Back")],
        ],
    );
}
