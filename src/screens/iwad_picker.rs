use crossterm::event::{Event, KeyCode, KeyEventKind};
use ratatui::{
    Frame,
    style::{Styled, Stylize},
    text::Line,
};
use std::{collections::HashMap, fs};

use crate::{
    State,
    components::file_explorer::cd_to_path_or_home,
    components::hints::{render_hints, split_off_hints},
    components::sectioned_list::{
        ITEM_CHROME, Item, UNSELECTABLE, render_sectioned_list, uses_annotation,
    },
    helpers::{ellipsize_path, natural_cmp, wrap_index_offset},
    screens::Screen,
    titles::refresh_profile,
};

const HINTS: &[&[(&str, &str)]] = &[
    &[("Up/Down, J/K, Tab", "Navigate")],
    &[("Enter", "Select")],
    &[("Esc, Q", "Back")],
];

/// IWADs set in any profile, most used first.
pub fn collect_profile_iwads(state: &State) -> Vec<(String, usize)> {
    let mut uses: HashMap<&str, usize> = HashMap::new();
    for iwad in state.profiles.iter().filter_map(|p| p.iwad.as_deref()) {
        if !iwad.is_empty() {
            *uses.entry(iwad).or_default() += 1;
        }
    }
    let mut iwads: Vec<(String, usize)> = uses
        .into_iter()
        .map(|(iwad, n)| (iwad.to_owned(), n))
        .collect();
    iwads.sort_by(|(a, an), (b, bn)| bn.cmp(an).then_with(|| natural_cmp(a, b)));
    iwads
}

fn current_iwad(state: &State) -> Option<&String> {
    state
        .profiles
        .get(state.active_profile_idx)
        .and_then(|p| p.iwad.as_ref())
}

/// Goes straight to the file browser when no profile has an IWAD to pick from.
pub fn open_iwad_picker(state: &mut State) {
    state.profile_iwads = collect_profile_iwads(state);
    if state.profile_iwads.is_empty() {
        open_iwad_file_browser(state);
        return;
    }
    let current = current_iwad(state);
    state.active_iwad_idx = state
        .profile_iwads
        .iter()
        .position(|(iwad, _)| Some(iwad) == current)
        .unwrap_or(0);
    state.active_screen = Screen::IwadPicker;
}

fn open_iwad_file_browser(state: &mut State) {
    let start_path = current_iwad(state)
        .or(state.last_iwad_path.as_ref())
        .cloned();
    cd_to_path_or_home(
        &mut state.file_explorer,
        &mut state.file_explorer_path,
        start_path,
    );
    state.active_screen = Screen::IwadFileBrowser;
}

/// Where Esc in the IWAD file browser leads: the picker, unless it was skipped.
pub fn iwad_file_browser_back_screen(state: &State) -> Screen {
    if state.profile_iwads.is_empty() {
        Screen::Main
    } else {
        Screen::IwadPicker
    }
}

fn set_iwad(state: &mut State, iwad: String) {
    state.profiles[state.active_profile_idx].iwad = Some(iwad.clone());
    refresh_profile(state, state.active_profile_idx);
    state.last_iwad_path = Some(iwad);
    state.active_screen = Screen::Main;
}

pub fn render_iwad_picker_screen(state: &State, frame: &mut Frame) {
    let [main_area, hints_area] = split_off_hints(frame.area(), HINTS);
    render_hints(frame, hints_area, &state.theme, HINTS);
    let theme = &state.theme;

    let max_width = (main_area.width as usize).saturating_sub(ITEM_CHROME);
    let profile_items: Vec<Item> = state
        .profile_iwads
        .iter()
        .enumerate()
        .map(|(i, (iwad, uses))| {
            let annotation = uses_annotation(*uses).unwrap_or_default();
            let width = max_width.saturating_sub(annotation.chars().count());
            let style = if fs::exists(iwad).unwrap_or(false) {
                theme.file_secondary
            } else {
                theme.file_error
            };
            let line = Line::from(vec![
                ellipsize_path(iwad, width).set_style(style),
                annotation.set_style(theme.proton_annotation),
            ]);
            (i, line)
        })
        .collect();

    let sections = vec![
        (
            "IWAD",
            vec![(
                UNSELECTABLE,
                Line::from(vec![
                    "1: ".fg(theme.hotkey_fg),
                    "Select from file system".into(),
                ]),
            )],
        ),
        ("Select from existing profiles", profile_items),
    ];
    render_sectioned_list(frame, main_area, theme, sections, state.active_iwad_idx);
}

pub fn handle_iwad_picker_event(event: &Event, state: &mut State) {
    let Event::Key(k) = event else { return };
    if k.kind != KeyEventKind::Press {
        return;
    }
    let total = state.profile_iwads.len();
    match k.code {
        KeyCode::Char('q') | KeyCode::Esc => {
            state.active_screen = Screen::Main;
        }
        KeyCode::Char('1') => open_iwad_file_browser(state),
        KeyCode::Enter => {
            if let Some((iwad, _)) = state.profile_iwads.get(state.active_iwad_idx) {
                let iwad = iwad.clone();
                set_iwad(state, iwad);
            }
        }
        KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => {
            state.active_iwad_idx = wrap_index_offset(state.active_iwad_idx, -1, total);
        }
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
            state.active_iwad_idx = wrap_index_offset(state.active_iwad_idx, 1, total);
        }
        _ => {}
    }
}
