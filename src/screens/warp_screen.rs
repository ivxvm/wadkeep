use crossterm::event::{Event, KeyCode, KeyEventKind};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout, Position, Rect,
    },
    style::Styled,
    text::{Line, Span},
    widgets::{Block, HighlightSpacing, List, ListState, Padding},
};
use std::{path::Path, process::Command};

use crate::{
    State,
    components::hints::{render_hints, split_off_hints},
    components::text_input::TEXT_INPUT_HINTS,
    demos::demo_maps,
    helpers::wrap_index_offset,
    launch::{Run, run_active_profile},
    levelstat::{LevelstatSession, fitting_sessions, levelstat_map},
    mapstats::{read_counted_things, read_map_stats},
    maptexts::read_map_texts,
    profile::{Launch, Profile},
    screens::Screen,
    screens::commandline::{
        NEEDS_SOURCEPORT_AND_IWAD, commandline_input, commandline_prefix, copy_commandline,
        edit_extra_args, handle_extra_args_key, render_commandline,
    },
    screens::demo_options::{demo_option_count, handle_demo_option_key, render_demo_options},
    screens::levelstat_screen::levelstat_lines,
    screens::main_layout::{LEVELSTAT_MIN_HEIGHT, SECTION_CHROME, SHRUNK_MIN_HEIGHT},
    screens::main_screen::{demo_line, total_title},
    warp::has_episodes,
};

const SELECT_MAP: &str = "Select a map first";
const MAP_HEIGHT: u16 = 1 + SECTION_CHROME;
const MAP_INFO_HEIGHT: u16 = 4 + SECTION_CHROME;

/// Reads the maps and what is shown about them once, as the screen opens, except for totals.
pub fn open_warp_screen(state: &mut State) {
    let Some(profile) = state.profiles.get(state.active_profile_idx) else {
        return;
    };
    let (source, maps) = profile.warp_maps();
    let has_episodes = has_episodes(&maps);
    let personal_demos = profile.personal_demos.iter().map(|demo| {
        let mut maps = demo_maps(Path::new(&demo.path), has_episodes);
        maps.extend(
            (profile.demo_levelstat(demo).unwrap_or_default().iter())
                .filter_map(|l| levelstat_map(l))
                .map(String::from),
        );
        (demo.path.clone(), maps)
    });
    let external_demos = (profile.external_demos.iter())
        .map(|path| (path.clone(), demo_maps(Path::new(path), has_episodes)));
    state.warp_demo_maps = personal_demos.chain(external_demos).collect();
    state.warp_maps_source = source.map(String::from);
    state.warp_maps = maps;
    let texts = read_map_texts(profile.iwad.as_deref(), &profile.files);
    state.warp_counted_things = read_counted_things(
        profile.iwad.as_deref(),
        &texts,
        &profile.extra_args_list(),
        (profile.sourceport.as_ref()).is_some_and(|s| s.is_zdoom_based()),
    );
    state.warp_map_stats.clear();
    state.warp_map_names = texts.names;
    state.warp_map_pars = texts.pars;
    state.active_screen = Screen::Warp;
    load_selected_map_stats(state);
}

/// Totals are read for one map at a time, as unpacking all maps of a pk3 takes seconds.
fn load_selected_map_stats(state: &mut State) {
    let profile = &state.profiles[state.active_profile_idx];
    let Some(map) = selected_map(state, profile) else {
        return;
    };
    if state.warp_map_stats.contains_key(&map) {
        return;
    }
    let stats = (state.warp_counted_things.as_ref())
        .and_then(|c| read_map_stats(profile.iwad.as_deref(), &profile.files, &map, c));
    state.warp_map_stats.insert(map, stats);
}

/// "MAP15 - Industrial Zone", or just "MAP15" without a known name.
fn map_label(state: &State, map: &str) -> String {
    match state.warp_map_names.get(map) {
        Some(name) => format!("{map} - {name}"),
        None => map.to_string(),
    }
}

/// The typed map if the list has it, or the first one when nothing is typed.
fn selected_map(state: &State, profile: &Profile) -> Option<String> {
    if profile.warp.input.is_empty() {
        return state.warp_maps.first().cloned();
    }
    (profile.warp.map(&state.warp_maps)).filter(|map| state.warp_maps.contains(map))
}

/// The profile's commandline that warps to the selected map, `None` if it can't be run.
fn warp_cmd(state: &State, profile: &Profile, include_extra: bool) -> Option<Command> {
    let map = selected_map(state, profile)?;
    let launch = Launch::Warp {
        map: &map,
        record: profile.recording,
    };
    profile.build_cmd(&state.profiles_dir, include_extra, launch)
}

/// Sessions in which `map` was completed, latest first, with only its lines.
fn map_sessions(profile: &Profile, map: &str) -> Vec<LevelstatSession> {
    (profile.levelstats.iter())
        .map(|session| LevelstatSession {
            started_at: session.started_at,
            lines: (session.lines.iter())
                .filter(|l| levelstat_map(l) == Some(map))
                .cloned()
                .collect(),
        })
        .filter(|session| !session.lines.is_empty())
        .collect()
}

/// Paths of the demos containing `map`, and whether each is external: personal ones newest
/// first, then external ones.
fn map_demos<'a>(state: &State, profile: &'a Profile, map: &str) -> Vec<(&'a str, bool)> {
    let personal = (profile.personal_demos.iter().rev()).map(|d| (d.path.as_str(), false));
    let external = (profile.external_demos.iter()).map(|path| (path.as_str(), true));
    (personal.chain(external))
        .filter(|(path, _)| (state.warp_demo_maps.get(*path)).is_some_and(|m| m.contains(map)))
        .collect()
}

/// "2 levelstats  3 demos" by map, aligned in columns, with blanks for zeros. A column
/// without any is left out.
fn map_columns(state: &State, profile: &Profile) -> Vec<[String; 2]> {
    let counts = |map: &String| {
        [
            match profile.supports_levelstat() {
                true => map_sessions(profile, map).len(),
                false => 0,
            },
            match profile.supports_demos() {
                true => map_demos(state, profile, map).len(),
                false => 0,
            },
        ]
    };
    let counts: Vec<[usize; 2]> = state.warp_maps.iter().map(counts).collect();
    let column = |idx: usize, name: &str| -> Vec<String> {
        let digits = (counts.iter().map(|c| c[idx].to_string().len())).max();
        let digits = digits.unwrap_or(0);
        let texts: Vec<String> = (counts.iter())
            .map(|c| match c[idx] {
                0 => String::new(),
                1 => format!("{:>digits$} {name}", 1),
                n => format!("{n:>digits$} {name}s"),
            })
            .collect();
        let width = texts.iter().map(String::len).max().unwrap_or(0);
        texts.iter().map(|t| format!("{t:width$}")).collect()
    };
    (column(0, "levelstat").into_iter())
        .zip(column(1, "demo"))
        .map(|(levelstats, demos)| [levelstats, demos])
        .collect()
}

struct WarpLayout {
    map_area: Rect,
    maps_area: Rect,
    /// Empty, like `options_area`, without room for it
    map_info_area: Rect,
    /// `None` if not requested, or without room for it
    levelstat_area: Option<Rect>,
    demos_area: Option<Rect>,
    commandline_area: Rect,
    options_area: Rect,
    /// Base commandline is shown as "..." so that extra args fit
    commandline_collapsed: bool,
}

/// Map field across the top, maps below it on the left; map info, levelstat, demos, commandline
/// and options stacked on the right. Levelstat and demos split the spare height, which goes to
/// the commandline without them. For lack of room the base commandline collapses first, then
/// demos are hidden, then levelstat, then map info, then options shrink and hide.
/// `commandline_height` is as in `MainLayout::build`.
fn warp_layout(
    area: Rect,
    with_levelstat: bool,
    with_demos: bool,
    max_options_height: u16,
    commandline_height: impl Fn(u16, bool) -> u16,
) -> WarpLayout {
    let [map_area, below_map] = Layout::vertical([Length(MAP_HEIGHT), Fill(1)]).areas(area);
    let [maps_area, details_area] = Layout::horizontal([Fill(1); 2]).areas(below_map);
    let full_height = commandline_height(details_area.width, false);
    let collapsed_height = commandline_height(details_area.width, true);
    let room = details_area.height;
    let map_info_height = match collapsed_height + max_options_height + MAP_INFO_HEIGHT <= room {
        true => MAP_INFO_HEIGHT,
        false => 0,
    };
    let options_height = match room.saturating_sub(map_info_height + collapsed_height) {
        h if h >= SHRUNK_MIN_HEIGHT => h.min(max_options_height),
        _ => 0,
    };
    // For levelstat, demos and the commandline
    let rest = room - map_info_height - options_height;
    let lists_room = rest.saturating_sub(collapsed_height);
    let levelstat_min = match with_levelstat && lists_room >= LEVELSTAT_MIN_HEIGHT {
        true => LEVELSTAT_MIN_HEIGHT,
        false => 0,
    };
    let demos_min = match with_demos && lists_room >= levelstat_min + SHRUNK_MIN_HEIGHT {
        true => SHRUNK_MIN_HEIGHT,
        false => 0,
    };
    let commandline_height = match (levelstat_min + demos_min, rest.checked_sub(full_height)) {
        (0, _) => rest,
        (lists_min, Some(left)) if left >= lists_min => full_height,
        _ => collapsed_height,
    };
    let lists_height = rest - commandline_height;
    let demos_height = match (levelstat_min, demos_min) {
        (_, 0) => 0,
        (0, _) => lists_height,
        _ => (lists_height / 2)
            .max(demos_min)
            .min(lists_height - levelstat_min),
    };
    let [
        map_info_area,
        levelstat_area,
        demos_area,
        commandline_area,
        options_area,
    ] = Layout::vertical([
        Length(map_info_height),
        Length(lists_height - demos_height),
        Length(demos_height),
        Fill(1),
        Length(options_height),
    ])
    .areas(details_area);
    WarpLayout {
        map_area,
        maps_area,
        map_info_area,
        levelstat_area: (levelstat_min > 0).then_some(levelstat_area),
        demos_area: (demos_min > 0).then_some(demos_area),
        commandline_area,
        options_area,
        commandline_collapsed: full_height > commandline_area.height,
    }
}

pub fn render_warp_screen(state: &State, frame: &mut Frame) {
    let profile = &state.profiles[state.active_profile_idx];
    let is_editing = state.extra_args_input.is_some();
    let hints: &[&[(&str, &str)]] = match is_editing {
        true => TEXT_INPUT_HINTS,
        false => &[
            &[("Up/Down", "Navigate")],
            &[("0-9", "Type Map"), ("Backspace", "Erase")],
            &[("Enter", "Warp")],
            &[("Esc, Q", "Back")],
        ],
    };
    let [main_area, hints_area] = split_off_hints(frame.area(), hints);
    render_hints(frame, hints_area, &state.theme, hints);

    let base_commandline = warp_cmd(state, profile, false).map(|c| format!("{c:?}"));
    let placeholder = match profile.sourceport.is_some() && profile.iwad.is_some() {
        true => SELECT_MAP,
        false => NEEDS_SOURCEPORT_AND_IWAD,
    };
    let prefix = |collapsed| {
        commandline_prefix(
            &state.theme,
            base_commandline.as_deref(),
            placeholder,
            collapsed,
        )
    };
    let commandline_input = commandline_input(state, Some(profile));
    let WarpLayout {
        map_area,
        maps_area,
        map_info_area,
        levelstat_area,
        demos_area,
        commandline_area,
        options_area,
        commandline_collapsed,
    } = warp_layout(
        main_area,
        profile.supports_levelstat(),
        profile.supports_demos(),
        demo_option_count(profile) + SECTION_CHROME,
        |width, collapsed| {
            let inner_width = width.saturating_sub(SECTION_CHROME);
            commandline_input.height(&prefix(collapsed), inner_width) + SECTION_CHROME
        },
    );
    render_map_info(state, frame, map_info_area, profile);
    if let Some(levelstat_area) = levelstat_area {
        render_map_levelstat(state, frame, levelstat_area, profile);
    }
    if let Some(demos_area) = demos_area {
        render_map_demos(state, frame, demos_area, profile);
    }
    render_commandline(
        state,
        frame,
        commandline_area,
        &prefix(commandline_collapsed),
        &commandline_input,
        is_editing,
    );
    render_demo_options(state, frame, options_area, profile);

    let input = &profile.warp.input;
    let placeholder_line = {
        let mut spans = vec!["Type a map number".set_style(state.theme.placeholder)];
        if let Some(first) = state.warp_maps.first() {
            let label = map_label(state, first);
            spans.push(format!("  {label}").set_style(state.theme.file_primary));
        }
        Line::from(spans)
    };
    let map_line = if input.is_empty() {
        placeholder_line
    } else {
        let (text, style) = match profile.warp.map(&state.warp_maps) {
            Some(map) if state.warp_maps.contains(&map) => {
                (map_label(state, &map), state.theme.file_primary)
            }
            Some(map) => (format!("{map} not found"), state.theme.file_error),
            None => ("No such map".to_string(), state.theme.file_error),
        };
        Line::from(vec![
            input.as_str().set_style(state.theme.option_primary),
            format!("  {text}").set_style(style),
        ])
    };

    let map_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Map ".set_style(state.theme.block_header));
    let map_inner_area = map_block.inner(map_area);
    frame.render_widget(map_block, map_area);
    frame.render_widget(map_line, map_inner_area);
    if !is_editing {
        frame.set_cursor_position(Position::new(
            map_inner_area.x + input.chars().count() as u16,
            map_inner_area.y,
        ));
    }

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
    let labels: Vec<String> = (state.warp_maps.iter())
        .map(|map| match state.warp_map_names.get(map) {
            Some(name) => format!("{map:lump_width$} - {name}"),
            None => map.clone(),
        })
        .collect();
    const HIGHLIGHT_SYMBOL: &str = "> ";
    let maps_list = List::new(labels.iter().map(String::as_str))
        .style(state.theme.profile_secondary)
        .highlight_style(state.theme.profile_primary)
        .highlight_symbol(HIGHLIGHT_SYMBOL)
        // Keeps the list from shifting when no map is selected
        .highlight_spacing(HighlightSpacing::Always);
    let mut list_state = ListState::default().with_selected(selected_idx);
    frame.render_stateful_widget(maps_list, maps_inner_area, &mut list_state);

    // Drawn over the list, as its highlight style would replace the columns' color
    let columns = map_columns(state, profile);
    // From the most columns to the fewest, each as text by row
    let column_sets: [Vec<String>; 2] = [
        (columns.iter())
            .map(
                |[levelstats, demos]| match levelstats.is_empty() || demos.is_empty() {
                    true => format!("{levelstats}{demos}"),
                    false => format!("{levelstats}  {demos}"),
                },
            )
            .collect(),
        columns
            .into_iter()
            .map(|[levelstats, _]| levelstats)
            .collect(),
    ];
    let fits = |(label, text): (&String, &String)| {
        const GAP: usize = 2;
        let text = text.trim_start();
        text.is_empty()
            || HIGHLIGHT_SYMBOL.len() + Span::raw(label).width() + GAP + text.len()
                <= maps_inner_area.width as usize
    };
    let fitting = (column_sets.iter()).find(|texts| labels.iter().zip(*texts).all(fits));
    let shown = fitting.into_iter().flatten().skip(list_state.offset());
    for (text, row_area) in shown.zip(maps_inner_area.rows()) {
        // Leading blanks would erase the end of a long name
        let line = Line::from(text.trim_start().set_style(state.theme.placeholder));
        frame.render_widget(line.right_aligned(), row_area);
    }
}

fn render_map_levelstat(state: &State, frame: &mut Frame, area: Rect, profile: &Profile) {
    let map = selected_map(state, profile);
    let sessions = (map.as_ref()).map_or_else(Vec::new, |map| map_sessions(profile, map));
    let shown = fitting_sessions(
        &sessions,
        area.height.saturating_sub(SECTION_CHROME) as usize,
    );
    let lines = (sessions[..shown].iter())
        .flat_map(|s| levelstat_lines(&state.theme, s))
        .collect();
    let placeholder = match map {
        Some(_) => "Map not completed yet",
        None => SELECT_MAP,
    };
    render_map_list(
        state,
        frame,
        area,
        " Levelstat ",
        sessions.len(),
        lines,
        placeholder,
    );
}

fn render_map_demos(state: &State, frame: &mut Frame, area: Rect, profile: &Profile) {
    let map = selected_map(state, profile);
    let demos = (map.as_ref()).map_or_else(Vec::new, |map| map_demos(state, profile, map));
    let lines = (demos.iter())
        .map(|(path, is_external)| demo_line(&state.theme, path, *is_external))
        .collect();
    let placeholder = match map {
        Some(_) => "No demos of this map",
        None => SELECT_MAP,
    };
    render_map_list(
        state,
        frame,
        area,
        " Demos ",
        demos.len(),
        lines,
        placeholder,
    );
}

/// `total` counts entries, including those left out of `lines` for lack of room.
fn render_map_list(
    state: &State,
    frame: &mut Frame,
    area: Rect,
    title: &str,
    total: usize,
    lines: Vec<Line>,
    placeholder: &str,
) {
    let block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(title.set_style(state.theme.block_header))
        .title(total_title(&state.theme, total));
    let inner_area = block.inner(area);
    frame.render_widget(block, area);
    match total {
        0 => frame.render_widget(placeholder.set_style(state.theme.placeholder), inner_area),
        _ => frame.render_widget(List::new(lines), inner_area),
    }
}

/// Totals of the selected map on the skill a warp would use, "-" for what isn't known.
fn render_map_info(state: &State, frame: &mut Frame, area: Rect, profile: &Profile) {
    let map = selected_map(state, profile);
    let stats = map
        .as_ref()
        .and_then(|m| state.warp_map_stats.get(m)?.as_ref());
    let par = map.as_ref().and_then(|m| state.warp_map_pars.get(m));
    let skill = profile.warp_skill();
    let line = |label: &'static str, value: Option<String>| {
        let value = match value {
            Some(value) => value.set_style(state.theme.option_primary),
            None => "-".set_style(state.theme.placeholder),
        };
        Line::from(vec![label.into(), value])
    };
    let lines = vec![
        line("Monsters: ", stats.map(|s| s.monsters(skill).to_string())),
        line("Items:    ", stats.map(|s| s.items(skill).to_string())),
        line("Secrets:  ", stats.map(|s| s.secrets(skill).to_string())),
        line(
            "Par time: ",
            par.map(|s| format!("{}:{:02}", s / 60, s % 60)),
        ),
    ];
    let block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Map info ".set_style(state.theme.block_header));
    let inner_area = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(List::new(lines), inner_area);
}

pub fn handle_warp_screen_event(event: &Event, state: &mut State, terminal: &mut DefaultTerminal) {
    handle_key(event, state, terminal);
    if matches!(state.active_screen, Screen::Warp) {
        load_selected_map_stats(state);
    }
}

fn handle_key(event: &Event, state: &mut State, terminal: &mut DefaultTerminal) {
    let Event::Key(k) = event else {
        return;
    };
    if k.kind != KeyEventKind::Press {
        return;
    }
    if state.extra_args_input.is_some() {
        handle_extra_args_key(k, state);
        return;
    }
    let Some(profile) = state.profiles.get_mut(state.active_profile_idx) else {
        return;
    };
    if handle_demo_option_key(k, profile) {
        return;
    }
    let warp = &mut profile.warp;
    match k.code {
        KeyCode::Esc | KeyCode::Char('q') => state.active_screen = Screen::Main,
        KeyCode::Char(c) if c.is_ascii_digit() => warp.type_digit(c, &state.warp_maps),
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
        KeyCode::Backspace => warp.erase(),
        KeyCode::Char('e') => edit_extra_args(state),
        KeyCode::Char('c') => {
            if let Some(cmd) = warp_cmd(state, &state.profiles[state.active_profile_idx], true) {
                copy_commandline(state, &cmd);
            }
        }
        KeyCode::Enter => {
            if let Some(map) = selected_map(state, &state.profiles[state.active_profile_idx]) {
                run_active_profile(state, terminal, Run::Warp(&map));
                state.active_screen = Screen::Main;
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{demos::Demo, sourceport::Sourceport};
    use chrono::prelude::*;
    use crossterm::event::{KeyEvent, KeyModifiers};
    use ratatui::{Terminal, backend::TestBackend};

    fn warp_state() -> State {
        State {
            profiles: vec![Profile {
                sourceport: Some(Sourceport::Executable("/usr/bin/dsda-doom".into())),
                iwad: Some("/g/doom2.wad".into()),
                ..Default::default()
            }],
            warp_maps: (1..=32).map(|n| format!("MAP{n:02}")).collect(),
            active_screen: Screen::Warp,
            ..Default::default()
        }
    }

    fn rendered(state: &State, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| render_warp_screen(state, f)).unwrap();
        terminal.backend().to_string()
    }

    #[test]
    fn shows_commandline_of_the_selected_map_and_demo_options() {
        let mut state = warp_state();
        state.profiles[0].warp.input = "7".into();
        state.profiles[0].set_extra_args("-nomusic");
        let screen = rendered(&state, 200, 40);
        for text in [
            r#""-warp" "7" "-skill" "4""#,
            "-nomusic",
            "E: Extra",
            "C: Copy",
            "Demo options",
            "R: Recording: Off",
            "L: Complevel: Auto  ",
            "Skill:     Auto (4: Ultra-Violence)",
            "T: Tics:",
            "A: TAS:       Off",
        ] {
            assert!(screen.contains(text), "{text} missing in:\n{screen}");
        }
        state.profiles[0].warp.input = "99".into();
        let screen = rendered(&state, 160, 40);
        assert!(screen.contains("Select a map first"), "{screen}");
        state.profiles[0].iwad = None;
        let screen = rendered(&state, 160, 40);
        assert!(screen.contains(NEEDS_SOURCEPORT_AND_IWAD), "{screen}");
    }

    #[test]
    fn shows_map_info() {
        let mut state = warp_state();
        state.warp_map_pars.insert("MAP01".into(), 95);
        let screen = rendered(&state, 120, 40);
        for text in ["Map info", "Monsters: -", "Par time: 1:35"] {
            assert!(screen.contains(text), "{text} missing in:\n{screen}");
        }
    }

    #[test]
    fn shows_levelstat_and_demos_of_the_selected_map() {
        let mut state = warp_state();
        let session = |hour, lines: &[&str]| LevelstatSession {
            started_at: Local.with_ymd_and_hms(2026, 12, 18, hour, 0, 0).unwrap(),
            lines: lines.iter().map(|l| l.to_string()).collect(),
        };
        let profile = &mut state.profiles[0];
        profile.levelstats = vec![
            session(12, &["MAP01 - 0:07.29", "MAP02 - 1:23.45"]),
            session(11, &[]),
            session(10, &["MAP02s - 2:34.56"]),
        ];
        profile.personal_demos = vec![Demo {
            path: "/d/mine.lmp".into(),
            recorded_at: Local::now(),
            levelstat: None,
        }];
        profile.external_demos = vec!["/d/theirs.lmp".into(), "/d/other.lmp".into()];
        profile.warp.input = "2".into();
        for (path, map) in [("/d/mine.lmp", "MAP02"), ("/d/theirs.lmp", "MAP02")] {
            (state.warp_demo_maps).insert(path.into(), [map.to_string()].into());
        }
        (state.warp_demo_maps).insert("/d/other.lmp".into(), ["MAP03".to_string()].into());

        let screen = rendered(&state, 120, 50);
        for text in ["1:23.45", "2:34.56", "mine", "theirs"] {
            assert!(screen.contains(text), "{text} missing in:\n{screen}");
        }
        for text in ["0:07.29", "other", "┌ L:", "┌ D:"] {
            assert!(!screen.contains(text), "{text} shown in:\n{screen}");
        }
        let row = |map: &str| {
            let line = screen.lines().find(|l| l.contains(&format!(" {map} ")));
            let list = line.unwrap().split('│').nth(1).unwrap();
            list.trim_start_matches([' ', '>'])
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(row("MAP01"), "MAP01 1 levelstat");
        assert_eq!(row("MAP03"), "MAP03 1 demo");
        assert_eq!(row("MAP04"), "MAP04");
        assert!(screen.contains("2 levelstats  2 demos"), "{screen}");

        state.profiles[0].warp.input = "4".into();
        let screen = rendered(&state, 120, 50);
        for text in ["Map not completed yet", "No demos of this map"] {
            assert!(screen.contains(text), "{text} missing in:\n{screen}");
        }
    }

    #[test]
    fn demo_options_fit_a_small_terminal() {
        let screen = rendered(&warp_state(), 80, 24);
        for text in ["> MAP01", "Recording", "A: TAS:", "E: Extra"] {
            assert!(screen.contains(text), "{text} missing in:\n{screen}");
        }
    }

    #[test]
    fn renders_at_any_size() {
        let mut state = warp_state();
        for input in [None, Some("-nomusic")] {
            state.extra_args_input = input.map(crate::components::text_input::TextInput::new);
            for width in [1, 30, 120] {
                for height in 1..=50 {
                    rendered(&state, width, height);
                }
            }
        }
    }

    #[test]
    fn demo_options_have_hotkeys() {
        let mut state = warp_state();
        let profile = &mut state.profiles[0];
        let key = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        assert!(handle_demo_option_key(&key('s'), profile));
        assert_eq!(profile.warp.skill, Some(1));
        assert!(!handle_demo_option_key(&key('e'), profile));
        assert!(handle_demo_option_key(&key('r'), profile));
        assert!(handle_demo_option_key(&key('a'), profile));
        let screen = rendered(&state, 200, 40);
        for text in [
            "Recording: On",
            r#""-record""#,
            "Complevel: Auto (MBF21)",
            "Tics:      Auto (Long)",
            "TAS:       On",
            r#""-tas""#,
        ] {
            assert!(screen.contains(text), "{text} missing in:\n{screen}");
        }

        let profile = &mut state.profiles[0];
        profile.sourceport = Some(Sourceport::Executable("/usr/bin/uzdoom".into()));
        handle_demo_option_key(&key('r'), profile);
        assert!(profile.recording);
        let screen = rendered(&state, 200, 40);
        assert!(screen.contains("Recording: Not supported"), "{screen}");
        assert!(!screen.contains("TAS:"), "{screen}");
        assert!(!handle_demo_option_key(&key('a'), &mut state.profiles[0]));
    }
}
