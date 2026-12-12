use chrono::prelude::*;
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use log::{info, warn};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout,
    },
    style::{Styled, Stylize},
    text::{Line, Text},
    widgets::{Block, List, ListState, Padding, Paragraph, Wrap},
};
use std::{
    fs,
    ops::Add,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::{
    Context, State,
    helpers::{cd_to_path_or_home, wrap_index_offset},
    profile::{Profile, ProfileSorting, WrapperMode},
    screens::Screen,
    screens::proton_picker::find_installed_proton_runners,
    screenshots::*,
    theme::ThemeType,
};

const STATS_DATE_FORMAT: &str = "%d %b %Y, %H:%M";

pub fn render_main_screen(state: &State, context: &mut Context, frame: &mut Frame) {
    let toplevel_layout = Layout::vertical([Fill(1), Length(1)]);
    let [main_area, hints_area] = toplevel_layout.areas(frame.area());

    if state.should_confirm_deletion {
        frame.render_widget(
            Line::from(vec![
                " Press ".bg(context.theme.hint_bg),
                "D".bg(context.theme.hint_bg).fg(context.theme.hotkey_fg),
                " again to confirm ".bg(context.theme.hint_bg),
            ])
            .centered(),
            hints_area,
        );
    } else {
        let mut nav_line = Line::from(vec![
            " Up/Down, J/K, Tab: "
                .bg(context.theme.hint_bg)
                .fg(context.theme.hotkey_fg),
            "Navigate ".bg(context.theme.hint_bg),
        ]);
        let mut run_line = Line::from(vec![
            " R: ".bg(context.theme.hint_bg).fg(context.theme.hotkey_fg),
            "Run ".bg(context.theme.hint_bg),
        ]);
        let mut manage_line = Line::from(vec![
            " A: ".bg(context.theme.hint_bg).fg(context.theme.hotkey_fg),
            "Add ".bg(context.theme.hint_bg),
            " ".into(),
            " D: ".bg(context.theme.hint_bg).fg(context.theme.hotkey_fg),
            "Delete ".bg(context.theme.hint_bg),
        ]);
        let mut extra_line = Line::from(vec![
            " /:".bg(context.theme.hint_bg).fg(context.theme.hotkey_fg),
            " About ".bg(context.theme.hint_bg),
            " ".into(),
            " Q:".bg(context.theme.hint_bg).fg(context.theme.hotkey_fg),
            " Quit ".bg(context.theme.hint_bg),
        ]);
        let total_width =
            nav_line.width() + run_line.width() + manage_line.width() + extra_line.width();
        if total_width as u16 >= frame.area().width {
            nav_line = Line::from(vec![
                " Up/Down, J/K, Tab "
                    .bg(context.theme.hint_bg)
                    .fg(context.theme.hotkey_fg),
            ]);
            run_line = Line::from(vec![
                " R ".bg(context.theme.hint_bg).fg(context.theme.hotkey_fg),
            ]);
            manage_line = Line::from(vec![
                " A ".bg(context.theme.hint_bg).fg(context.theme.hotkey_fg),
                " ".into(),
                " D ".bg(context.theme.hint_bg).fg(context.theme.hotkey_fg),
            ]);
            extra_line = Line::from(vec![
                " / ".bg(context.theme.hint_bg).fg(context.theme.hotkey_fg),
                " ".into(),
                " Q ".bg(context.theme.hint_bg).fg(context.theme.hotkey_fg),
            ]);
        }
        let hints_layout = Layout::horizontal([
            Length(nav_line.width() as u16),
            Fill(1),
            Length(run_line.width() as u16),
            Fill(1),
            Length(manage_line.width() as u16),
            Fill(1),
            Length(extra_line.width() as u16),
        ]);
        let [nav_area, _, run_area, _, manage_area, _, extra_area] = hints_layout.areas(hints_area);
        frame.render_widget(nav_line, nav_area);
        frame.render_widget(run_line, run_area);
        frame.render_widget(manage_line, manage_area);
        frame.render_widget(extra_line, extra_area);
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
        .border_style(context.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Profile ".set_style(context.theme.block_header));
    let profiles_inner_area = profiles_block.inner(profiles_area);
    let profiles_list = List::new(state.profiles.iter().map(|p| p.title.clone()))
        .style(context.theme.profile_secondary)
        .highlight_style(context.theme.profile_primary)
        .highlight_symbol("> ");
    let mut profiles_list_state =
        ListState::default().with_selected(Some(state.active_profile_idx));
    frame.render_widget(profiles_block, profiles_area);
    frame.render_stateful_widget(profiles_list, profiles_inner_area, &mut profiles_list_state);

    let sourceport_block = Block::bordered()
        .border_style(context.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " S: "
                .set_style(context.theme.block_header)
                .fg(context.theme.hotkey_fg),
            "Sourceport ".set_style(context.theme.block_header),
        ]));
    let sourceport_inner_area = sourceport_block.inner(sourceport_area);
    let sourceport_path = active_profile
        .and_then(|p| p.sourceport.clone())
        .unwrap_or(String::new());
    frame.render_widget(sourceport_block, sourceport_area);
    frame.render_widget(
        Text::from(if fs::exists(&sourceport_path).unwrap_or(false) {
            sourceport_path.set_style(context.theme.sourceport)
        } else {
            sourceport_path.set_style(context.theme.file_error)
        }),
        sourceport_inner_area,
    );

    let iwad_block = Block::bordered()
        .border_style(context.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " I: "
                .set_style(context.theme.block_header)
                .fg(context.theme.hotkey_fg),
            "IWAD ".set_style(context.theme.block_header),
        ]));
    let iwad_inner_area = iwad_block.inner(iwad_area);
    let iwad_path = active_profile
        .and_then(|p| p.iwad.clone())
        .unwrap_or(String::new());
    frame.render_widget(iwad_block, iwad_area);
    frame.render_widget(
        if fs::exists(&iwad_path).unwrap_or(false) {
            iwad_path.set_style(context.theme.file_primary)
        } else {
            iwad_path.set_style(context.theme.file_error)
        },
        iwad_inner_area,
    );

    let files_block = Block::bordered()
        .border_style(context.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " F: "
                .set_style(context.theme.block_header)
                .fg(context.theme.hotkey_fg),
            "Files ".set_style(context.theme.block_header),
        ]));
    let files_inner_area = files_block.inner(files_area);
    let files_list = List::new(active_profile_files.into_iter().map(|f| {
        if fs::exists(&f).unwrap_or(false) {
            if active_profile
                .and_then(|p| p.primary_file.as_ref())
                .map_or(false, |pf| pf == &f)
            {
                f.set_style(context.theme.file_primary)
            } else {
                f.set_style(context.theme.file_secondary)
            }
        } else {
            f.set_style(context.theme.file_error)
        }
    }));
    let mut files_list_state = ListState::default().with_selected(Some(state.active_file_idx));
    frame.render_widget(files_block, files_area);
    frame.render_stateful_widget(files_list, files_inner_area, &mut files_list_state);

    let wrappers_block = Block::bordered()
        .border_style(context.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " Wrappers ".set_style(context.theme.block_header),
        ]));
    frame.render_widget(&wrappers_block, wrappers_area);
    frame.render_widget(
        List::new(vec![
            Line::from(vec![
                "M: ".fg(context.theme.hotkey_fg),
                "Mangohud:  ".into(),
                active_profile
                    .and_then(|p| {
                        p.mangohud_mode
                            .map(|m| m.to_string().set_style(context.theme.wrapper_on))
                    })
                    .unwrap_or("No".set_style(context.theme.wrapper_off)),
            ]),
            Line::from(vec![
                "P: ".fg(context.theme.hotkey_fg),
                "Prime-Run: ".into(),
                active_profile
                    .and_then(|p| {
                        p.primerun_mode
                            .map(|m| m.to_string().set_style(context.theme.wrapper_on))
                    })
                    .unwrap_or("No".set_style(context.theme.wrapper_off)),
            ]),
            Line::from(vec![
                "U: ".fg(context.theme.hotkey_fg),
                "Umu-Run:   ".into(),
                active_profile
                    .and_then(|p| p.umu_protonpath.as_ref())
                    .and_then(|p| {
                        Path::new(p)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_string())
                    })
                    .map_or("No".set_style(context.theme.wrapper_off), |p| {
                        p.set_style(context.theme.proton_version)
                    }),
            ]),
        ]),
        wrappers_block.inner(wrappers_area),
    );

    // TODO: use and parse levelstat with supported sourceports
    let stats_block = Block::bordered()
        .border_style(context.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Stats ".set_style(context.theme.block_header));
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
                    .set_style(context.theme.stat_secondary),
            ]),
            Line::from(vec![
                "Total playtime: ".into(),
                active_profile
                    .map_or_else(|| "-".to_string(), |p| format_playtime(p.total_playtime))
                    .set_style(context.theme.stat_primary),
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
                    .set_style(context.theme.stat_secondary),
            ]),
            Line::from(vec![
                "Created:     ".into(),
                active_profile
                    .map_or_else(
                        || "-".to_string(),
                        |p| p.created_at.format(STATS_DATE_FORMAT).to_string(),
                    )
                    .set_style(context.theme.stat_primary),
            ]),
        ]),
        stats_block.inner(stats_area),
    );
    let commandline_paragraph = Paragraph::new(
        context
            .commandline
            .as_ref()
            .map(|c| format!("{:?}", c))
            .unwrap_or_default()
            .set_style(context.theme.commandline_preview),
    )
    .block(
        Block::bordered()
            .border_style(context.theme.block_border)
            .padding(Padding::uniform(1))
            .title(Line::from(vec![
                " Commandline ".set_style(context.theme.block_header),
            ]))
            .title_bottom(
                Line::from(if state.just_copied_commandline {
                    vec![" Copied! ".set_style(context.theme.option_primary)]
                } else {
                    vec![" C: ".set_style(context.theme.hotkey_fg), "Copy ".into()]
                })
                .right_aligned(),
            ),
    )
    .wrap(Wrap { trim: true });
    frame.render_widget(commandline_paragraph, commandline_area);

    let options_block = Block::bordered()
        .border_style(context.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " Options ".set_style(context.theme.block_header),
        ]));
    frame.render_widget(&options_block, options_area);
    frame.render_widget(
        List::new(vec![
            Line::from(vec![
                "Alt+C: ".fg(context.theme.hotkey_fg),
                "Color scheme:       ".into(),
                format!("{:?}", state.color_scheme).set_style(context.theme.option_primary),
            ]),
            Line::from(vec![
                "Alt+O: ".fg(context.theme.hotkey_fg),
                "Profile ordering:   ".into(),
                format!("{:?}", state.profile_ordering).set_style(
                    if state.profile_ordering == ProfileSorting::Manual {
                        context.theme.option_secondary
                    } else {
                        context.theme.option_primary
                    },
                ),
            ]),
            Line::from(vec![
                "Alt+A: ".fg(context.theme.hotkey_fg),
                "Screenshot action:  ".into(),
                format!("{:?}", state.screenshot_action).set_style(context.theme.option_primary),
            ]),
            if state.screenshot_action == ScreenshotAction::None {
                Line::from(vec![])
            } else {
                Line::from(vec![
                    "Alt+G: ".fg(context.theme.hotkey_fg),
                    "Screenshot groups:  ".into(),
                    format!("{:?}", state.screenshot_mode).set_style(context.theme.option_primary),
                ])
            },
            if state.screenshot_action == ScreenshotAction::None {
                Line::from(vec![])
            } else {
                Line::from(vec![
                    "Alt+F: ".fg(context.theme.hotkey_fg),
                    "Screenshot folder:  ".into(),
                    format!("{}", state.screenshot_folder).set_style(context.theme.option_primary),
                ])
            },
        ]),
        options_block.inner(options_area),
    );
}

pub fn handle_main_screen_event(
    event: &Event,
    mut state: &mut State,
    context: &mut Context,
    terminal: &mut DefaultTerminal,
) {
    match event {
        Event::Key(k) if k.kind == KeyEventKind::Press => {
            if state.should_confirm_deletion {
                match k.code {
                    KeyCode::Char('d') => {
                        state.profiles.remove(state.active_profile_idx);
                        if state.active_profile_idx == state.profiles.len()
                            && state.active_profile_idx > 0
                        {
                            state.active_profile_idx -= 1;
                        }
                    }
                    _ => {}
                }
                state.should_confirm_deletion = false;
            } else {
                let profiles_count = state.profiles.len();
                let mut active_profile = state.profiles.get_mut(state.active_profile_idx);
                match k.code {
                    KeyCode::Esc | KeyCode::Char('q') => state.should_exit = true,
                    KeyCode::Tab => {
                        handle_profile_nav(&mut state, 1);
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
                    KeyCode::Char('r') => {
                        if let Some(profile) = active_profile {
                            if let Some(cmd) = &mut context.commandline {
                                info!("Launching profile \"{}\": {:?}", profile.title, cmd);
                                let now = Instant::now();
                                profile.last_played = Some(Local::now());
                                ratatui::restore();
                                let status = cmd.spawn().unwrap().wait().unwrap();
                                profile.last_session_playtime = now.elapsed();
                                let playtime = format_playtime(profile.last_session_playtime);
                                if status.success() {
                                    info!(
                                        "Profile \"{}\" exited after {}",
                                        profile.title, playtime
                                    );
                                } else {
                                    warn!(
                                        "Profile \"{}\" exited after {} with {}",
                                        profile.title, playtime, status
                                    );
                                }
                                profile.total_playtime =
                                    profile.total_playtime.add(profile.last_session_playtime);
                                if state.screenshot_action != ScreenshotAction::None {
                                    let screenshots_folder = get_screenshots_folder(
                                        context,
                                        profile.sourceport.as_ref().unwrap(),
                                    )
                                    .unwrap();
                                    match state.screenshot_mode {
                                        ScreenshotMode::SingleFolder => {
                                            copy_screenshots(
                                                context,
                                                screenshots_folder,
                                                &state.screenshot_folder,
                                                profile.last_played.unwrap(),
                                                state.screenshot_action == ScreenshotAction::Move,
                                            )
                                            .unwrap();
                                        }
                                        ScreenshotMode::FolderPerProfile => {
                                            copy_screenshots(
                                                context,
                                                screenshots_folder,
                                                PathBuf::from(&state.screenshot_folder)
                                                    .join(&profile.title),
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
                        state.should_confirm_deletion = true;
                    }
                    KeyCode::Char('s') if profiles_count > 0 => {
                        cd_to_path_or_home(
                            &mut context.file_explorer,
                            active_profile
                                .and_then(|p| p.sourceport.as_ref())
                                .or(state.last_sourceport_path.as_ref())
                                .cloned(),
                        );
                        state.active_screen = Screen::SourceportPicker;
                    }
                    KeyCode::Char('i') if profiles_count > 0 => {
                        cd_to_path_or_home(
                            &mut context.file_explorer,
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
                                &mut context.file_explorer,
                                state.screenshot_folder.clone().into(),
                            );
                            state.active_screen = Screen::ScreenshotFolderPicker;
                        } else {
                            state.active_screen = Screen::FileManager;
                        }
                    }
                    KeyCode::Char('u') if profiles_count > 0 => {
                        context.proton_runners = find_installed_proton_runners();
                        if let Some(profile) = &active_profile {
                            state.active_proton_idx = context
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
                    KeyCode::Char('c') if profiles_count > 0 => {
                        if k.modifiers.contains(KeyModifiers::ALT) {
                            state.color_scheme = toggle_color_scheme(state.color_scheme);
                        } else {
                            if let Some(cmd) = context.commandline.as_ref() {
                                state.just_copied_commandline = true;
                                context.clipboard.set_text(format!("{:?}", cmd)).unwrap();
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
        title: "New profile".to_string(),
        sourceport: state.last_sourceport_path.clone(),
        iwad: state.last_iwad_path.clone(),
        created_at: Local::now(),
        ..Default::default()
    };
    if let Some(profile) = state.profiles.get(state.active_profile_idx) {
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
    }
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
