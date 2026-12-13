use crossterm::event::{Event, KeyCode, KeyEventKind};
use ratatui::{
    Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout,
    },
    style::{Styled, Stylize},
    widgets::{Block, List, ListState, Padding},
};
use std::{fs, path::PathBuf};

use crate::{
    State,
    helpers::wrap_index_offset,
    screens::{Screen, render_hints},
};

pub fn render_proton_picker_screen(state: &State, frame: &mut Frame) {
    let [main_area, hints_area] = Layout::vertical([Fill(1), Length(1)]).areas(frame.area());
    render_hints(
        frame,
        hints_area,
        &state.theme,
        &[
            &[("Up/Down, W/S, J/K, Tab", "Navigate")],
            &[("Enter", "Select")],
            &[("Esc, Q", "Back")],
        ],
    );
    let protons_list = List::new(
        state
            .proton_runners
            .iter()
            .filter_map(|p| p.file_stem().and_then(|f| f.to_str().map(|s| s.green())))
            .chain(std::iter::once("None".red())),
    )
    .highlight_style(state.theme.profile_primary)
    .highlight_symbol("> ");
    let mut protons_list_state = ListState::default().with_selected(Some(state.active_proton_idx));
    let protons_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Protons ".set_style(state.theme.block_header));
    let protons_inner_area = protons_block.inner(main_area);
    frame.render_widget(protons_block, main_area);
    frame.render_stateful_widget(protons_list, protons_inner_area, &mut protons_list_state);
}

pub fn handle_proton_picker_event(event: &Event, mut state: &mut State) {
    match event {
        Event::Key(k) if k.kind == KeyEventKind::Press => match k.code {
            KeyCode::Char('q') | KeyCode::Esc => {
                state.active_screen = Screen::Main;
            }
            KeyCode::Enter => {
                if state.active_proton_idx == state.proton_runners.len() {
                    state.profiles[state.active_profile_idx].umu_protonpath = None;
                } else {
                    state.profiles[state.active_profile_idx].umu_protonpath = Some(
                        state.proton_runners[state.active_proton_idx]
                            .to_str()
                            .unwrap_or_default()
                            .to_string(),
                    );
                }
                state.active_screen = Screen::Main;
            }
            KeyCode::Up | KeyCode::Char('w') | KeyCode::Char('k') | KeyCode::BackTab => {
                handle_proton_picker_nav(&mut state, -1)
            }
            KeyCode::Down | KeyCode::Char('s') | KeyCode::Char('j') | KeyCode::Tab => {
                handle_proton_picker_nav(&mut state, 1)
            }
            _ => {}
        },
        _ => {}
    }
}

fn handle_proton_picker_nav(state: &mut State, offset: i32) {
    state.active_proton_idx = wrap_index_offset(
        state.active_proton_idx,
        offset,
        state.proton_runners.len() + 1,
    );
}

pub fn find_installed_proton_runners() -> Vec<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    let mut options = Vec::new();
    let compat_tool_dirs = [
        home.join(".steam/steam/compatibilitytools.d"),
        home.join(".var/app/com.valvesoftware.Steam/data/Steam/compatibilitytools.d"),
    ];
    for dir in compat_tool_dirs {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    options.push(entry.path().to_path_buf());
                }
            }
        }
    }
    let common_dir = home.join(".steam/steam/steamapps/common");
    if let Ok(entries) = fs::read_dir(common_dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                if let Some(name) = entry.file_name().to_str()
                    && name.contains("Proton")
                {
                    options.push(entry.path().to_path_buf());
                }
            }
        }
    }
    options
}
