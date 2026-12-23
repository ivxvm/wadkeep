use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    Frame,
    style::{Style, Styled},
    widgets::{Block, List, ListState, Padding},
};
use serde::{Deserialize, Serialize};
use std::fs;

use crate::{
    State,
    components::confirmation::{Confirmation, render_confirmation},
    components::file_explorer::{
        cd_to_path_or_home, handle_file_explorer_event, path_input_is_valid, try_open_folder,
    },
    components::hints::{render_hints, split_off_hints},
    helpers::{ellipsize_path, wrap_index_offset},
    screens::Screen,
    titles::refresh_profile,
};

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum FileManagerScreen {
    #[default]
    Main,
    AddFile,
    ModifyFile,
}

pub fn open_file_manager(state: &mut State) {
    state.active_file_idx = 0;
    state.active_file_manager_screen = FileManagerScreen::Main;
    state.active_screen = Screen::FileManager;
}

pub fn render_file_manager_screen(state: &State, frame: &mut Frame) {
    let file_hints: &[(&str, &str)] = if state.profiles[state.active_profile_idx].files.is_empty() {
        &[("A", "Add")]
    } else {
        &[("A", "Add"), ("E", "Edit"), ("X", "Delete")]
    };
    let hints: &[&[(&str, &str)]] = match state.pending_confirmation {
        Some(_) => &[],
        None => &[
            &[
                ("Up/Down, J/K, Tab", "Navigate"),
                ("Ctrl+Navigate", "Reorder"),
            ],
            file_hints,
            &[("Esc, Q", "Back")],
        ],
    };
    let [main_area, hints_area] = split_off_hints(frame.area(), hints);
    match state.pending_confirmation {
        Some(confirmation) => render_confirmation(frame, hints_area, &state.theme, confirmation),
        None => render_hints(frame, hints_area, &state.theme, hints),
    }
    let files_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Files ".set_style(state.theme.block_header));
    let files_inner_area = files_block.inner(main_area);
    let active_profile = &state.profiles[state.active_profile_idx];
    const HIGHLIGHT_SYMBOL: &str = "> ";
    let path_width = (files_inner_area.width as usize).saturating_sub(HIGHLIGHT_SYMBOL.len());
    let files_list = List::new(active_profile.files.iter().map(|f| {
        let style = if !fs::exists(f).unwrap_or(false) {
            state.theme.file_error
        } else if active_profile.primary_file.as_ref() == Some(f) {
            state.theme.file_primary
        } else {
            state.theme.file_secondary
        };
        ellipsize_path(f, path_width).set_style(style)
    }))
    // Drop fg so the selected item keeps its file status color
    .highlight_style(Style {
        fg: None,
        ..state.theme.profile_primary
    })
    .highlight_symbol(HIGHLIGHT_SYMBOL);
    let mut files_list_state = ListState::default().with_selected(Some(state.active_file_idx));
    frame.render_widget(files_block, main_area);
    frame.render_stateful_widget(files_list, files_inner_area, &mut files_list_state);
}

pub fn handle_file_manager_event(event: &Event, mut state: &mut State) {
    let path = state
        .file_explorer
        .current()
        .map(|f| f.path.display().to_string());
    let active_profile = &mut state.profiles[state.active_profile_idx];
    let active_file = active_profile
        .files
        .get(state.active_file_idx)
        .cloned()
        .or_else(|| state.last_file_path.clone());
    match event {
        Event::Key(k) if k.kind == KeyEventKind::Press => match state.active_file_manager_screen {
            FileManagerScreen::Main if state.pending_confirmation.is_some() => {
                if state.pending_confirmation.take() == Some(Confirmation::Delete)
                    && k.code == KeyCode::Char('x')
                {
                    active_profile.files.remove(state.active_file_idx);
                    let files_count = active_profile.files.len();
                    refresh_profile(state, state.active_profile_idx);
                    if state.active_file_idx == files_count && state.active_file_idx > 0 {
                        state.active_file_idx -= 1;
                    }
                }
            }
            FileManagerScreen::Main => match k.code {
                KeyCode::Char('q') | KeyCode::Esc | KeyCode::Enter => {
                    refresh_profile(state, state.active_profile_idx);
                    state.active_screen = Screen::Main;
                }
                KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => {
                    if k.modifiers.contains(KeyModifiers::CONTROL) {
                        handle_file_manager_swap(&mut state, -1);
                    } else {
                        handle_file_manager_nav(&mut state, -1);
                    };
                }
                KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
                    if k.modifiers.contains(KeyModifiers::CONTROL) {
                        handle_file_manager_swap(&mut state, 1);
                    } else {
                        handle_file_manager_nav(&mut state, 1);
                    };
                }
                KeyCode::Char('a') => {
                    cd_to_path_or_home(
                        &mut state.file_explorer,
                        &mut state.file_explorer_path,
                        active_file,
                    );
                    state.active_file_manager_screen = FileManagerScreen::AddFile;
                }
                KeyCode::Char('x') if !active_profile.files.is_empty() => {
                    state.pending_confirmation = Some(Confirmation::Delete);
                }
                KeyCode::Char('e') if !active_profile.files.is_empty() => {
                    cd_to_path_or_home(
                        &mut state.file_explorer,
                        &mut state.file_explorer_path,
                        active_file,
                    );
                    state.active_file_manager_screen = FileManagerScreen::ModifyFile
                }
                _ => {}
            },
            FileManagerScreen::AddFile => match k.code {
                KeyCode::Esc => state.active_file_manager_screen = FileManagerScreen::Main,
                KeyCode::Enter
                    if path_input_is_valid(&state.file_explorer, &state.file_explorer_path) =>
                {
                    if !try_open_folder(&mut state.file_explorer, &mut state.file_explorer_path)
                        && let Some(path) = path
                    {
                        active_profile.files.push(path.clone());
                        state.active_file_idx = active_profile.files.len() - 1;
                        refresh_profile(state, state.active_profile_idx);
                        state.last_file_path = Some(path);
                        state.active_file_manager_screen = FileManagerScreen::Main;
                    }
                }
                _ => handle_file_explorer_event(
                    &mut state.file_explorer,
                    &mut state.file_explorer_path,
                    event,
                ),
            },
            FileManagerScreen::ModifyFile => match k.code {
                KeyCode::Esc => state.active_file_manager_screen = FileManagerScreen::Main,
                KeyCode::Enter
                    if path_input_is_valid(&state.file_explorer, &state.file_explorer_path) =>
                {
                    if !try_open_folder(&mut state.file_explorer, &mut state.file_explorer_path)
                        && let Some(path) = path
                    {
                        active_profile.files[state.active_file_idx] = path.clone();
                        refresh_profile(state, state.active_profile_idx);
                        state.last_file_path = Some(path);
                        state.active_file_manager_screen = FileManagerScreen::Main;
                    }
                }
                _ => handle_file_explorer_event(
                    &mut state.file_explorer,
                    &mut state.file_explorer_path,
                    event,
                ),
            },
        },
        _ => {}
    }
}

fn handle_file_manager_nav(state: &mut State, offset: i32) {
    let active_profile = &state.profiles[state.active_profile_idx];
    if active_profile.files.is_empty() {
        return;
    }
    state.active_file_idx =
        wrap_index_offset(state.active_file_idx, offset, active_profile.files.len());
}

fn handle_file_manager_swap(state: &mut State, offset: i32) {
    let active_profile = &mut state.profiles[state.active_profile_idx];
    if active_profile.files.is_empty() {
        return;
    }
    let new_idx = wrap_index_offset(state.active_file_idx, offset, active_profile.files.len());
    active_profile.files.swap(state.active_file_idx, new_idx);
    refresh_profile(state, state.active_profile_idx);
    state.active_file_idx = new_idx;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Profile;
    use crossterm::event::KeyEvent;

    fn press(state: &mut State, code: KeyCode) {
        handle_file_manager_event(&Event::Key(KeyEvent::from(code)), state);
    }

    #[test]
    fn selection_starts_over_for_another_profile() {
        let with_files = |title: &str, files: &[&str]| Profile {
            title: Some(title.into()),
            files: files.iter().map(|f| f.to_string()).collect(),
            ..Default::default()
        };
        let mut state = State {
            profiles: vec![
                with_files("Many", &["/g/a.wad", "/g/b.wad", "/g/c.wad"]),
                with_files("One", &["/g/d.wad"]),
            ],
            ..Default::default()
        };
        open_file_manager(&mut state);
        press(&mut state, KeyCode::Up);
        assert_eq!(state.active_file_idx, 2);
        press(&mut state, KeyCode::Esc);

        state.active_profile_idx = 1;
        open_file_manager(&mut state);
        press(&mut state, KeyCode::Char('x'));
        press(&mut state, KeyCode::Char('x'));
        assert!(state.profiles[1].files.is_empty());
        assert_eq!(state.profiles[0].files.len(), 3);
    }
}
