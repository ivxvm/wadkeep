use crossterm::event::{Event, KeyCode, KeyEventKind};
use ratatui::{
    Frame,
    style::{Styled, Stylize},
    text::Line,
};
use std::collections::HashMap;

use crate::{
    State,
    components::file_explorer::cd_to_path_or_home,
    components::hints::{render_hints, split_off_hints},
    components::sectioned_list::{
        ITEM_CHROME, Item, UNSELECTABLE, render_sectioned_list, uses_annotation,
    },
    helpers::{natural_cmp, wrap_index_offset},
    screens::Screen,
    sourceport::{FlatpakApp, Sourceport, find_installed_flatpak_apps, flatpak_label},
};

const HINTS: &[&[(&str, &str)]] = &[
    &[("Up/Down, J/K, Tab", "Navigate")],
    &[("Enter", "Select")],
    &[("Esc, Q", "Back")],
];

/// Sourceports set in any profile, most used first.
pub fn collect_profile_sourceports(state: &State) -> Vec<(Sourceport, usize)> {
    let mut uses: HashMap<&Sourceport, usize> = HashMap::new();
    for sp in state.profiles.iter().filter_map(|p| p.sourceport.as_ref()) {
        if !sp.to_string().is_empty() {
            *uses.entry(sp).or_default() += 1;
        }
    }
    let mut sourceports: Vec<(Sourceport, usize)> =
        uses.into_iter().map(|(sp, n)| (sp.clone(), n)).collect();
    sourceports.sort_by(|(a, an), (b, bn)| {
        bn.cmp(an)
            .then_with(|| natural_cmp(&a.to_string(), &b.to_string()))
    });
    sourceports
}

fn current_sourceport(state: &State) -> Option<&Sourceport> {
    state
        .profiles
        .get(state.active_profile_idx)
        .and_then(|p| p.sourceport.as_ref())
}

/// Also turns Proton off if the new sourceport has no use for it.
pub fn set_sourceport(state: &mut State, sourceport: Sourceport) {
    let profile = &mut state.profiles[state.active_profile_idx];
    if !sourceport.is_windows_executable() {
        profile.umu_protonpath = None;
    }
    profile.sourceport = Some(sourceport.clone());
    state.last_sourceport = Some(sourceport);
    state.active_screen = Screen::Main;
}

pub fn open_sourceport_picker(state: &mut State) {
    state.profile_sourceports = collect_profile_sourceports(state);
    let current = current_sourceport(state);
    state.active_sourceport_idx = state
        .profile_sourceports
        .iter()
        .position(|(sp, _)| Some(sp) == current)
        .unwrap_or(0);
    state.active_screen = Screen::SourceportPicker;
}

fn open_sourceport_file_browser(state: &mut State) {
    // Flatpaks have no path, so the first executable among these
    let profile_sourceports = collect_profile_sourceports(state);
    let start_path = (current_sourceport(state).into_iter())
        .chain(&state.last_sourceport)
        .chain(profile_sourceports.iter().map(|(sp, _)| sp))
        .find_map(Sourceport::executable_path)
        .map(String::from);
    cd_to_path_or_home(
        &mut state.file_explorer,
        &mut state.file_explorer_path,
        start_path,
    );
    state.active_screen = Screen::SourceportFileBrowser;
}

fn open_flatpak_picker(state: &mut State) {
    state.flatpak_apps = find_installed_flatpak_apps();
    let current = current_sourceport(state);
    state.active_flatpak_idx = state
        .flatpak_apps
        .iter()
        .position(|app| Some(&app.to_sourceport()) == current)
        .unwrap_or(0);
    state.active_screen = Screen::FlatpakPicker;
}

pub fn render_sourceport_picker_screen(state: &State, frame: &mut Frame) {
    let [main_area, hints_area] = split_off_hints(frame.area(), HINTS);
    render_hints(frame, hints_area, &state.theme, HINTS);
    let theme = &state.theme;

    let max_width = (main_area.width as usize).saturating_sub(ITEM_CHROME);
    let profile_items: Vec<Item> = state
        .profile_sourceports
        .iter()
        .enumerate()
        .map(|(i, (sp, uses))| {
            let line = sp.line(theme, max_width, uses_annotation(*uses));
            (i, line)
        })
        .collect();

    let hotkey_item = |key: &'static str, label: &'static str| {
        let line = Line::from(vec![format!("{key}: ").fg(theme.hotkey_fg), label.into()]);
        (UNSELECTABLE, line)
    };
    let sections = vec![
        (
            "Sourceport",
            vec![
                hotkey_item("1", "Select from file system"),
                hotkey_item("2", "Select from flatpak"),
            ],
        ),
        ("Select from existing profiles", profile_items),
    ];
    render_sectioned_list(
        frame,
        main_area,
        theme,
        sections,
        state.active_sourceport_idx,
    );
}

pub fn handle_sourceport_picker_event(event: &Event, state: &mut State) {
    let Event::Key(k) = event else { return };
    if k.kind != KeyEventKind::Press {
        return;
    }
    let total = state.profile_sourceports.len();
    match k.code {
        KeyCode::Char('q') | KeyCode::Esc => {
            state.active_screen = Screen::Main;
        }
        KeyCode::Char('1') => open_sourceport_file_browser(state),
        KeyCode::Char('2') => open_flatpak_picker(state),
        KeyCode::Enter => {
            if let Some((sourceport, _)) =
                state.profile_sourceports.get(state.active_sourceport_idx)
            {
                let sourceport = sourceport.clone();
                set_sourceport(state, sourceport);
            }
        }
        KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => {
            handle_nav(&mut state.active_sourceport_idx, total, -1)
        }
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
            handle_nav(&mut state.active_sourceport_idx, total, 1)
        }
        _ => {}
    }
}

pub fn render_flatpak_picker_screen(state: &State, frame: &mut Frame) {
    let [main_area, hints_area] = split_off_hints(frame.area(), HINTS);
    render_hints(frame, hints_area, &state.theme, HINTS);
    let theme = &state.theme;

    let app_line = |app: &FlatpakApp| {
        let (text, id) = flatpak_label(&app.id, Some(&app.name), app.command.as_deref());
        Line::from(vec![
            text.set_style(theme.sourceport),
            id.set_style(theme.proton_annotation),
        ])
    };
    let (mut sourceports, mut others) = (Vec::new(), Vec::new());
    for (i, app) in state.flatpak_apps.iter().enumerate() {
        let section = if app.is_known_sourceport() {
            &mut sourceports
        } else {
            &mut others
        };
        section.push((i, app_line(app)));
    }
    let sections = if state.flatpak_apps.is_empty() {
        vec![(
            "Flatpak",
            vec![(
                UNSELECTABLE,
                Line::from("No flatpak apps found".set_style(theme.placeholder)),
            )],
        )]
    } else {
        let others_label = if sourceports.is_empty() {
            "Flatpak"
        } else {
            "Other"
        };
        vec![("Known sourceports", sourceports), (others_label, others)]
    };
    render_sectioned_list(frame, main_area, theme, sections, state.active_flatpak_idx);
}

pub fn handle_flatpak_picker_event(event: &Event, state: &mut State) {
    let Event::Key(k) = event else { return };
    if k.kind != KeyEventKind::Press {
        return;
    }
    let total = state.flatpak_apps.len();
    match k.code {
        KeyCode::Char('q') | KeyCode::Esc => {
            state.active_screen = Screen::SourceportPicker;
        }
        KeyCode::Enter => {
            if let Some(app) = state.flatpak_apps.get(state.active_flatpak_idx) {
                let sourceport = app.to_sourceport();
                set_sourceport(state, sourceport);
            }
        }
        KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => {
            handle_nav(&mut state.active_flatpak_idx, total, -1)
        }
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
            handle_nav(&mut state.active_flatpak_idx, total, 1)
        }
        _ => {}
    }
}

fn handle_nav(idx: &mut usize, total: usize, offset: i32) {
    if total > 0 {
        *idx = wrap_index_offset(*idx, offset, total);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proton_stays_only_with_windows_executables() {
        let exe = |path: &str| Sourceport::Executable(path.into());
        let flatpak = Sourceport::Flatpak {
            flatpak: "org.zdoom.UZDoom".into(),
            name: None,
            command: None,
        };
        for (sourceport, keeps_proton) in [
            (exe("/games/nugget-doom.EXE"), true),
            (exe("/games/dsda-doom-0.30.2-linux-x86_64.appimage"), false),
            (exe("/usr/bin/woof"), false),
            (flatpak, false),
        ] {
            let mut state = State {
                profiles: vec![crate::profile::Profile {
                    umu_protonpath: Some("UMU-Latest".into()),
                    ..Default::default()
                }],
                ..Default::default()
            };
            set_sourceport(&mut state, sourceport.clone());
            let has_proton = state.profiles[0].umu_protonpath.is_some();
            assert_eq!(has_proton, keeps_proton, "{sourceport:?}");
        }
    }
}
