use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use log::{info, warn};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout,
    },
    style::Styled,
    text::Line,
    widgets::{Block, Padding},
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

use crate::{
    State,
    components::confirmation::{Confirmation, render_confirmation},
    components::file_explorer::{
        cd_to_path_or_home, handle_file_explorer_event, path_input_is_valid, try_open_folder,
    },
    components::hints::{render_hints, split_off_hints},
    components::sectioned_list::{ITEM_CHROME, Item, UNSELECTABLE, render_sectioned_list},
    components::text_input::{TextInput, TextInputAction},
    demos::{delete_demo_files, rename_demo},
    helpers::{ellipsize_path, wrap_index_offset},
    profile::Profile,
    screens::Screen,
    screens::main_screen::{Run, run_active_profile},
};

const DATE_FORMAT: &str = "%d %b %Y, %H:%M";

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum DemoManagerScreen {
    #[default]
    Main,
    AddDemo,
    ModifyDemo,
}

/// A row of the list, which shows personal demos newest first, then external ones.
#[derive(Clone, Copy)]
enum DemoRow {
    /// Index into `personal_demos`
    Personal(usize),
    /// Index into `external_demos`
    External(usize),
}

impl DemoRow {
    fn at(profile: &Profile, idx: usize) -> Option<Self> {
        let personal_count = profile.personal_demos.len();
        if idx < personal_count {
            Some(Self::Personal(personal_count - 1 - idx))
        } else if idx - personal_count < profile.external_demos.len() {
            Some(Self::External(idx - personal_count))
        } else {
            None
        }
    }

    fn path(self, profile: &Profile) -> &str {
        match self {
            Self::Personal(i) => &profile.personal_demos[i].path,
            Self::External(i) => &profile.external_demos[i],
        }
    }
}

fn demos_count(profile: &Profile) -> usize {
    profile.personal_demos.len() + profile.external_demos.len()
}

/// Opens with a demo of the shown levelstat sessions selected, if there is one.
pub fn open_demo_manager(state: &mut State) {
    let Some(profile) = state.profiles.get(state.active_profile_idx) else {
        return;
    };
    let sessions = 0..state.levelstat_shown_sessions.get();
    // Personal demos are listed newest first, so this is the latest one
    state.active_demo_idx = (profile.personal_demos.iter().rev())
        .position(|d| {
            profile.supports_levelstat() && profile.is_levelstat_demo(sessions.clone(), d)
        })
        .unwrap_or(0);
    state.active_demo_manager_screen = DemoManagerScreen::Main;
    state.active_screen = Screen::DemoManager;
}

pub fn render_demo_manager_screen(state: &State, frame: &mut Frame) {
    let profile = &state.profiles[state.active_profile_idx];
    let has_demos = demos_count(profile) > 0;
    let selected = DemoRow::at(profile, state.active_demo_idx);
    let hints: Vec<&[(&str, &str)]> = if state.demo_rename_input.is_some() {
        vec![
            &[("Left/Right, Home/End", "Move Cursor")],
            &[("Ctrl+W", "Delete Word")],
            &[("Enter", "Save")],
            &[("Esc", "Cancel")],
        ]
    } else if state.pending_confirmation.is_some() {
        vec![]
    } else {
        let edit_hints: &[(&str, &str)] = match selected {
            Some(DemoRow::Personal(_)) => &[("E", "Rename"), ("X", "Delete")],
            _ => &[("E", "Edit"), ("X", "Delete")],
        };
        let mut hints: Vec<&[(&str, &str)]> = vec![&[("Up/Down, J/K, Tab", "Navigate")]];
        if has_demos {
            hints.push(&[("Enter", "Play")]);
        }
        hints.push(&[("A", "Add External")]);
        if has_demos {
            hints.push(edit_hints);
        }
        hints.push(&[("Esc, Q", "Back")]);
        hints
    };
    let [main_area, hints_area] = split_off_hints(frame.area(), &hints);
    match state.pending_confirmation {
        Some(confirmation) => render_confirmation(frame, hints_area, &state.theme, confirmation),
        None => render_hints(frame, hints_area, &state.theme, &hints),
    }
    let (list_area, rename_area) = match state.demo_rename_input {
        Some(_) => {
            let [list, rename] = Layout::vertical([Fill(1), Length(3)]).areas(main_area);
            (list, Some(rename))
        }
        None => (main_area, None),
    };

    if !has_demos {
        let block = Block::bordered()
            .border_style(state.theme.block_border)
            .padding(Padding::uniform(1))
            .title(" Demos ".set_style(state.theme.block_header));
        let inner_area = block.inner(list_area);
        frame.render_widget(block, list_area);
        frame.render_widget(
            "No demos: record them with R on the main screen, or add external ones with A"
                .set_style(state.theme.placeholder),
            inner_area,
        );
        return;
    }
    let path_width = (list_area.width as usize).saturating_sub(ITEM_CHROME);
    let file_style = |path: &str, style| {
        if fs::exists(path).unwrap_or(false) {
            style
        } else {
            state.theme.file_error
        }
    };
    let gap = |i: usize| (i > 0).then(|| (UNSELECTABLE, Line::default()));
    let personal_items: Vec<Item> = (profile.personal_demos.iter().rev().enumerate())
        .flat_map(|(i, demo)| {
            let mut spans = vec![
                demo.stem()
                    .to_string()
                    .set_style(file_style(&demo.path, state.theme.file_primary)),
            ];
            if !demo.has_default_name() {
                let recorded_at = demo.recorded_at.format(DATE_FORMAT);
                spans.push(format!(" ({recorded_at})").set_style(state.theme.proton_annotation));
            }
            let levelstat = (profile.levelstats.iter()).find(|s| s.started_at == demo.recorded_at);
            let levelstat_lines: Vec<Line> = match levelstat {
                Some(session) if session.lines.is_empty() => {
                    vec![Line::from(
                        "  no levels completed".set_style(state.theme.placeholder),
                    )]
                }
                Some(session) => (session.lines.iter())
                    .map(|l| Line::from(format!("  {l}").set_style(state.theme.stat_primary)))
                    .collect(),
                None => Vec::new(),
            };
            (gap(i).into_iter())
                .chain([(i, Line::from(spans))])
                .chain(levelstat_lines.into_iter().map(|l| (UNSELECTABLE, l)))
        })
        .collect();
    let personal_count = profile.personal_demos.len();
    let external_items: Vec<Item> = (profile.external_demos.iter().enumerate())
        .flat_map(|(i, path)| {
            let line = ellipsize_path(path, path_width)
                .set_style(file_style(path, state.theme.sourceport));
            gap(i)
                .into_iter()
                .chain([(personal_count + i, Line::from(line))])
        })
        .collect();
    render_sectioned_list(
        frame,
        list_area,
        &state.theme,
        vec![
            ("Personal demos", personal_items),
            ("External demos", external_items),
        ],
        state.active_demo_idx,
    );

    if let (Some(input), Some(rename_area)) = (&state.demo_rename_input, rename_area) {
        let block = Block::bordered()
            .border_style(state.theme.block_border)
            .padding(Padding::horizontal(1))
            .title(" Rename ".set_style(state.theme.block_header));
        let inner_area = block.inner(rename_area);
        frame.render_widget(block, rename_area);
        input.render(frame, inner_area, &[], state.theme.option_primary, true);
    }
}

pub fn handle_demo_manager_event(event: &Event, state: &mut State, terminal: &mut DefaultTerminal) {
    let Event::Key(k) = event else {
        return;
    };
    if k.kind != KeyEventKind::Press {
        return;
    }
    match state.active_demo_manager_screen {
        DemoManagerScreen::Main => handle_list_key(k, state, terminal),
        DemoManagerScreen::AddDemo | DemoManagerScreen::ModifyDemo => {
            handle_browser_key(event, k, state)
        }
    }
}

fn handle_list_key(k: &KeyEvent, state: &mut State, terminal: &mut DefaultTerminal) {
    let profile = &mut state.profiles[state.active_profile_idx];
    let selected = DemoRow::at(profile, state.active_demo_idx);
    if let Some(input) = state.demo_rename_input.as_mut() {
        match input.handle_key(k) {
            TextInputAction::Submit => {
                if let Some(DemoRow::Personal(i)) = selected {
                    let demo = &mut profile.personal_demos[i];
                    match rename_demo(&demo.path, input.value()) {
                        Ok(path) => {
                            info!("Renamed demo {:?} to {path:?}", demo.path);
                            demo.path = path;
                        }
                        Err(e) => warn!("Failed to rename demo {:?}: {e}", demo.path),
                    }
                }
                state.demo_rename_input = None;
            }
            TextInputAction::Cancel => state.demo_rename_input = None,
            TextInputAction::None => {}
        }
        return;
    }
    if let Some(confirmation) = state.pending_confirmation.take() {
        if confirmation == Confirmation::Delete
            && k.code == KeyCode::Char('x')
            && let Some(row) = selected
        {
            delete_demo(profile, row);
            let count = demos_count(profile);
            if state.active_demo_idx >= count {
                state.active_demo_idx = count.saturating_sub(1);
            }
        }
        return;
    }
    let count = demos_count(profile);
    match k.code {
        KeyCode::Esc | KeyCode::Char('q') => state.active_screen = Screen::Main,
        KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab if count > 0 => {
            state.active_demo_idx = wrap_index_offset(state.active_demo_idx, -1, count);
        }
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab if count > 0 => {
            state.active_demo_idx = wrap_index_offset(state.active_demo_idx, 1, count);
        }
        KeyCode::Enter => {
            if let Some(row) = selected {
                let path = row.path(profile).to_string();
                run_active_profile(state, terminal, Run::Playback(&path));
            }
        }
        KeyCode::Char('a') if !k.modifiers.contains(KeyModifiers::ALT) => {
            let start =
                (profile.external_demos.last().cloned()).or_else(|| state.last_demo_path.clone());
            cd_to_path_or_home(
                &mut state.file_explorer,
                &mut state.file_explorer_path,
                start,
            );
            state.active_demo_manager_screen = DemoManagerScreen::AddDemo;
        }
        KeyCode::Char('e') => match selected {
            Some(DemoRow::Personal(i)) => {
                let stem = profile.personal_demos[i].stem().to_string();
                state.demo_rename_input = Some(TextInput::new(stem));
            }
            Some(DemoRow::External(i)) => {
                let path = profile.external_demos[i].clone();
                cd_to_path_or_home(
                    &mut state.file_explorer,
                    &mut state.file_explorer_path,
                    Some(path),
                );
                state.active_demo_manager_screen = DemoManagerScreen::ModifyDemo;
            }
            None => {}
        },
        KeyCode::Char('x') if selected.is_some() => {
            state.pending_confirmation = Some(Confirmation::Delete);
        }
        _ => {}
    }
}

/// A personal demo's files are deleted along with it; an external one is only forgotten.
fn delete_demo(profile: &mut Profile, row: DemoRow) {
    match row {
        DemoRow::Personal(i) => {
            let demo = &profile.personal_demos[i];
            if let Err(e) = delete_demo_files(Path::new(&demo.path)) {
                warn!("Failed to delete demo {:?}: {e}", demo.path);
                return;
            }
            info!("Deleted demo {:?}", demo.path);
            profile.personal_demos.remove(i);
        }
        DemoRow::External(i) => {
            profile.external_demos.remove(i);
        }
    }
}

fn handle_browser_key(event: &Event, k: &KeyEvent, state: &mut State) {
    match k.code {
        KeyCode::Esc => {
            state.active_demo_manager_screen = DemoManagerScreen::Main;
        }
        KeyCode::Enter if path_input_is_valid(&state.file_explorer, &state.file_explorer_path) => {
            if try_open_folder(&mut state.file_explorer, &mut state.file_explorer_path) {
                return;
            }
            let Some(path) = (state.file_explorer.current()).map(|f| f.path.display().to_string())
            else {
                return;
            };
            let profile = &mut state.profiles[state.active_profile_idx];
            match (
                &state.active_demo_manager_screen,
                DemoRow::at(profile, state.active_demo_idx),
            ) {
                (DemoManagerScreen::ModifyDemo, Some(DemoRow::External(i))) => {
                    profile.external_demos[i] = path.clone();
                }
                _ => {
                    profile.external_demos.push(path.clone());
                    state.active_demo_idx = demos_count(profile) - 1;
                }
            }
            state.last_demo_path = Some(path);
            state.active_demo_manager_screen = DemoManagerScreen::Main;
        }
        _ => handle_file_explorer_event(
            &mut state.file_explorer,
            &mut state.file_explorer_path,
            event,
        ),
    }
}
