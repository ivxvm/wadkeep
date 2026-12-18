use crossterm::event::{Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout, Position,
    },
    style::Styled,
    text::Line,
    widgets::{Block, HighlightSpacing, List, ListState, Padding},
};
use std::path::Path;

use crate::{
    State,
    components::hints::{border_hints, render_hints, split_off_hints},
    helpers::wrap_index_offset,
    map_names::read_map_names,
    profile::{Profile, WarpTo},
    screens::Screen,
    screens::main_layout::SECTION_CHROME,
    screens::main_screen::{Run, run_active_profile},
    warp::{MAX_INPUT_LEN, SKILLS, skill_name},
};

/// Reads the maps and their names once, as the screen opens.
pub fn open_warp_screen(state: &mut State) {
    let Some(profile) = state.profiles.get(state.active_profile_idx) else {
        return;
    };
    let (source, maps) = profile.warp_maps();
    state.warp_maps_source = source.map(String::from);
    state.warp_maps = maps;
    state.warp_map_names = read_map_names(profile.iwad.as_deref(), &profile.files);
    state.active_screen = Screen::Warp;
}

/// "MAP15 - Industrial Zone", or just "MAP15" without a known name.
fn map_label(state: &State, map: &str) -> String {
    match state.warp_map_names.get(map) {
        Some(name) => format!("{map} - {name}"),
        None => map.to_string(),
    }
}

fn skill_label(profile: &Profile, skill: u8) -> String {
    match skill_name(skill, profile.iwad.as_deref()) {
        Some(name) => format!("{skill}: {name}"),
        None => skill.to_string(),
    }
}

/// The typed map if the list has it, or the first one when nothing is typed.
fn selected_map(state: &State, profile: &Profile) -> Option<String> {
    if profile.warp.input.is_empty() {
        return state.warp_maps.first().cloned();
    }
    (profile.warp.map(&state.warp_maps)).filter(|map| state.warp_maps.contains(map))
}

pub fn render_warp_screen(state: &State, frame: &mut Frame) {
    let profile = &state.profiles[state.active_profile_idx];
    let hints: &[&[(&str, &str)]] = &[
        &[("Up/Down", "Navigate")],
        &[("0-9", "Type Map"), ("Backspace", "Erase")],
        &[("Enter", "Warp")],
        &[("Esc, Q", "Back")],
    ];
    let [main_area, hints_area] = split_off_hints(frame.area(), hints);
    render_hints(frame, hints_area, &state.theme, hints);

    let input = &profile.warp.input;
    let placeholder_line = {
        let mut spans = vec!["Type a map number".set_style(state.theme.placeholder)];
        if let Some(first) = state.warp_maps.first() {
            let label = map_label(state, first);
            spans.push(format!("  {label}").set_style(state.theme.file_secondary));
        }
        Line::from(spans)
    };
    // Fits whatever the map field may show, so the skill field doesn't resize while typing
    let longest_label = (state.warp_maps.iter())
        .map(|m| map_label(state, m).chars().count())
        .max()
        .unwrap_or(0);
    let map_width = (placeholder_line.width())
        .max(MAX_INPUT_LEN + 2 + longest_label)
        .max(MAX_INPUT_LEN + "  MAP99 not found".len()) as u16
        + SECTION_CHROME;
    let map_line = if input.is_empty() {
        placeholder_line
    } else {
        let (text, style) = match profile.warp.map(&state.warp_maps) {
            Some(map) if state.warp_maps.contains(&map) => {
                (map_label(state, &map), state.theme.file_secondary)
            }
            Some(map) => (format!("{map} not found"), state.theme.file_error),
            None => ("No such map".to_string(), state.theme.file_error),
        };
        Line::from(vec![
            input.as_str().set_style(state.theme.option_primary),
            format!("  {text}").set_style(style),
        ])
    };

    let skill_hints = [("[", "Prev"), ("]", "Next")];
    // Fits every skill's label, so the field doesn't resize as it changes, and the hints,
    // with room to spare; it gives way first when the map field needs the room
    let hints_width = border_hints(&state.theme, &skill_hints, None, u16::MAX).width() as u16 + 2;
    let label_width = SKILLS
        .map(|s| skill_label(profile, s).chars().count() as u16)
        .max()
        .unwrap_or(0)
        + SECTION_CHROME;
    let [fields_area, maps_area] = Layout::vertical([Length(5), Fill(1)]).areas(main_area);
    let skill_width = ((label_width.max(hints_width) + 4) * 3 / 2)
        .min(fields_area.width.saturating_sub(map_width));
    // Too narrow to show even a border with something inside
    let skill_width = if skill_width > SECTION_CHROME {
        skill_width
    } else {
        0
    };
    let [map_area, skill_area] =
        Layout::horizontal([Fill(1), Length(skill_width)]).areas(fields_area);

    let map_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Map ".set_style(state.theme.block_header));
    let map_inner_area = map_block.inner(map_area);
    frame.render_widget(map_block, map_area);
    frame.render_widget(map_line, map_inner_area);
    frame.set_cursor_position(Position::new(
        map_inner_area.x + input.chars().count() as u16,
        map_inner_area.y,
    ));

    let skill_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Skill ".set_style(state.theme.block_header))
        .title_bottom(border_hints(
            &state.theme,
            &skill_hints,
            None,
            skill_area.width,
        ));
    let skill_inner_area = skill_block.inner(skill_area);
    frame.render_widget(skill_block, skill_area);
    frame.render_widget(
        skill_label(profile, profile.warp.skill).set_style(state.theme.option_primary),
        skill_inner_area,
    );

    let source_name = (state.warp_maps_source.as_deref())
        .and_then(|s| Path::new(s).file_name())
        .map(|n| n.to_string_lossy().into_owned());
    let maps_title = match &source_name {
        Some(name) => format!(" Maps: {name} "),
        None => " Maps ".to_string(),
    };
    let maps_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(maps_title.set_style(state.theme.block_header));
    let maps_inner_area = maps_block.inner(maps_area);
    frame.render_widget(maps_block, maps_area);
    if state.warp_maps.is_empty() {
        frame.render_widget(
            "No maps found".set_style(state.theme.placeholder),
            maps_inner_area,
        );
        return;
    }
    let selected_idx =
        selected_map(state, profile).and_then(|map| state.warp_maps.iter().position(|m| *m == map));
    // Names line up after the longest lump name, e.g. MAP15 beside E1M5
    let lump_width = state.warp_maps.iter().map(String::len).max().unwrap_or(0);
    let maps_list = List::new(state.warp_maps.iter().map(
        |map| match state.warp_map_names.get(map) {
            Some(name) => format!("{map:lump_width$} - {name}"),
            None => map.clone(),
        },
    ))
    .style(state.theme.profile_secondary)
    .highlight_style(state.theme.profile_primary)
    .highlight_symbol("> ")
    // Keeps the list from shifting when no map is selected
    .highlight_spacing(HighlightSpacing::Always);
    let mut list_state = ListState::default().with_selected(selected_idx);
    frame.render_stateful_widget(maps_list, maps_inner_area, &mut list_state);
}

pub fn handle_warp_screen_event(event: &Event, state: &mut State, terminal: &mut DefaultTerminal) {
    let Event::Key(k) = event else {
        return;
    };
    if k.kind != KeyEventKind::Press {
        return;
    }
    let Some(profile) = state.profiles.get_mut(state.active_profile_idx) else {
        return;
    };
    let warp = &mut profile.warp;
    match k.code {
        KeyCode::Esc | KeyCode::Char('q') => state.active_screen = Screen::Main,
        KeyCode::Char(c) if c.is_ascii_digit() => warp.type_digit(c),
        KeyCode::Up | KeyCode::Down if !state.warp_maps.is_empty() => {
            let count = state.warp_maps.len();
            let current = selected_map(state, &state.profiles[state.active_profile_idx])
                .and_then(|map| state.warp_maps.iter().position(|m| *m == map));
            let idx = match (current, k.code) {
                (Some(i), KeyCode::Up) => wrap_index_offset(i, -1, count),
                (Some(i), _) => wrap_index_offset(i, 1, count),
                // From a map that isn't listed, Up goes to the last one
                (None, KeyCode::Up) => count - 1,
                (None, _) => 0,
            };
            let map = state.warp_maps[idx].clone();
            state.profiles[state.active_profile_idx].warp.select(&map);
        }
        KeyCode::Backspace => {
            warp.input.pop();
        }
        KeyCode::Char('[') => {
            warp.skill = match warp.skill.saturating_sub(1) {
                s if SKILLS.contains(&s) => s,
                _ => *SKILLS.end(),
            };
        }
        KeyCode::Char(']') => {
            warp.skill = match warp.skill + 1 {
                s if SKILLS.contains(&s) => s,
                _ => *SKILLS.start(),
            };
        }
        KeyCode::Enter => {
            if let Some(map) = selected_map(state, &state.profiles[state.active_profile_idx]) {
                let skill = state.profiles[state.active_profile_idx].warp.skill;
                let warp = WarpTo { map: &map, skill };
                run_active_profile(state, terminal, Run::Warp(warp));
                state.active_screen = Screen::Main;
            }
        }
        _ => {}
    }
}
