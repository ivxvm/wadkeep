use arboard::Clipboard;
use chrono::prelude::*;
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use log::{info, warn};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout, Rect,
    },
    style::{Styled, Stylize},
    text::{Line, Text},
    widgets::{Block, List, ListState, Padding},
};
use std::{
    fs,
    ops::Add,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::{
    State, build_cmd,
    helpers::{cd_to_path_or_home, wrap_index_offset},
    profile::{Profile, ProfileSorting, WrapperMode},
    screens::proton_picker::find_installed_proton_runners,
    screens::{Screen, hint_spans, render_hints},
    screenshots::*,
    theme::ThemeType,
    widgets::text_input::{TextInput, TextInputAction, render_wrapped},
};

const STATS_DATE_FORMAT: &str = "%d %b %Y, %H:%M";

/// Action awaiting a repeated keypress before it's carried out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Confirmation {
    Delete,
    EmptyRun,
}

pub fn render_main_screen(state: &State, frame: &mut Frame) {
    let toplevel_layout = Layout::vertical([Fill(1), Length(1)]);
    let [main_area, hints_area] = toplevel_layout.areas(frame.area());

    let is_editing = state.extra_args_input.is_some() || state.title_input.is_some();
    if is_editing {
        render_hints(
            frame,
            hints_area,
            &state.theme,
            &[
                &[("Left/Right, Home/End", "Move Cursor")],
                &[("Enter", "Save")],
                &[("Esc", "Cancel")],
            ],
        );
    } else if let Some(confirmation) = state.pending_confirmation {
        let (prefix, key, suffix) = match confirmation {
            Confirmation::Delete => (" Press ", "D", " again to confirm "),
            Confirmation::EmptyRun => (
                " Profile is empty, press ",
                "Enter",
                " again to confirm running it ",
            ),
        };
        frame.render_widget(
            Line::from(vec![
                prefix.bg(state.theme.hint_bg),
                key.bg(state.theme.hint_bg).fg(state.theme.hotkey_fg),
                suffix.bg(state.theme.hint_bg),
            ])
            .centered(),
            hints_area,
        );
    } else {
        // Profiles can only be reordered with manual sorting
        let nav_hints: &[(&str, &str)] = if state.profile_ordering == ProfileSorting::Manual {
            &[
                ("Up/Down, J/K, Tab", "Navigate"),
                ("Shift+Navigate", "Reorder"),
            ]
        } else {
            &[("Up/Down, J/K, Tab", "Navigate")]
        };
        render_hints(
            frame,
            hints_area,
            &state.theme,
            &[
                nav_hints,
                &[("Enter", "Run"), ("Space", "Rename")],
                &[("A", "Add"), ("D", "Delete")],
                &[("/", "About"), ("Esc, Q", "Quit")],
            ],
        );
    }

    let main_layout = Layout::horizontal([Fill(1); 2]);
    let [profiles_area, details_area] = main_layout.areas(main_area);

    let active_profile = state.profiles.get(state.active_profile_idx);
    let active_profile_files = active_profile.map(|p| p.files.clone()).unwrap_or_default();

    let profile_details_layout = Layout::vertical(vec![
        Length(5),
        Length(5),
        Length(u16::max(active_profile_files.len() as u16 + 4, 5)),
        Length(7),
        Length(9),
        Fill(1),
        Fill(1),
    ]);
    let [
        sourceport_area,
        iwad_area,
        files_area,
        wrappers_area,
        stats_area,
        commandline_area,
        options_area,
    ] = profile_details_layout.areas(details_area);

    let profiles_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Profile ".set_style(state.theme.block_header));
    let profiles_inner_area = profiles_block.inner(profiles_area);
    const HIGHLIGHT_SYMBOL: &str = "> ";
    let profiles_list = List::new(state.profiles.iter().enumerate().map(|(i, p)| {
        if state.title_input.is_some() && i == state.active_profile_idx {
            "" // Title input is drawn over it
        } else {
            p.display_title()
        }
    }))
    .style(state.theme.profile_secondary)
    .highlight_style(state.theme.profile_primary)
    .highlight_symbol(HIGHLIGHT_SYMBOL);
    let mut profiles_list_state =
        ListState::default().with_selected(Some(state.active_profile_idx));
    frame.render_widget(profiles_block, profiles_area);
    frame.render_stateful_widget(profiles_list, profiles_inner_area, &mut profiles_list_state);
    if let Some(input) = &state.title_input {
        let row = state
            .active_profile_idx
            .saturating_sub(profiles_list_state.offset()) as u16;
        let symbol_width = HIGHLIGHT_SYMBOL.len() as u16;
        if row < profiles_inner_area.height && symbol_width < profiles_inner_area.width {
            let input_area = Rect::new(
                profiles_inner_area.x + symbol_width,
                profiles_inner_area.y + row,
                profiles_inner_area.width - symbol_width,
                1,
            );
            input.render_after(frame, input_area, &[], state.theme.profile_primary);
        }
    }

    let sourceport_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " S: "
                .set_style(state.theme.block_header)
                .fg(state.theme.hotkey_fg),
            "Sourceport ".set_style(state.theme.block_header),
        ]));
    let sourceport_inner_area = sourceport_block.inner(sourceport_area);
    let sourceport_path = active_profile
        .and_then(|p| p.sourceport.clone())
        .unwrap_or(String::new());
    frame.render_widget(sourceport_block, sourceport_area);
    frame.render_widget(
        Text::from(if fs::exists(&sourceport_path).unwrap_or(false) {
            sourceport_path.set_style(state.theme.sourceport)
        } else {
            sourceport_path.set_style(state.theme.file_error)
        }),
        sourceport_inner_area,
    );

    let iwad_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " I: "
                .set_style(state.theme.block_header)
                .fg(state.theme.hotkey_fg),
            "IWAD ".set_style(state.theme.block_header),
        ]));
    let iwad_inner_area = iwad_block.inner(iwad_area);
    let iwad_path = active_profile
        .and_then(|p| p.iwad.clone())
        .unwrap_or(String::new());
    frame.render_widget(iwad_block, iwad_area);
    frame.render_widget(
        if fs::exists(&iwad_path).unwrap_or(false) {
            iwad_path.set_style(state.theme.file_primary)
        } else {
            iwad_path.set_style(state.theme.file_error)
        },
        iwad_inner_area,
    );

    let files_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " F: "
                .set_style(state.theme.block_header)
                .fg(state.theme.hotkey_fg),
            "Files ".set_style(state.theme.block_header),
        ]));
    let files_inner_area = files_block.inner(files_area);
    let files_list = List::new(active_profile_files.into_iter().map(|f| {
        if fs::exists(&f).unwrap_or(false) {
            if active_profile
                .and_then(|p| p.primary_file.as_ref())
                .map_or(false, |pf| pf == &f)
            {
                f.set_style(state.theme.file_primary)
            } else {
                f.set_style(state.theme.file_secondary)
            }
        } else {
            f.set_style(state.theme.file_error)
        }
    }));
    let mut files_list_state = ListState::default().with_selected(Some(state.active_file_idx));
    frame.render_widget(files_block, files_area);
    frame.render_stateful_widget(files_list, files_inner_area, &mut files_list_state);

    let wrappers_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " Wrappers ".set_style(state.theme.block_header),
        ]));
    frame.render_widget(&wrappers_block, wrappers_area);
    frame.render_widget(
        List::new(vec![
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
                "U: ".fg(state.theme.hotkey_fg),
                "Umu-Run:   ".into(),
                active_profile
                    .and_then(|p| p.umu_protonpath.as_ref())
                    .and_then(|p| {
                        Path::new(p)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_string())
                    })
                    .map_or("No".set_style(state.theme.wrapper_off), |p| {
                        p.set_style(state.theme.proton_version)
                    }),
            ]),
        ]),
        wrappers_block.inner(wrappers_area),
    );

    // TODO: use and parse levelstat with supported sourceports
    let stats_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Stats ".set_style(state.theme.block_header));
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
    let mut commandline_hints = Vec::new();
    if !is_editing {
        commandline_hints.push(" ".into());
        commandline_hints.extend(hint_spans(&state.theme, "E", "Extra"));
        commandline_hints.push(" ".into());
        if state.just_copied_commandline {
            commandline_hints.push(
                " Copied! "
                    .set_style(state.theme.option_primary)
                    .bg(state.theme.hint_bg),
            );
        } else {
            commandline_hints.extend(hint_spans(&state.theme, "C", "Copy"));
        }
        commandline_hints.push(" ".into());
    }
    let commandline_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " Commandline ".set_style(state.theme.block_header),
        ]))
        .title_bottom(Line::from(commandline_hints).right_aligned());
    let commandline_inner_area = commandline_block.inner(commandline_area);
    frame.render_widget(commandline_block, commandline_area);
    let base_commandline = active_profile
        .and_then(|p| build_cmd(p, false))
        .map(|c| format!("{:?}", c))
        .unwrap_or_default();
    let extra_args = active_profile.and_then(|p| p.extra_args.as_deref());
    let separator = if base_commandline.is_empty() { "" } else { " " };
    let base_style = state.theme.commandline_preview;
    let extra_style = state.theme.option_primary;
    match &state.extra_args_input {
        Some(input) => input.render_after(
            frame,
            commandline_inner_area,
            &[(&base_commandline, base_style), (separator, base_style)],
            extra_style,
        ),
        None => {
            let mut segments = vec![(base_commandline.as_str(), base_style)];
            if let Some(extra_args) = extra_args {
                segments.extend([(separator, base_style), (extra_args, extra_style)]);
            }
            render_wrapped(frame, commandline_inner_area, &segments, None);
        }
    }

    let options_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " Options ".set_style(state.theme.block_header),
        ]));
    frame.render_widget(&options_block, options_area);
    frame.render_widget(
        List::new(vec![
            Line::from(vec![
                "Alt+C: ".fg(state.theme.hotkey_fg),
                "Color scheme:       ".into(),
                format!("{:?}", state.color_scheme).set_style(state.theme.option_primary),
            ]),
            Line::from(vec![
                "Alt+O: ".fg(state.theme.hotkey_fg),
                "Profile ordering:   ".into(),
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
                "Screenshot action:  ".into(),
                format!("{:?}", state.screenshot_action).set_style(state.theme.option_primary),
            ]),
            if state.screenshot_action == ScreenshotAction::None {
                Line::from(vec![])
            } else {
                Line::from(vec![
                    "Alt+G: ".fg(state.theme.hotkey_fg),
                    "Screenshot groups:  ".into(),
                    format!("{:?}", state.screenshot_mode).set_style(state.theme.option_primary),
                ])
            },
            if state.screenshot_action == ScreenshotAction::None {
                Line::from(vec![])
            } else {
                Line::from(vec![
                    "Alt+F: ".fg(state.theme.hotkey_fg),
                    "Screenshot folder:  ".into(),
                    format!("{}", state.screenshot_folder).set_style(state.theme.option_primary),
                ])
            },
        ]),
        options_block.inner(options_area),
    );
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
                        if state.active_profile_idx == state.profiles.len()
                            && state.active_profile_idx > 0
                        {
                            state.active_profile_idx -= 1;
                        }
                    }
                    (Confirmation::EmptyRun, KeyCode::Enter) => {
                        if let Some(profile) = state.profiles.get_mut(state.active_profile_idx) {
                            profile.is_vanilla = true;
                        }
                        run_active_profile(state, terminal);
                    }
                    _ => {}
                }
            } else {
                let profiles_count = state.profiles.len();
                let mut active_profile = state.profiles.get_mut(state.active_profile_idx);
                match k.code {
                    KeyCode::Esc | KeyCode::Char('q') => state.should_exit = true,
                    KeyCode::Tab => {
                        handle_profile_nav(&mut state, 1);
                    }
                    KeyCode::BackTab /* Shift+Tab */ => {
                        if state.profile_ordering == ProfileSorting::Manual {
                            handle_profile_swap(&mut state, 1);
                        } else {
                            handle_profile_nav(&mut state, 1);
                        }
                    }
                    KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('K') => {
                        if k.modifiers.contains(KeyModifiers::SHIFT)
                            && state.profile_ordering == ProfileSorting::Manual
                        {
                            handle_profile_swap(&mut state, -1);
                        } else {
                            handle_profile_nav(&mut state, -1);
                        }
                    }
                    KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('J') => {
                        if k.modifiers.contains(KeyModifiers::SHIFT)
                            && state.profile_ordering == ProfileSorting::Manual
                        {
                            handle_profile_swap(&mut state, 1);
                        } else {
                            handle_profile_nav(&mut state, 1);
                        }
                    }
                    KeyCode::Enter => {
                        if let Some(profile) = active_profile
                            && build_cmd(profile, true).is_some()
                        {
                            if profile.files.is_empty() && !profile.is_vanilla {
                                state.pending_confirmation = Some(Confirmation::EmptyRun);
                            } else {
                                run_active_profile(state, terminal);
                            }
                        }
                    }
                    KeyCode::Char('a') => {
                        if k.modifiers.contains(KeyModifiers::ALT) && profiles_count > 0 {
                            state.screenshot_action =
                                toggle_screenshot_action(state.screenshot_action);
                        } else {
                            state.profiles.push(create_new_profile(state));
                            state.active_profile_idx = state.profiles.len() - 1;
                        }
                    }
                    KeyCode::Char('g')
                        if k.modifiers.contains(KeyModifiers::ALT)
                            && profiles_count > 0
                            && state.screenshot_action != ScreenshotAction::None =>
                    {
                        state.screenshot_mode = toggle_screenshot_mode(state.screenshot_mode);
                    }
                    KeyCode::Char('d') => {
                        state.pending_confirmation = Some(Confirmation::Delete);
                    }
                    KeyCode::Char(' ') if profiles_count > 0 => {
                        if let Some(profile) = &active_profile {
                            state.title_input = Some(TextInput::new(profile.display_title()));
                        }
                    }
                    KeyCode::Char('s') if profiles_count > 0 => {
                        cd_to_path_or_home(
                            &mut state.file_explorer,
                            active_profile
                                .and_then(|p| p.sourceport.as_ref())
                                .or(state.last_sourceport_path.as_ref())
                                .cloned(),
                        );
                        state.active_screen = Screen::SourceportPicker;
                    }
                    KeyCode::Char('i') if profiles_count > 0 => {
                        cd_to_path_or_home(
                            &mut state.file_explorer,
                            active_profile
                                .and_then(|p| p.iwad.as_ref())
                                .or(state.last_iwad_path.as_ref())
                                .cloned(),
                        );
                        state.active_screen = Screen::IwadPicker;
                    }
                    KeyCode::Char('f') if profiles_count > 0 => {
                        if k.modifiers.contains(KeyModifiers::ALT) {
                            cd_to_path_or_home(
                                &mut state.file_explorer,
                                state.screenshot_folder.clone().into(),
                            );
                            state.active_screen = Screen::ScreenshotFolderPicker;
                        } else {
                            state.active_screen = Screen::FileManager;
                        }
                    }
                    KeyCode::Char('u') if profiles_count > 0 => {
                        state.proton_runners = find_installed_proton_runners();
                        if let Some(profile) = &active_profile {
                            state.active_proton_idx = state
                                .proton_runners
                                .iter()
                                .enumerate()
                                .find(|(_, r)| {
                                    profile.umu_protonpath.as_ref().map_or(false, |p| *r == p)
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
                            state.color_scheme = toggle_color_scheme(state.color_scheme);
                        } else {
                            if let Some(cmd) = active_profile.as_deref().and_then(|p| build_cmd(p, true)) {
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
                            profile.mangohud_mode = toggle_wrapper_mode(profile.mangohud_mode);
                        }
                    }
                    KeyCode::Char('p') if profiles_count > 0 => {
                        if let Some(profile) = &mut active_profile {
                            profile.primerun_mode = toggle_wrapper_mode(profile.primerun_mode);
                        }
                    }
                    KeyCode::Char('o') if profiles_count > 0 => {
                        if k.modifiers.contains(KeyModifiers::ALT) {
                            state.profile_ordering =
                                toggle_profile_ordering(state.profile_ordering);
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

fn run_active_profile(state: &mut State, terminal: &mut DefaultTerminal) {
    let Some(profile) = state.profiles.get_mut(state.active_profile_idx) else {
        return;
    };
    if let Some(mut cmd) = build_cmd(profile, true) {
        info!(
            "Launching profile \"{}\": {:?}",
            profile.display_title(),
            cmd
        );
        let now = Instant::now();
        profile.last_played = Some(Local::now());
        ratatui::restore();
        let status = cmd.spawn().unwrap().wait().unwrap();
        profile.last_session_playtime = now.elapsed();
        let playtime = format_playtime(profile.last_session_playtime);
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
        profile.total_playtime = profile.total_playtime.add(profile.last_session_playtime);
        if state.screenshot_action != ScreenshotAction::None {
            let screenshots_folder =
                get_screenshots_folder(profile.sourceport.as_ref().unwrap()).unwrap();
            match state.screenshot_mode {
                ScreenshotMode::SingleFolder => {
                    copy_screenshots(
                        screenshots_folder,
                        &state.screenshot_folder,
                        profile.last_played.unwrap(),
                        state.screenshot_action == ScreenshotAction::Move,
                    )
                    .unwrap();
                }
                ScreenshotMode::FolderPerProfile => {
                    copy_screenshots(
                        screenshots_folder,
                        PathBuf::from(&state.screenshot_folder).join(profile.display_title()),
                        profile.last_played.unwrap(),
                        state.screenshot_action == ScreenshotAction::Move,
                    )
                    .unwrap();
                }
            }
        }
        sort_profiles(state);
        *terminal = ratatui::init();
    }
}

fn handle_profile_nav(state: &mut State, offset: i32) {
    state.active_profile_idx =
        wrap_index_offset(state.active_profile_idx, offset, state.profiles.len());
    let active_profile = &mut state.profiles[state.active_profile_idx];
    if !active_profile.is_initialized {
        active_profile.invalidate();
    }
}

fn handle_profile_swap(state: &mut State, offset: i32) {
    let new_idx = wrap_index_offset(state.active_profile_idx, offset, state.profiles.len());
    state.profiles.swap(state.active_profile_idx, new_idx);
    state.active_profile_idx = new_idx;
}

fn create_new_profile(state: &State) -> Profile {
    let default_profile = Profile {
        sourceport: state.last_sourceport_path.clone(),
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

fn toggle_wrapper_mode(mode: Option<WrapperMode>) -> Option<WrapperMode> {
    match mode {
        None => Some(WrapperMode::Env),
        Some(WrapperMode::Env) => Some(WrapperMode::Bin),
        Some(WrapperMode::Bin) => None,
    }
}

fn toggle_profile_ordering(mode: ProfileSorting) -> ProfileSorting {
    match mode {
        ProfileSorting::Recency => ProfileSorting::Playtime,
        ProfileSorting::Playtime => ProfileSorting::Manual,
        ProfileSorting::Manual => ProfileSorting::Recency,
    }
}

fn toggle_screenshot_action(mode: ScreenshotAction) -> ScreenshotAction {
    match mode {
        ScreenshotAction::None => ScreenshotAction::Move,
        ScreenshotAction::Move => ScreenshotAction::Copy,
        ScreenshotAction::Copy => ScreenshotAction::None,
    }
}

fn toggle_screenshot_mode(mode: ScreenshotMode) -> ScreenshotMode {
    match mode {
        ScreenshotMode::FolderPerProfile => ScreenshotMode::SingleFolder,
        ScreenshotMode::SingleFolder => ScreenshotMode::FolderPerProfile,
    }
}

fn toggle_color_scheme(mode: ThemeType) -> ThemeType {
    match mode {
        ThemeType::Native => ThemeType::Alternative,
        ThemeType::Alternative => ThemeType::BlackAndWhite,
        ThemeType::BlackAndWhite => ThemeType::Custom,
        ThemeType::Custom => ThemeType::Native,
    }
}
