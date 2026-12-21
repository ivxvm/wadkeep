use arboard::Clipboard;
use chrono::prelude::*;
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use log::{error, info, warn};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout, Rect,
    },
    style::{Styled, Stylize},
    text::Line,
    widgets::{Block, List, ListState, Padding},
};
use std::{
    fs,
    ops::Add,
    path::Path,
    time::{Duration, Instant},
};
use uuid::Uuid;

use crate::{
    State,
    components::confirmation::{Confirmation, render_confirmation},
    components::file_explorer::cd_to_path_or_home,
    components::hints::{border_hints, render_hints, split_off_hints},
    components::text_input::{TextInput, TextInputAction},
    demos::{Demo, demo_name, recorded_demos, save_demo_file, write_levelstat},
    helpers::{cycle, ellipsize_path, init_terminal, restore_terminal, wrap_index_offset},
    levelstat::{LevelstatSession, clear_levelstat, read_levelstat},
    profile::{Launch, Profile, ProfileSorting, WarpTo, WrapperMode},
    screens::Screen,
    screens::about_screen::open_about_screen,
    screens::demo_manager::open_demo_manager,
    screens::iwad_picker::open_iwad_picker,
    screens::main_layout::{MainLayout, SECTION_CHROME},
    screens::proton_picker::find_installed_proton_runners,
    screens::sourceport_picker::open_sourceport_picker,
    screens::warp_screen::open_warp_screen,
    screenshots::*,
    sourceport::Sourceport,
    theme::ThemeType,
};

pub const STATS_DATE_FORMAT: &str = "%d %b %Y, %H:%M";

pub fn render_main_screen(state: &State, frame: &mut Frame) {
    let is_editing = state.extra_args_input.is_some() || state.title_input.is_some();
    let confirmation = state.pending_confirmation.filter(|_| !is_editing);

    let active_profile = state.profiles.get(state.active_profile_idx);
    let active_profile_files = active_profile.map(|p| p.files.clone()).unwrap_or_default();

    let base_commandline = active_profile
        .and_then(|p| {
            let launch = Launch::Play {
                record: p.recording,
                warp: None,
            };
            p.build_cmd(&state.profiles_dir, false, launch)
        })
        .map(|c| format!("{:?}", c))
        .unwrap_or_default();
    let commandline_prefix = |collapsed: bool| {
        let base = if collapsed {
            "..."
        } else {
            base_commandline.as_str()
        };
        [(base, state.theme.commandline_preview)]
    };
    // Outside editing, an unfocused input shows the saved extra args
    let commandline_input = state.extra_args_input.clone().unwrap_or_else(|| {
        TextInput::new(
            active_profile
                .and_then(|p| p.extra_args.as_deref())
                .unwrap_or_default(),
        )
    });

    let has_levelstat = active_profile.is_some_and(Profile::supports_levelstat);
    let has_demos = active_profile.is_some_and(Profile::supports_demos);
    let build_layout = |area| {
        MainLayout::build(
            area,
            active_profile_files.len(),
            state.profiles.len(),
            has_demos,
            has_levelstat,
            |width, collapsed| {
                let inner_width = width.saturating_sub(SECTION_CHROME);
                commandline_input.height(&commandline_prefix(collapsed), inner_width)
                    + SECTION_CHROME
            },
        )
    };
    let mut hints = main_hints(state, false);
    let [mut main_area, mut hints_area] = split_off_hints(frame.area(), &hints);
    let mut main_layout = build_layout(main_area);
    // The screens hint can take another hints row, which only hides more sections
    if !main_layout.hidden_sections.is_empty() {
        hints = main_hints(state, true);
        [main_area, hints_area] = split_off_hints(frame.area(), &hints);
        main_layout = build_layout(main_area);
    }
    state
        .main_has_hidden_sections
        .set(!main_layout.hidden_sections.is_empty());
    if state.show_hidden_sections && !main_layout.hidden_sections.is_empty() {
        main_layout =
            MainLayout::hidden_page(main_area, &main_layout.hidden_sections, has_levelstat);
    }
    match confirmation {
        Some(confirmation) => render_confirmation(frame, hints_area, &state.theme, confirmation),
        None => render_hints(frame, hints_area, &state.theme, &hints),
    }

    let profiles_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1));
    let profiles_inner_area = profiles_block.inner(main_layout.profiles_area);
    let page_size = (profiles_inner_area.height as usize).max(1);
    state.profiles_page_size.set(page_size);
    let page_count = state.profiles.len().div_ceil(page_size);
    let page_start = state.active_profile_idx / page_size * page_size;

    let profiles_title = if page_count > 1 {
        format!(" Profile [{}/{}] ", page_start / page_size + 1, page_count)
    } else {
        " Profile ".to_string()
    };
    let profiles_block = profiles_block.title(profiles_title.set_style(state.theme.block_header));
    const HIGHLIGHT_SYMBOL: &str = "> ";
    let page_profiles = state
        .profiles
        .iter()
        .enumerate()
        .skip(page_start)
        .take(page_size);
    let profiles_list = List::new(page_profiles.map(|(i, p)| {
        if state.title_input.is_some() && i == state.active_profile_idx {
            "" // Title input is drawn over it
        } else {
            p.display_title()
        }
    }))
    .style(state.theme.profile_secondary)
    .highlight_style(state.theme.profile_primary)
    .highlight_symbol(HIGHLIGHT_SYMBOL);
    let selected_row = state.active_profile_idx - page_start;
    let mut profiles_list_state = ListState::default().with_selected(Some(selected_row));
    frame.render_widget(profiles_block, main_layout.profiles_area);
    frame.render_stateful_widget(profiles_list, profiles_inner_area, &mut profiles_list_state);
    if let Some(input) = &state.title_input
        && let Some(row_area) = profiles_inner_area.rows().nth(selected_row)
    {
        let [_, input_area] = row_area.layout(&Layout::horizontal([
            Length(HIGHLIGHT_SYMBOL.len() as u16),
            Fill(1),
        ]));
        input.render(frame, input_area, &[], state.theme.profile_primary, true);
    }

    let sourceport_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " 1: "
                .set_style(state.theme.block_header)
                .fg(state.theme.hotkey_fg),
            "Sourceport ".set_style(state.theme.block_header),
        ]));
    let sourceport_inner_area = sourceport_block.inner(main_layout.sourceport_area);
    frame.render_widget(sourceport_block, main_layout.sourceport_area);
    if let Some(sourceport) = active_profile.and_then(|p| p.sourceport.as_ref()) {
        frame.render_widget(
            sourceport.line(&state.theme, sourceport_inner_area.width as usize, None),
            sourceport_inner_area,
        );
    }

    let iwad_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " 2: "
                .set_style(state.theme.block_header)
                .fg(state.theme.hotkey_fg),
            "IWAD ".set_style(state.theme.block_header),
        ]));
    let iwad_inner_area = iwad_block.inner(main_layout.iwad_area);
    let iwad_path = active_profile
        .and_then(|p| p.iwad.clone())
        .unwrap_or(String::new());
    let iwad_style = if fs::exists(&iwad_path).unwrap_or(false) {
        state.theme.file_primary
    } else {
        state.theme.file_error
    };
    frame.render_widget(iwad_block, main_layout.iwad_area);
    frame.render_widget(
        ellipsize_path(&iwad_path, iwad_inner_area.width as usize).set_style(iwad_style),
        iwad_inner_area,
    );

    let files_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " 3: "
                .set_style(state.theme.block_header)
                .fg(state.theme.hotkey_fg),
            "Files ".set_style(state.theme.block_header),
        ]));
    let files_inner_area = files_block.inner(main_layout.files_area);
    let files_list = List::new(active_profile_files.into_iter().map(|f| {
        let style = if fs::exists(&f).unwrap_or(false) {
            if active_profile
                .and_then(|p| p.primary_file.as_ref())
                .map_or(false, |pf| pf == &f)
            {
                state.theme.file_secondary
            } else {
                state.theme.file_primary
            }
        } else {
            state.theme.file_error
        };
        ellipsize_path(&f, files_inner_area.width as usize).set_style(style)
    }));
    let mut files_list_state = ListState::default().with_selected(Some(state.active_file_idx));
    frame.render_widget(files_block, main_layout.files_area);
    frame.render_stateful_widget(files_list, files_inner_area, &mut files_list_state);

    let wrappers_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " Wrappers ".set_style(state.theme.block_header),
        ]));
    frame.render_widget(&wrappers_block, main_layout.wrappers_area);
    frame.render_widget(
        List::new(vec![
            Line::from(vec![
                "U: ".fg(state.theme.hotkey_fg),
                "Umu-Run:   ".into(),
                active_profile
                    .and_then(|p| p.umu_protonpath.as_ref())
                    .and_then(|p| {
                        Path::new(p)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_string())
                    })
                    .map_or("No".set_style(state.theme.wrapper_off), |p| {
                        p.set_style(state.theme.proton_version)
                    }),
            ]),
            Line::from(vec![
                "P: ".fg(state.theme.hotkey_fg),
                "Prime-Run: ".into(),
                active_profile
                    .and_then(|p| {
                        p.primerun_mode
                            .map(|m| m.to_string().set_style(state.theme.wrapper_on))
                    })
                    .unwrap_or("No".set_style(state.theme.wrapper_off)),
            ]),
            Line::from(vec![
                "M: ".fg(state.theme.hotkey_fg),
                "Mangohud:  ".into(),
                active_profile
                    .and_then(|p| {
                        p.mangohud_mode
                            .map(|m| m.to_string().set_style(state.theme.wrapper_on))
                    })
                    .unwrap_or("No".set_style(state.theme.wrapper_off)),
            ]),
        ]),
        wrappers_block.inner(main_layout.wrappers_area),
    );
    if let Some(demos_area) = main_layout.demos_area {
        render_demos(state, frame, demos_area, active_profile);
    }

    // Side by side, or sharing one area and toggled with S
    let (stats_area, levelstat_area) = match main_layout.levelstat_area {
        Some(levelstat_area) => (Some(main_layout.stats_area), Some(levelstat_area)),
        None if has_levelstat && state.show_levelstat => (None, Some(main_layout.stats_area)),
        None => (Some(main_layout.stats_area), None),
    };
    let stats_section_title = |label: String| -> Line {
        if !has_levelstat || main_layout.levelstat_area.is_some() {
            Line::from(format!(" {label} ").set_style(state.theme.block_header))
        } else {
            Line::from(vec![
                " S: "
                    .set_style(state.theme.block_header)
                    .fg(state.theme.hotkey_fg),
                format!("{label} ").set_style(state.theme.block_header),
            ])
        }
    };
    if let Some(stats_area) = stats_area {
        let stats_block = Block::bordered()
            .border_style(state.theme.block_border)
            .padding(Padding::uniform(1))
            .title(stats_section_title("Stats".to_string()));
        frame.render_widget(&stats_block, stats_area);
        frame.render_widget(
            List::new(vec![
                Line::from(vec![
                    "Last session:   ".into(),
                    active_profile
                        .map_or_else(
                            || "-".to_string(),
                            |p| format_playtime(p.last_session_playtime),
                        )
                        .set_style(state.theme.stat_secondary),
                ]),
                Line::from(vec![
                    "Total playtime: ".into(),
                    active_profile
                        .map_or_else(|| "-".to_string(), |p| format_playtime(p.total_playtime))
                        .set_style(state.theme.stat_primary),
                ]),
                Line::from(vec![]),
                Line::from(vec![
                    "Last played: ".into(),
                    active_profile
                        .and_then(|p| p.last_played)
                        .map_or_else(
                            || "Never".to_string(),
                            |lp| lp.format(STATS_DATE_FORMAT).to_string(),
                        )
                        .set_style(state.theme.stat_secondary),
                ]),
                Line::from(vec![
                    "Created:     ".into(),
                    active_profile
                        .map_or_else(
                            || "-".to_string(),
                            |p| p.created_at.format(STATS_DATE_FORMAT).to_string(),
                        )
                        .set_style(state.theme.stat_primary),
                ]),
            ]),
            stats_block.inner(stats_area),
        );
    }
    if let (Some(levelstat_area), Some(profile)) = (levelstat_area, active_profile) {
        render_levelstat(state, frame, levelstat_area, profile, stats_section_title);
    }
    let commandline_hints: &[(&str, &str)] = if is_editing {
        &[]
    } else {
        &[("E", "Extra"), ("C", "Copy")]
    };
    let copied_status = state.just_copied_commandline.then(|| {
        let span = " Copied! "
            .set_style(state.theme.option_primary)
            .bg(state.theme.hint_bg);
        ("C", span)
    });
    let commandline_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " Commandline ".set_style(state.theme.block_header),
        ]))
        .title_bottom(border_hints(
            &state.theme,
            commandline_hints,
            copied_status,
            main_layout.commandline_area.width,
        ));
    let commandline_inner_area = commandline_block.inner(main_layout.commandline_area);
    frame.render_widget(commandline_block, main_layout.commandline_area);
    commandline_input.render(
        frame,
        commandline_inner_area,
        &commandline_prefix(main_layout.commandline_collapsed),
        state.theme.option_primary,
        state.extra_args_input.is_some(),
    );

    let options_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " Options ".set_style(state.theme.block_header),
        ]));
    frame.render_widget(&options_block, main_layout.options_area);
    let options_inner_area = options_block.inner(main_layout.options_area);
    let full_labels = [
        "Color scheme:      ",
        "Profile ordering:  ",
        "Screenshot folder: ",
        "Demo folder:       ",
    ];
    let short_labels = ["Colors: ", "Order:  ", "Shots:  ", "Demos:  "];
    // With short labels, the last resort, a folder too long even as `.../name` shows as `...`
    let folder_line = |key: &'static str, label: &'static str, folder: &str, last_resort: bool| {
        let width =
            (options_inner_area.width as usize).saturating_sub(key.len() + label.chars().count());
        let value = if folder.is_empty() {
            "Not set".set_style(state.theme.wrapper_off)
        } else {
            let mut path = ellipsize_path(folder, width);
            if last_resort && path.chars().count() > width {
                path = "...".to_string();
            }
            path.set_style(state.theme.option_primary)
        };
        Line::from(vec![key.fg(state.theme.hotkey_fg), label.into(), value])
    };
    let option_lines = |[colors, ordering, screenshots, demos]: [&'static str; 4],
                        last_resort: bool| {
        vec![
            Line::from(vec![
                "Alt+C: ".fg(state.theme.hotkey_fg),
                colors.into(),
                format!("{:?}", state.color_scheme).set_style(state.theme.option_primary),
            ]),
            Line::from(vec![
                "Alt+O: ".fg(state.theme.hotkey_fg),
                ordering.into(),
                format!("{:?}", state.profile_ordering).set_style(
                    if state.profile_ordering == ProfileSorting::Manual {
                        state.theme.option_secondary
                    } else {
                        state.theme.option_primary
                    },
                ),
            ]),
            folder_line(
                "Alt+S: ",
                screenshots,
                &state.screenshot_folder,
                last_resort,
            ),
            folder_line("Alt+D: ", demos, &state.demo_folder, last_resort),
        ]
    };
    let full_lines = option_lines(full_labels, false);
    let fits = full_lines
        .iter()
        .all(|line| line.width() <= options_inner_area.width as usize);
    let lines = if fits {
        full_lines
    } else {
        option_lines(short_labels, true)
    };
    frame.render_widget(List::new(lines), options_inner_area);
}

/// Bottom hints, none during a confirmation, which takes their place.
fn main_hints(state: &State, with_screens: bool) -> Vec<Vec<(&'static str, &'static str)>> {
    if state.extra_args_input.is_some() || state.title_input.is_some() {
        return vec![
            vec![("Left/Right, Home/End", "Move Cursor")],
            vec![("Enter", "Save")],
            vec![("Esc", "Cancel")],
        ];
    }
    if state.pending_confirmation.is_some() {
        return Vec::new();
    }
    let mut nav = vec![("Arrows, H/J/K/L, Tab", "Navigate")];
    // Profiles can only be reordered with manual sorting
    if state.profile_ordering == ProfileSorting::Manual {
        nav.push(("Ctrl+Navigate", "Reorder"));
    }
    // Last, so that on two rows it goes below navigation
    if with_screens {
        nav.push(("F1/F2", "Screens"));
    }
    let mut hints = vec![nav];
    if state.profiles.is_empty() {
        hints.push(vec![("A", "Add")]);
    } else {
        hints.push(vec![("Enter", "Run"), ("Space", "Rename")]);
        hints.push(vec![("W", "Warp")]);
        hints.push(vec![("A", "Add"), ("X", "Delete")]);
    }
    hints.push(vec![("/", "About"), ("Esc, Q", "Quit")]);
    hints
}

/// The selected session's lines as the port wrote them, the latest ones if not all fit.
fn render_levelstat<'a>(
    state: &State,
    frame: &mut Frame,
    area: Rect,
    profile: &Profile,
    section_title: impl Fn(String) -> Line<'a>,
) {
    let selected = profile.levelstat_session(state.levelstat_offset);
    let sessions_count = profile.levelstats.len();
    let title = match selected {
        Some((idx, session)) => {
            let started_at = session.started_at.format(STATS_DATE_FORMAT);
            if sessions_count > 1 {
                format!("Levelstat [{}/{sessions_count}] ({started_at})", idx + 1)
            } else {
                format!("Levelstat ({started_at})")
            }
        }
        None => "Levelstat".to_string(),
    };
    let mut block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(section_title(title));
    if sessions_count > 1 {
        let hints = [("[", "Prev"), ("]", "Next")];
        block = block.title_bottom(border_hints(&state.theme, &hints, None, area.width));
    }
    let inner_area = block.inner(area);
    frame.render_widget(block, area);
    let session_lines = selected.map_or(&[][..], |(_, session)| &session.lines);
    if session_lines.is_empty() {
        let text = match selected {
            Some(_) => "No levels completed during the run",
            None => "No levels completed yet",
        };
        frame.render_widget(text.set_style(state.theme.placeholder), inner_area);
        return;
    }
    let skipped = session_lines
        .len()
        .saturating_sub(inner_area.height as usize);
    let lines: Vec<Line> = (session_lines.iter().skip(skipped))
        .map(|l| l.as_str().set_style(state.theme.stat_primary).into())
        .collect();
    frame.render_widget(List::new(lines), inner_area);
}

/// Latest personal demos, with those recorded in the selected levelstat session highlighted.
fn render_demos(state: &State, frame: &mut Frame, area: Rect, profile: Option<&Profile>) {
    let recording_title = |label: &'static str| {
        let (value, style) = if profile.is_some_and(|p| p.recording) {
            ("On ", state.theme.wrapper_on)
        } else {
            ("Off ", state.theme.wrapper_off)
        };
        Line::from(vec![
            " R: "
                .set_style(state.theme.block_header)
                .fg(state.theme.hotkey_fg),
            label.set_style(state.theme.block_header),
            value.set_style(state.theme.block_header.patch(style)),
        ])
        .right_aligned()
    };
    let demos_title = Line::from(vec![
        " D: "
            .set_style(state.theme.block_header)
            .fg(state.theme.hotkey_fg),
        "Demos ".set_style(state.theme.block_header),
    ]);
    let full_recording_title = recording_title("Recording: ");
    // Corners and a gap between the titles
    let recording_title =
        if demos_title.width() + full_recording_title.width() + 3 <= area.width as usize {
            full_recording_title
        } else {
            recording_title("")
        };
    let block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(demos_title)
        .title(recording_title);
    let inner_area = block.inner(area);
    frame.render_widget(block, area);
    let demos = profile.map_or(&[][..], |p| &p.personal_demos);
    if demos.is_empty() {
        frame.render_widget(
            "No demos recorded".set_style(state.theme.placeholder),
            inner_area,
        );
        return;
    }
    let is_highlighted = |demo: &Demo| {
        profile.is_some_and(|p| {
            p.supports_levelstat() && p.is_levelstat_demo(state.levelstat_offset, demo)
        })
    };
    // The oldest highlighted one, so that the newer ones above it show too
    let scroll_to = (demos.iter().rev()).rposition(|d| is_highlighted(d));
    let list = List::new(demos.iter().rev().map(|d| {
        let style = if !fs::exists(&d.path).unwrap_or(false) {
            state.theme.file_error
        } else if is_highlighted(d) {
            state.theme.file_secondary
        } else {
            state.theme.file_primary
        };
        d.stem().set_style(style)
    }));
    // Only scrolls to keep the highlighted demos in view, as the list sets no highlight style
    let mut list_state = ListState::default().with_selected(scroll_to);
    frame.render_stateful_widget(list, inner_area, &mut list_state);
}

pub fn handle_main_screen_event(
    event: &Event,
    mut state: &mut State,
    terminal: &mut DefaultTerminal,
) {
    match event {
        Event::Key(k) if k.kind == KeyEventKind::Press => {
            if let Some(input) = state.extra_args_input.as_mut() {
                match input.handle_key(k) {
                    TextInputAction::Submit => {
                        if let Some(profile) = state.profiles.get_mut(state.active_profile_idx) {
                            profile.set_extra_args(input.value());
                        }
                        state.extra_args_input = None;
                    }
                    TextInputAction::Cancel => state.extra_args_input = None,
                    TextInputAction::None => {}
                }
            } else if let Some(input) = state.title_input.as_mut() {
                match input.handle_key(k) {
                    TextInputAction::Submit => {
                        if let Some(profile) = state.profiles.get_mut(state.active_profile_idx) {
                            profile.set_title(input.value());
                        }
                        state.title_input = None;
                    }
                    TextInputAction::Cancel => state.title_input = None,
                    TextInputAction::None => {}
                }
            } else if let Some(confirmation) = state.pending_confirmation.take() {
                match (confirmation, k.code) {
                    (Confirmation::Delete, KeyCode::Char('x')) => {
                        state.profiles.remove(state.active_profile_idx);
                        // Selection moves up only if the deleted profile was the last one;
                        // otherwise the next profile takes its index
                        let offset = if state.active_profile_idx == state.profiles.len() {
                            -1
                        } else {
                            0
                        };
                        handle_profile_nav(state, offset);
                    }
                    (Confirmation::EmptyRun, KeyCode::Enter) => {
                        run_active_profile(state, terminal, Run::Play);
                    }
                    _ => {}
                }
            } else {
                let profiles_count = state.profiles.len();
                let mut active_profile = state.profiles.get_mut(state.active_profile_idx);
                match k.code {
                    KeyCode::Esc | KeyCode::Char('q') => state.should_exit = true,
                    KeyCode::Char('/') => open_about_screen(state),
                    KeyCode::F(1) => state.show_hidden_sections = false,
                    KeyCode::F(2) if state.main_has_hidden_sections.get() => {
                        state.show_hidden_sections = true;
                    }
                    KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => {
                        if k.modifiers.contains(KeyModifiers::CONTROL)
                            && state.profile_ordering == ProfileSorting::Manual
                        {
                            handle_profile_swap(&mut state, -1);
                        } else {
                            handle_profile_nav(&mut state, -1);
                        }
                    }
                    KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
                        if k.modifiers.contains(KeyModifiers::CONTROL)
                            && state.profile_ordering == ProfileSorting::Manual
                        {
                            handle_profile_swap(&mut state, 1);
                        } else {
                            handle_profile_nav(&mut state, 1);
                        }
                    }
                    KeyCode::Enter => {
                        let launch = Launch::Play {
                            record: false,
                            warp: None,
                        };
                        if let Some(profile) = active_profile
                            && profile
                                .build_cmd(&state.profiles_dir, true, launch)
                                .is_some()
                        {
                            // Hints new users that files are added separately, not after Enter
                            if profile.files.is_empty() && profile.last_played.is_none() {
                                state.pending_confirmation = Some(Confirmation::EmptyRun);
                            } else {
                                run_active_profile(state, terminal, Run::Play);
                            }
                        }
                    }
                    KeyCode::Char('a') if !k.modifiers.contains(KeyModifiers::ALT) => {
                        state.profiles.push(create_new_profile(state));
                        state.active_profile_idx = state.profiles.len() - 1;
                        state.levelstat_offset = 0;
                    }
                    KeyCode::Char('w') if profiles_count > 0 => open_warp_screen(state),
                    KeyCode::Char('x') if profiles_count > 0 => {
                        state.pending_confirmation = Some(Confirmation::Delete);
                    }
                    KeyCode::Char('d') if k.modifiers.contains(KeyModifiers::ALT) => {
                        cd_to_path_or_home(
                            &mut state.file_explorer,
                            &mut state.file_explorer_path,
                            Some(state.demo_folder.clone()),
                        );
                        state.active_screen = Screen::DemoFolderBrowser;
                    }
                    KeyCode::Char('d')
                        if active_profile
                            .as_deref()
                            .is_some_and(Profile::supports_demos) =>
                    {
                        open_demo_manager(state);
                    }
                    KeyCode::Char('r') => {
                        if let Some(profile) = active_profile.filter(|p| p.supports_demos()) {
                            profile.recording = !profile.recording;
                        }
                    }
                    KeyCode::Left | KeyCode::Char('h') => {
                        handle_page_nav(state, -1);
                    }
                    KeyCode::Right | KeyCode::Char('l') => {
                        handle_page_nav(state, 1);
                    }
                    KeyCode::Char(' ') if profiles_count > 0 => {
                        if let Some(profile) = &active_profile {
                            state.title_input = Some(TextInput::new(profile.display_title()));
                        }
                    }
                    KeyCode::Char('1') if profiles_count > 0 => {
                        open_sourceport_picker(state);
                    }
                    KeyCode::Char('2') if profiles_count > 0 => {
                        open_iwad_picker(state);
                    }
                    KeyCode::Char('3') if profiles_count > 0 => {
                        state.active_screen = Screen::FileManager;
                    }
                    KeyCode::Char('u') if profiles_count > 0 => {
                        state.proton_runners = find_installed_proton_runners();
                        if let Some(profile) = &active_profile {
                            state.active_proton_idx = state
                                .proton_runners
                                .iter()
                                .enumerate()
                                .find(|(_, r)| {
                                    profile
                                        .umu_protonpath
                                        .as_ref()
                                        .map_or(false, |p| r.path == Path::new(p))
                                })
                                .map_or(0, |(i, _)| i);
                        }
                        state.active_screen = Screen::ProtonPicker;
                    }
                    KeyCode::Char('e') if profiles_count > 0 => {
                        if let Some(profile) = &active_profile {
                            let extra_args = profile.extra_args.clone().unwrap_or_default();
                            state.extra_args_input = Some(TextInput::new(extra_args));
                            state.show_hidden_sections = false; // Commandline is on the main page
                        }
                    }
                    KeyCode::Char('c') if profiles_count > 0 => {
                        if k.modifiers.contains(KeyModifiers::ALT) {
                            state.color_scheme = cycle(&ThemeType::ALL, state.color_scheme);
                        } else {
                            if let Some(cmd) = active_profile.as_deref().and_then(|p| {
                                let launch = Launch::Play {
                                    record: p.recording,
                                    warp: None,
                                };
                                p.build_cmd(&state.profiles_dir, true, launch)
                            }) {
                                state.just_copied_commandline = true;
                                state
                                    .clipboard
                                    .get_or_insert_with(|| Clipboard::new().unwrap())
                                    .set_text(format!("{:?}", cmd))
                                    .unwrap();
                            }
                        }
                    }
                    KeyCode::Char('m') if profiles_count > 0 => {
                        if let Some(profile) = &mut active_profile {
                            profile.mangohud_mode = cycle(&WrapperMode::ALL, profile.mangohud_mode);
                        }
                    }
                    KeyCode::Char('p') if profiles_count > 0 => {
                        if let Some(profile) = &mut active_profile {
                            profile.primerun_mode = cycle(&WrapperMode::ALL, profile.primerun_mode);
                        }
                    }
                    KeyCode::Char('s') if k.modifiers.contains(KeyModifiers::ALT) => {
                        cd_to_path_or_home(
                            &mut state.file_explorer,
                            &mut state.file_explorer_path,
                            Some(state.screenshot_folder.clone()),
                        );
                        state.active_screen = Screen::ScreenshotFolderBrowser;
                    }
                    KeyCode::Char('s')
                        if active_profile
                            .as_deref()
                            .is_some_and(Profile::supports_levelstat) =>
                    {
                        state.show_levelstat = !state.show_levelstat;
                    }
                    KeyCode::Char(c @ ('[' | ']')) if profiles_count > 0 => {
                        let sessions_count = active_profile.map_or(0, |p| p.levelstats.len());
                        let step = if c == '[' { -1 } else { 1 };
                        let offset = state.levelstat_offset.min(sessions_count.saturating_sub(1));
                        state.levelstat_offset = wrap_index_offset(offset, step, sessions_count);
                    }
                    KeyCode::Char('o') if profiles_count > 0 => {
                        if k.modifiers.contains(KeyModifiers::ALT) {
                            state.profile_ordering =
                                cycle(&ProfileSorting::ALL, state.profile_ordering);
                            sort_profiles(state);
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// Shorter sessions (e.g. crashes, quick config checks) leave playtime stats untouched,
/// unless they recorded a demo or completed a level.
const MIN_COUNTED_SESSION: Duration = Duration::from_secs(60);

pub enum Run<'a> {
    Play,
    Warp(WarpTo<'a>),
    /// Leaves stats, levelstat and demos untouched
    Playback(&'a str),
}

pub fn run_active_profile(state: &mut State, terminal: &mut DefaultTerminal, run: Run) {
    restore_terminal();
    if let Err(e) = play_profile(state, state.active_profile_idx, run) {
        error!("{e}");
    }
    *terminal = init_terminal();
}

pub const IGNORED_PROTON_WARNING: &str =
    "umu-run is set for a flatpak sourceport, launching without it";

pub fn needs_sourceport_and_iwad(title: &str) -> String {
    format!("profile `{title}` needs a sourceport and an IWAD to run")
}

/// Plays the profile, recording a demo if recording is on, or plays a demo back, then
/// records the session. Expects the terminal free for the port.
pub fn play_profile(state: &mut State, idx: usize, run: Run) -> Result<(), String> {
    let playback_demo = match run {
        Run::Playback(demo) => Some(demo),
        Run::Play | Run::Warp(_) => None,
    };
    let Some(profile) = state.profiles.get_mut(idx) else {
        return Err("no profile selected".into());
    };
    if profile.ignores_protonpath() {
        warn!("{IGNORED_PROTON_WARNING}");
    }
    let started_at = Instant::now();
    let started_at_local = Local::now();
    let record = playback_demo.is_none() && profile.recording && profile.supports_demos();
    let launch = match run {
        Run::Playback(demo) => Launch::Playback { demo },
        Run::Play => Launch::Play { record, warp: None },
        Run::Warp(warp) => Launch::Play {
            record,
            warp: Some(warp),
        },
    };
    let Some(mut cmd) = profile.build_cmd(&state.profiles_dir, true, launch) else {
        return Err(needs_sourceport_and_iwad(profile.display_title()));
    };
    info!(
        "Launching profile \"{}\": {:?}",
        profile.display_title(),
        cmd
    );
    let work_dir = profile.work_dir(&state.profiles_dir);
    // A flatpak's screenshots folder too, as granting a missing one would leave
    // the port unable to save there
    let flatpak_screenshots_dir = match &profile.sourceport {
        Some(sourceport @ Sourceport::Flatpak { .. }) => {
            get_screenshots_folder(sourceport, &work_dir)
        }
        _ => None,
    };
    for dir in std::iter::once(work_dir.clone()).chain(flatpak_screenshots_dir) {
        if let Err(e) = fs::create_dir_all(&dir) {
            warn!("Failed to create {dir:?}: {e}");
        }
    }
    if let Err(e) = clear_levelstat(&work_dir) {
        warn!("Failed to remove previous levelstat in {work_dir:?}: {e}");
    }
    // Left e.g. by a copied commandline; out of the way, they can't be mistaken for this
    // session's, and ports that won't overwrite a demo don't record under another name
    if profile.supports_demos() {
        for (path, modified) in recorded_demos(&work_dir) {
            info!("Found demo {path:?} left from an earlier session, saving it");
            let stem = demo_name(modified);
            save_demo(
                profile,
                &path,
                &stem,
                modified,
                &work_dir,
                &state.demo_folder,
            );
        }
    }
    let status = cmd
        .spawn()
        .and_then(|mut child| child.wait())
        .map_err(|e| format!("failed to run {:?}: {e}", cmd.get_program()))?;
    let session_playtime = started_at.elapsed();
    let playtime = format_playtime(session_playtime);
    if status.success() {
        info!(
            "Profile \"{}\" exited after {}",
            profile.display_title(),
            playtime
        );
    } else {
        warn!(
            "Profile \"{}\" exited after {} with {}",
            profile.display_title(),
            playtime,
            status
        );
    }
    if playback_demo.is_none() {
        let levelstat = read_levelstat(&work_dir, started_at_local).unwrap_or_else(|e| {
            error!("Failed to read levelstat in {work_dir:?}: {e}");
            None
        });
        let completed_levels = levelstat.is_some();
        if profile.supports_levelstat() {
            let session = levelstat.unwrap_or_else(|| LevelstatSession {
                started_at: started_at_local,
                lines: Vec::new(),
            });
            info!("Saved levelstat of {} levels", session.lines.len());
            profile.levelstats.insert(0, session);
            profile.prune_levelstats();
            state.levelstat_offset = 0;
        }
        if record || completed_levels || session_playtime >= MIN_COUNTED_SESSION {
            profile.last_played = Some(started_at_local);
            profile.last_session_playtime = session_playtime;
            profile.total_playtime = profile.total_playtime.add(session_playtime);
        } else {
            info!(
                "Session shorter than {} with no levels completed, not counted",
                format_playtime(MIN_COUNTED_SESSION)
            );
        }
    }
    if record {
        // More than one if the level was reloaded, in ports that start a new demo then
        let recorded = recorded_demos(&work_dir);
        if recorded.is_empty() {
            warn!("No demo recorded in {work_dir:?}");
        }
        let session_stem = demo_name(started_at_local);
        for (attempt, (path, _)) in recorded.iter().enumerate() {
            let stem = format!("{session_stem}, attempt {}", attempt + 1);
            save_demo(
                profile,
                path,
                &stem,
                started_at_local,
                &work_dir,
                &state.demo_folder,
            );
        }
    }
    if !state.screenshot_folder.is_empty() {
        let target_folder = Path::new(&state.screenshot_folder).join(profile.display_title());
        match (profile.sourceport.as_ref()).and_then(|sp| get_screenshots_folder(sp, &work_dir)) {
            Some(screenshots_folder) => {
                if let Err(e) =
                    move_screenshots(&screenshots_folder, &target_folder, started_at_local)
                {
                    error!(
                        "Failed to move screenshots from {:?} to {:?}: {}",
                        screenshots_folder, target_folder, e
                    );
                }
            }
            None => warn!(
                "Screenshots folder unknown for profile \"{}\", skipping screenshot transfer",
                profile.display_title()
            ),
        }
    }
    sort_profiles(state);
    Ok(())
}

/// Saves the demo at `path` as a personal demo of `profile` named `stem`, in `demo_folder`
/// if set, else in `work_dir`. The levelstat of its session, if any, is saved beside it.
fn save_demo(
    profile: &mut Profile,
    path: &Path,
    stem: &str,
    recorded_at: DateTime<Local>,
    work_dir: &Path,
    demo_folder: &str,
) {
    let target_dir = match demo_folder {
        "" => work_dir.to_path_buf(),
        folder => Path::new(folder).join(profile.display_title()),
    };
    let saved = match save_demo_file(path, &target_dir, stem) {
        Ok(saved) => saved,
        Err(e) => {
            error!("Failed to save demo {path:?} to {target_dir:?}: {e}");
            return;
        }
    };
    info!("Saved demo {saved:?}");
    let levelstat = (profile.levelstats.iter()).find(|s| s.started_at == recorded_at);
    if let Some(session) = levelstat.filter(|s| !s.lines.is_empty())
        && let Err(e) = write_levelstat(&saved, &session.lines)
    {
        error!("Failed to save levelstat beside demo {saved:?}: {e}");
    }
    profile.personal_demos.push(Demo {
        path: saved.display().to_string(),
        recorded_at,
    });
}

fn handle_profile_nav(state: &mut State, offset: i32) {
    if state.profiles.is_empty() {
        return;
    }
    state.active_profile_idx =
        wrap_index_offset(state.active_profile_idx, offset, state.profiles.len());
    state.levelstat_offset = 0;
    let active_profile = &mut state.profiles[state.active_profile_idx];
    if !active_profile.is_initialized {
        active_profile.invalidate();
    }
}

/// Moves to the same row on the previous/next page, or the last profile if that row is empty.
fn handle_page_nav(state: &mut State, offset: i32) {
    if state.profiles.is_empty() {
        return;
    }
    let page_size = state.profiles_page_size.get().max(1);
    let page_count = state.profiles.len().div_ceil(page_size);
    let page = wrap_index_offset(state.active_profile_idx / page_size, offset, page_count);
    let row = state.active_profile_idx % page_size;
    state.active_profile_idx = (page * page_size + row).min(state.profiles.len() - 1);
    handle_profile_nav(state, 0);
}

fn handle_profile_swap(state: &mut State, offset: i32) {
    if state.profiles.is_empty() {
        return;
    }
    let new_idx = wrap_index_offset(state.active_profile_idx, offset, state.profiles.len());
    state.profiles.swap(state.active_profile_idx, new_idx);
    state.active_profile_idx = new_idx;
}

pub fn create_new_profile(state: &State) -> Profile {
    let default_profile = Profile {
        id: Uuid::new_v4(),
        sourceport: state.last_sourceport.clone(),
        iwad: state.last_iwad_path.clone(),
        created_at: Local::now(),
        ..Default::default()
    };
    let mut profile = if let Some(profile) = state.profiles.get(state.active_profile_idx) {
        Profile {
            sourceport: profile.sourceport.clone(),
            iwad: profile.iwad.clone(),
            mangohud_mode: profile.mangohud_mode,
            primerun_mode: profile.primerun_mode,
            umu_protonpath: profile.umu_protonpath.clone(),
            ..default_profile
        }
    } else {
        default_profile
    };
    profile.invalidate();
    profile
}

fn sort_profiles(state: &mut State) {
    let active_profile_id = state.profiles.get(state.active_profile_idx).map(|p| p.id);
    match state.profile_ordering {
        ProfileSorting::Recency => {
            state
                .profiles
                .sort_by_key(|p| std::cmp::Reverse(p.last_played));
        }
        ProfileSorting::Playtime => {
            state
                .profiles
                .sort_by_key(|p| std::cmp::Reverse(p.total_playtime));
        }
        ProfileSorting::Manual => {}
    }
    if let Some(id) = active_profile_id {
        state.active_profile_idx = state
            .profiles
            .iter()
            .enumerate()
            .find(|(_, p)| p.id == id)
            .map_or(0, |(idx, _)| idx);
    }
}

pub fn format_playtime(duration: Duration) -> String {
    let minutes = duration.as_secs() / 60;
    let hours = minutes / 60;
    format!("{}h {}m", hours, minutes - hours * 60)
}
