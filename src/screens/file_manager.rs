use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout,
    },
    style::Styled,
    widgets::{Block, List, ListState, Padding},
};
use serde::{Deserialize, Serialize};

use crate::{
    Context, State,
    helpers::{
        cd_to_path_or_home, jump_to_letter, jump_to_next_file, try_open_folder, wrap_index_offset,
    },
    screens::{Screen, render_hints},
};

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum FileManagerScreen {
    #[default]
    Main,
    AddFile,
    ModifyFile,
}

pub fn render_file_manager_screen(state: &State, context: &Context, frame: &mut Frame) {
    let [main_area, hints_area] = Layout::vertical([Fill(1), Length(1)]).areas(frame.area());
    render_hints(
        frame,
        hints_area,
        &context.theme,
        &[
            &[
                ("Up/Down, J/K, Tab", "Navigate"),
                ("Shift+Navigate", "Reorder"),
            ],
            &[("A", "Add"), ("E", "Edit"), ("D", "Delete")],
            &[("Esc, Q", "Back")],
        ],
    );
    let files_block = Block::bordered()
        .border_style(context.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Files ".set_style(context.theme.block_header));
    let files_inner_area = files_block.inner(main_area);
    let active_profile = &state.profiles[state.active_profile_idx];
    let files_list = List::new(active_profile.files.clone())
        .style(context.theme.profile_secondary)
        .highlight_style(context.theme.profile_primary)
        .highlight_symbol("> ");
    let mut files_list_state = ListState::default().with_selected(Some(state.active_file_idx));
    frame.render_widget(files_block, main_area);
    frame.render_stateful_widget(files_list, files_inner_area, &mut files_list_state);
}

pub fn handle_file_manager_event(event: &Event, mut state: &mut State, context: &mut Context) {
    let path = context.file_explorer.current().path.display().to_string();
    let active_profile = &mut state.profiles[state.active_profile_idx];
    let active_file = active_profile
        .files
        .get(state.active_file_idx)
        .cloned()
        .or_else(|| state.last_file_path.clone());
    match event {
        Event::Key(k) if k.kind == KeyEventKind::Press => match state.active_file_manager_screen {
            FileManagerScreen::Main => match k.code {
                KeyCode::Char('q') | KeyCode::Esc | KeyCode::Enter => {
                    active_profile.invalidate();
                    state.active_screen = Screen::Main;
                }
                KeyCode::Tab => {
                    handle_file_manager_nav(&mut state, 1);
                }
                KeyCode::BackTab /* Shift+Tab */ => {
                    handle_file_manager_swap(&mut state, 1);
                }
                KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('K') => {
                    if k.modifiers.contains(KeyModifiers::SHIFT) {
                        handle_file_manager_swap(&mut state, -1);
                    } else {
                        handle_file_manager_nav(&mut state, -1);
                    };
                }
                KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('J') => {
                    if k.modifiers.contains(KeyModifiers::SHIFT) {
                        handle_file_manager_swap(&mut state, 1);
                    } else {
                        handle_file_manager_nav(&mut state, 1);
                    };
                }
                KeyCode::Char('a') => {
                    cd_to_path_or_home(&mut context.file_explorer, active_file);
                    state.active_file_manager_screen = FileManagerScreen::AddFile;
                }
                KeyCode::Char('d') => {
                    active_profile.files.remove(state.active_file_idx);
                    if state.active_file_idx == active_profile.files.len()
                        && state.active_file_idx > 0
                    {
                        state.active_file_idx -= 1;
                    }
                }
                KeyCode::Char('e') => {
                    cd_to_path_or_home(&mut context.file_explorer, active_file);
                    state.active_file_manager_screen = FileManagerScreen::ModifyFile
                }
                _ => {}
            },
            FileManagerScreen::AddFile => match k.code {
                KeyCode::Char(c) if k.modifiers.contains(KeyModifiers::ALT) => {
                    jump_to_letter(&mut context.file_explorer, c);
                }
                KeyCode::Esc | KeyCode::Char('q') => {
                    state.active_file_manager_screen = FileManagerScreen::Main
                }
                KeyCode::Enter => {
                    if !try_open_folder(&mut context.file_explorer) {
                        active_profile.files.push(path.clone());
                        state.active_file_idx = active_profile.files.len() - 1;
                        state.last_file_path = Some(path);
                        state.active_file_manager_screen = FileManagerScreen::Main;
                    }
                }
                KeyCode::Tab => {
                    jump_to_next_file(&mut context.file_explorer);
                }
                _ => context.file_explorer.handle(event).unwrap(),
            },
            FileManagerScreen::ModifyFile => match k.code {
                KeyCode::Char(c) if k.modifiers.contains(KeyModifiers::ALT) => {
                    jump_to_letter(&mut context.file_explorer, c);
                }
                KeyCode::Esc | KeyCode::Char('q') => {
                    state.active_file_manager_screen = FileManagerScreen::Main
                }
                KeyCode::Enter => {
                    if !try_open_folder(&mut context.file_explorer) {
                        active_profile.files[state.active_file_idx] = path.clone();
                        state.last_file_path = Some(path);
                        state.active_file_manager_screen = FileManagerScreen::Main;
                    }
                }
                KeyCode::Tab => {
                    jump_to_next_file(&mut context.file_explorer);
                }
                _ => context.file_explorer.handle(event).unwrap(),
            },
        },
        _ => {}
    }
}

fn handle_file_manager_nav(state: &mut State, offset: i32) {
    let active_profile = &state.profiles[state.active_profile_idx];
    state.active_file_idx =
        wrap_index_offset(state.active_file_idx, offset, active_profile.files.len());
}

fn handle_file_manager_swap(state: &mut State, offset: i32) {
    let active_profile = &mut state.profiles[state.active_profile_idx];
    let new_idx = wrap_index_offset(state.active_file_idx, offset, active_profile.files.len());
    active_profile.files.swap(state.active_file_idx, new_idx);
    state.active_file_idx = new_idx;
}
