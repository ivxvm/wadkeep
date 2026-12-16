use arboard::Clipboard;
use chrono::prelude::*;
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use log::{error, info, warn};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout,
    },
    style::{Styled, Stylize},
    text::{Line, Span},
    widgets::{Block, List, ListState, Padding},
};
use std::{
    fs,
    ops::Add,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::{
    State,
    components::confirmation::{Confirmation, render_confirmation},
    components::file_explorer::cd_to_path_or_home,
    components::hints::{hint_key_span, hint_spans, render_hints, split_off_hints},
    components::text_input::{TextInput, TextInputAction},
    helpers::{cycle, ellipsize_path, init_terminal, restore_terminal, wrap_index_offset},
    profile::{Profile, ProfileSorting, WrapperMode},
    screens::Screen,
    screens::main_layout::{MainLayout, SECTION_CHROME},
    screens::proton_picker::find_installed_proton_runners,
    screens::sourceport_picker::open_sourceport_picker,
    screenshots::*,
    sourceport::Sourceport,
    theme::ThemeType,
};

const STATS_DATE_FORMAT: &str = "%d %b %Y, %H:%M";

pub fn render_main_screen(state: &State, frame: &mut Frame) {
    let is_editing = state.extra_args_input.is_some() || state.title_input.is_some();
    let confirmation = state.pending_confirmation.filter(|_| !is_editing);
    // Profiles can only be reordered with manual sorting
    let nav_hints: &[(&str, &str)] = if state.profile_ordering == ProfileSorting::Manual {
        &[
            ("Arrows, H/J/K/L, Tab", "Navigate"),
            ("Ctrl+Navigate", "Reorder"),
        ]
    } else {
        &[("Arrows, H/J/K/L, Tab", "Navigate")]
    };
    let mut hints: Vec<&[(&str, &str)]> = Vec::new();
    if is_editing {
        hints.extend([
            &[("Left/Right, Home/End", "Move Cursor")][..],
            &[("Enter", "Save")],
            &[("Esc", "Cancel")],
        ]);
    } else if confirmation.is_none() {
        hints.push(nav_hints);
        if state.profiles.is_empty() {
            hints.push(&[("A", "Add")]);
        } else {
            hints.push(&[("Enter", "Run"), ("Space", "Rename")]);
            hints.push(&[("A", "Add"), ("D", "Delete")]);
        }
        hints.push(&[("/", "About"), ("Esc, Q", "Quit")]);
    }
    let [main_area, hints_area] = split_off_hints(frame.area(), &hints);
    match confirmation {
        Some(confirmation) => render_confirmation(frame, hints_area, &state.theme, confirmation),
        None => render_hints(frame, hints_area, &state.theme, &hints),
    }

    let active_profile = state.profiles.get(state.active_profile_idx);
    let active_profile_files = active_profile.map(|p| p.files.clone()).unwrap_or_default();

    let base_commandline = active_profile
        .and_then(|p| p.build_cmd(false))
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

    let main_layout =
        MainLayout::build(main_area, active_profile_files.len(), |width, collapsed| {
            let inner_width = width.saturating_sub(SECTION_CHROME);
            commandline_input.height(&commandline_prefix(collapsed), inner_width) + SECTION_CHROME
        });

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
                state.theme.file_primary
            } else {
                state.theme.file_secondary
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

    // TODO: use and parse levelstat with supported sourceports
    let stats_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Stats ".set_style(state.theme.block_header));
    frame.render_widget(&stats_block, main_layout.stats_area);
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
        stats_block.inner(main_layout.stats_area),
    );
    let commandline_hints_with = |compact: bool| {
        let hint = |key, label| -> Vec<Span> {
            if compact {
                vec![hint_key_span(&state.theme, key)]
            } else {
                hint_spans(&state.theme, key, label).into()
            }
        };
        let mut spans: Vec<Span> = Vec::new();
        if !is_editing {
            spans.push(" ".into());
            spans.extend(hint("E", "Extra"));
            spans.push(" ".into());
            if state.just_copied_commandline {
                spans.push(
                    " Copied! "
                        .set_style(state.theme.option_primary)
                        .bg(state.theme.hint_bg),
                );
            } else {
                spans.extend(hint("C", "Copy"));
            }
            spans.push(" ".into());
        }
        Line::from(spans)
    };
    let max_hints_width =
        (main_layout.commandline_area.width as usize).saturating_sub(2 /* corners */);
    let commandline_hints = Some(commandline_hints_with(false))
        .filter(|line| line.width() <= max_hints_width)
        .unwrap_or_else(|| commandline_hints_with(true));
    let commandline_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " Commandline ".set_style(state.theme.block_header),
        ]))
        .title_bottom(commandline_hints.right_aligned());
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
        "Screenshot action: ",
        "Screenshot groups: ",
        "Screenshot folder: ",
    ];
    let short_labels = ["Colors: ", "Order:  ", "Shots:  ", "├─ ", "└─ "];
    // With short labels, the last resort, a folder too long even as `.../name` shows as `...`
    let option_lines = |[colors, ordering, action, groups, folder]: [&'static str; 5],
                        last_resort: bool| {
        let folder_width = (options_inner_area.width as usize)
            .saturating_sub("Alt+F: ".len() + folder.chars().count());
        let mut folder_path = ellipsize_path(&state.screenshot_folder, folder_width);
        if last_resort && folder_path.chars().count() > folder_width {
            folder_path = "...".to_string();
        }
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
            Line::from(vec![
                "Alt+A: ".fg(state.theme.hotkey_fg),
                action.into(),
                format!("{:?}", state.screenshot_action).set_style(state.theme.option_primary),
            ]),
            if state.screenshot_action == ScreenshotAction::None {
                Line::from(vec![])
            } else {
                Line::from(vec![
                    "Alt+G: ".fg(state.theme.hotkey_fg),
                    groups.into(),
                    format!("{:?}", state.screenshot_mode).set_style(state.theme.option_primary),
                ])
            },
            if state.screenshot_action == ScreenshotAction::None {
                Line::from(vec![])
            } else {
                Line::from(vec![
                    "Alt+F: ".fg(state.theme.hotkey_fg),
                    folder.into(),
                    folder_path.set_style(state.theme.option_primary),
                ])
            },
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
                    (Confirmation::Delete, KeyCode::Char('d')) => {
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
                        run_active_profile(state, terminal);
                    }
                    _ => {}
                }
            } else {
                let profiles_count = state.profiles.len();
                let mut active_profile = state.profiles.get_mut(state.active_profile_idx);
                match k.code {
                    KeyCode::Esc | KeyCode::Char('q') => state.should_exit = true,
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
                        if let Some(profile) = active_profile
                            && profile.build_cmd(true).is_some()
                        {
                            // Hints new users that files are added separately, not after Enter
                            if profile.files.is_empty() && profile.last_played.is_none() {
                                state.pending_confirmation = Some(Confirmation::EmptyRun);
                            } else {
                                run_active_profile(state, terminal);
                            }
                        }
                    }
                    KeyCode::Char('a') if k.modifiers.contains(KeyModifiers::ALT) => {
                        if profiles_count > 0 {
                            state.screenshot_action =
                                cycle(&ScreenshotAction::ALL, state.screenshot_action);
                        }
                    }
                    KeyCode::Char('a') => {
                        state.profiles.push(create_new_profile(state));
                        state.active_profile_idx = state.profiles.len() - 1;
                    }
                    KeyCode::Char('d') if profiles_count > 0 => {
                        state.pending_confirmation = Some(Confirmation::Delete);
                    }
                    KeyCode::Left | KeyCode::Char('h') => {
                        handle_page_nav(state, -1);
                    }
                    KeyCode::Right | KeyCode::Char('l') => {
                        handle_page_nav(state, 1);
                    }
                    KeyCode::Char('g')
                        if k.modifiers.contains(KeyModifiers::ALT)
                            && profiles_count > 0
                            && state.screenshot_action != ScreenshotAction::None =>
                    {
                        state.screenshot_mode = cycle(&ScreenshotMode::ALL, state.screenshot_mode);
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
                        cd_to_path_or_home(
                            &mut state.file_explorer,
                            active_profile
                                .and_then(|p| p.iwad.as_ref())
                                .or(state.last_iwad_path.as_ref())
                                .cloned(),
                        );
                        state.active_screen = Screen::IwadFileBrowser;
                    }
                    KeyCode::Char('f')
                        if k.modifiers.contains(KeyModifiers::ALT) && profiles_count > 0 =>
                    {
                        cd_to_path_or_home(
                            &mut state.file_explorer,
                            state.screenshot_folder.clone().into(),
                        );
                        state.active_screen = Screen::ScreenshotFolderBrowser;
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
                        }
                    }
                    KeyCode::Char('c') if profiles_count > 0 => {
                        if k.modifiers.contains(KeyModifiers::ALT) {
                            state.color_scheme = cycle(&ThemeType::ALL, state.color_scheme);
                        } else {
                            if let Some(cmd) =
                                active_profile.as_deref().and_then(|p| p.build_cmd(true))
                            {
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

/// Shorter sessions (e.g. crashes, quick config checks) leave playtime stats untouched.
const MIN_COUNTED_SESSION: Duration = Duration::from_secs(60);

fn run_active_profile(state: &mut State, terminal: &mut DefaultTerminal) {
    let Some(profile) = state.profiles.get_mut(state.active_profile_idx) else {
        return;
    };
    if let Some(mut cmd) = profile.build_cmd(true) {
        info!(
            "Launching profile \"{}\": {:?}",
            profile.display_title(),
            cmd
        );
        // flatpak run fails if its --cwd is missing, as it is before the app's first run,
        // and granting a missing screenshots folder would leave the port unable to save there
        if let Some(sourceport @ Sourceport::Flatpak { .. }) = &profile.sourceport {
            let dirs = [
                sourceport.flatpak_data_dir(),
                get_screenshots_folder(sourceport),
            ];
            for dir in dirs.into_iter().flatten() {
                if let Err(e) = fs::create_dir_all(&dir) {
                    warn!("Failed to create {dir:?}: {e}");
                }
            }
        }
        let started_at = Instant::now();
        let started_at_local = Local::now();
        restore_terminal();
        let status = cmd.spawn().unwrap().wait().unwrap();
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
        if session_playtime >= MIN_COUNTED_SESSION {
            profile.last_played = Some(started_at_local);
            profile.last_session_playtime = session_playtime;
            profile.total_playtime = profile.total_playtime.add(session_playtime);
        } else {
            info!(
                "Session shorter than {}, not counted",
                format_playtime(MIN_COUNTED_SESSION)
            );
        }
        if state.screenshot_action != ScreenshotAction::None {
            let target_folder = match state.screenshot_mode {
                ScreenshotMode::SingleFolder => PathBuf::from(&state.screenshot_folder),
                ScreenshotMode::PerProfile => {
                    PathBuf::from(&state.screenshot_folder).join(profile.display_title())
                }
            };
            match profile.sourceport.as_ref().and_then(get_screenshots_folder) {
                Some(screenshots_folder) => {
                    if let Err(e) = copy_screenshots(
                        &screenshots_folder,
                        &target_folder,
                        started_at_local,
                        state.screenshot_action == ScreenshotAction::Move,
                    ) {
                        error!(
                            "Failed to transfer screenshots from {:?} to {:?}: {}",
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
        *terminal = init_terminal();
    }
}

fn handle_profile_nav(state: &mut State, offset: i32) {
    if state.profiles.is_empty() {
        return;
    }
    state.active_profile_idx =
        wrap_index_offset(state.active_profile_idx, offset, state.profiles.len());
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

fn create_new_profile(state: &State) -> Profile {
    let default_profile = Profile {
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
    let active_profile_created_at = state
        .profiles
        .get(state.active_profile_idx)
        .map(|p| p.created_at);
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
    if let Some(created_at) = active_profile_created_at {
        state.active_profile_idx = state
            .profiles
            .iter()
            .enumerate()
            .find(|(_, p)| p.created_at == created_at)
            .map_or(0, |(idx, _)| idx);
    }
}

fn format_playtime(duration: Duration) -> String {
    let minutes = duration.as_secs() / 60;
    let hours = minutes / 60;
    format!("{}h {}m", hours, minutes - hours * 60)
}
