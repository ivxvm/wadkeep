use arboard::Clipboard;
use chrono::prelude::*;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use log::{error, info, warn};
use ratatui::{
    DefaultTerminal, Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout, Margin, Rect,
    },
    style::{Style, Styled, Stylize},
    text::{Line, Span},
    widgets::{Block, List, ListState, Padding},
};
use std::{
    fs,
    ops::Add,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};
use uuid::Uuid;

use crate::{
    State,
    complevel::complevel_name,
    components::confirmation::{Confirmation, render_confirmation},
    components::file_explorer::cd_to_path_or_home,
    components::hints::{border_hints, hint_spans, render_hints, split_off_hints},
    components::text_input::{TextInput, TextInputAction},
    demos::{Demo, demo_name, recorded_demos, save_demo_file, write_levelstat},
    helpers::{cycle, ellipsize_path, init_terminal, restore_terminal, wrap_index_offset},
    levelstat::{LevelstatSession, clear_levelstat, fitting_sessions, read_levelstat},
    profile::{
        Launch, Profile, ProfileSorting, WrapperMode, extra_complevel, extra_skill, extra_tics,
    },
    screens::Screen,
    screens::about_screen::open_about_screen,
    screens::demo_manager::open_demo_manager,
    screens::iwad_picker::open_iwad_picker,
    screens::levelstat_screen::{levelstat_lines, open_levelstat_screen},
    screens::main_layout::{MainLayout, SECTION_CHROME, paginate_sections},
    screens::proton_picker::open_proton_picker,
    screens::sourceport_picker::open_sourceport_picker,
    screens::warp_screen::{open_warp_screen, skill_label},
    screenshots::*,
    sourceport::{Longtics, Sourceport},
    theme::{Theme, ThemeType},
    titles::{load_profile_files, refresh_profile, rename_profile},
    warp::SKILLS,
};

/// In place of a commandline that can't be built
pub const NEEDS_SOURCEPORT_AND_IWAD: &str = "Select sourceport and IWAD first";
pub const STATS_DATE_FORMAT: &str = "%d %b %Y, %H:%M";

pub fn render_main_screen(state: &State, frame: &mut Frame) {
    let is_editing = state.extra_args_input.is_some()
        || state.title_input.is_some()
        || state.profile_filter_input.is_some();
    let confirmation = state.pending_confirmation.filter(|_| !is_editing);

    let active_profile = active_visible_profile(state);
    let active_profile_files = active_profile.map(|p| p.files.clone()).unwrap_or_default();

    let base_commandline = active_profile
        .and_then(|p| {
            let launch = Launch::Play {
                record: p.recording,
                warp: None,
            };
            p.build_cmd(&state.profiles_dir, false, launch)
        })
        .map(|c| format!("{:?}", c));
    let commandline_prefix = |collapsed: bool| {
        commandline_prefix(
            &state.theme,
            base_commandline.as_deref(),
            NEEDS_SOURCEPORT_AND_IWAD,
            collapsed,
        )
    };
    let commandline_input = commandline_input(state, active_profile);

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
    let mut hints = main_hints(state, 1);
    let [mut main_area, mut hints_area] = split_off_hints(frame.area(), &hints);
    let mut main_layout = build_layout(main_area);
    // The screens hint can take another hints row, which only hides more sections
    if !main_layout.hidden_sections.is_empty() {
        hints = main_hints(state, 2);
        [main_area, hints_area] = split_off_hints(frame.area(), &hints);
        main_layout = build_layout(main_area);
    }
    let hidden_pages = paginate_sections(main_area.height, &main_layout.hidden_sections);
    let main_page_count = 1 + hidden_pages.len();
    hints = main_hints(state, main_page_count); // As wide for any count above 1
    state.main_page_count.set(main_page_count);
    let main_page = state.main_page.min(main_page_count - 1);
    if main_page > 0 {
        main_layout = MainLayout::hidden_page(main_area, &hidden_pages[main_page - 1]);
    }
    match (confirmation, &state.title_error) {
        (Some(confirmation), _) => {
            render_confirmation(frame, hints_area, &state.theme, confirmation)
        }
        (None, Some(error)) => {
            let style = state.theme.file_error.bg(state.theme.hint_bg);
            let line = Line::from(format!(" {error} ").set_style(style));
            frame.render_widget(line.centered(), hints_area);
        }
        (None, None) => render_hints(frame, hints_area, &state.theme, &hints),
    }

    let profiles_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1));
    let profiles_inner_area = profiles_block.inner(main_layout.profiles_area);
    let page_size = (profiles_inner_area.height as usize).max(1);
    let visible_profiles = visible_profile_indices(state);
    let page_count = visible_profiles.len().div_ceil(page_size);
    let selected_position =
        (visible_profiles.iter()).position(|&idx| idx == state.active_profile_idx);
    let page_start = selected_position.unwrap_or(0) / page_size * page_size;

    let mut profiles_block = profiles_block.title(" Profile ".set_style(state.theme.block_header));
    if page_count > 1 {
        let page = format!(" {}/{page_count} ", page_start / page_size + 1);
        profiles_block = profiles_block
            .title(Line::from(page.set_style(state.theme.block_header)).right_aligned());
    }
    const HIGHLIGHT_SYMBOL: &str = "> ";
    let page_profiles = visible_profiles.iter().skip(page_start).take(page_size);
    let profiles_list = List::new(page_profiles.map(|&idx| {
        if state.title_input.is_some() && idx == state.active_profile_idx {
            "" // Title input is drawn over it
        } else {
            state.profiles[idx].display_title()
        }
    }))
    .style(state.theme.profile_secondary)
    .highlight_style(state.theme.profile_primary)
    .highlight_symbol(HIGHLIGHT_SYMBOL);
    let selected_row = selected_position.map(|position| position - page_start);
    let mut profiles_list_state = ListState::default().with_selected(selected_row);
    frame.render_widget(profiles_block, main_layout.profiles_area);
    render_profile_filter(state, frame, main_layout.profiles_area, is_editing);
    frame.render_stateful_widget(profiles_list, profiles_inner_area, &mut profiles_list_state);
    // Drawn over the list, as its style would replace the text's color
    if visible_profiles.is_empty() {
        let text = match state.profiles.is_empty() {
            true => "No profiles added",
            false => "No matching profiles",
        };
        frame.render_widget(text.set_style(state.theme.placeholder), profiles_inner_area);
    }
    // Drawn over the list, as its highlight style would replace the details' color
    let rows = profiles_inner_area.rows();
    let details: Vec<[String; 3]> = (visible_profiles.iter())
        .map(|&idx| profile_details(&state.profiles[idx]))
        .collect();
    // Across all pages, so that columns stay in place when paging
    let [_, levels_width, playtime_width] =
        [0, 1, 2].map(|column| details.iter().map(|d| d[column].len()).max().unwrap_or(0));
    // From the most columns to the fewest, each as text by row
    let page_details = details.iter().skip(page_start).take(page_size);
    let column_sets: [Vec<String>; 3] = [
        (page_details.clone())
            .map(|[sourceport, levels, playtime]| {
                format!("{sourceport}  {levels:>levels_width$}  {playtime:>playtime_width$}")
            })
            .collect(),
        (page_details.clone())
            .map(|[_, levels, playtime]| format!("{levels}  {playtime:>playtime_width$}"))
            .collect(),
        page_details.map(|[_, levels, _]| levels.clone()).collect(),
    ];
    let fits = |(&idx, text): (&usize, &String)| {
        const GAP: usize = 2;
        let title_width = Span::raw(state.profiles[idx].display_title()).width();
        HIGHLIGHT_SYMBOL.len() + title_width + GAP + Span::raw(text).width()
            <= profiles_inner_area.width as usize
    };
    // A column is shown only if it fits in every row of the page
    let fitting = (column_sets.iter())
        .find(|texts| visible_profiles[page_start..].iter().zip(*texts).all(fits));
    for (row, (text, row_area)) in fitting.into_iter().flatten().zip(rows).enumerate() {
        if state.title_input.is_none() || Some(row) != selected_row {
            let line = Line::from(text.as_str().set_style(state.theme.placeholder));
            frame.render_widget(line.right_aligned(), row_area);
        }
    }
    if let Some(input) = &state.title_input
        && let Some(selected_row) = selected_row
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
    } else {
        frame.render_widget(
            "No sourceport selected".set_style(state.theme.placeholder),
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
        state.theme.file_secondary
    } else {
        state.theme.file_error
    };
    frame.render_widget(iwad_block, main_layout.iwad_area);
    let iwad_text = if iwad_path.is_empty() {
        "No IWAD selected".set_style(state.theme.placeholder)
    } else {
        ellipsize_path(&iwad_path, iwad_inner_area.width as usize).set_style(iwad_style)
    };
    frame.render_widget(iwad_text, iwad_inner_area);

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
    if active_profile.is_none_or(|p| p.files.is_empty()) {
        frame.render_widget(
            "No files added".set_style(state.theme.placeholder),
            files_inner_area,
        );
    }

    render_profile_options(
        state,
        frame,
        main_layout.profile_options_area,
        active_profile,
        false,
    );
    let levelstat_height =
        (main_layout.levelstat_area).map_or(0, |a| a.height.saturating_sub(SECTION_CHROME));
    let shown_sessions = match active_profile.filter(|p| p.supports_levelstat()) {
        Some(profile) => fitting_sessions(&profile.levelstats, levelstat_height as usize),
        None => 0,
    };
    state.levelstat_shown_sessions.set(shown_sessions);
    if let Some(demos_area) = main_layout.demos_area {
        render_demos(state, frame, demos_area, active_profile);
    }

    let stats_area = main_layout.stats_area;
    let stats_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Stats ".set_style(state.theme.block_header));
    frame.render_widget(&stats_block, stats_area);
    let playtime = |of: fn(&Profile) -> Duration| {
        active_profile.map_or_else(|| "-".to_string(), |p| format_playtime(of(p)))
    };
    let last_playtime = playtime(|p| p.last_session_playtime);
    let total_playtime = playtime(|p| p.total_playtime);
    let playtime_width = last_playtime.len().max(total_playtime.len());
    frame.render_widget(
        List::new(vec![
            Line::from(vec![
                "Last session:   ".into(),
                format!("{last_playtime:>playtime_width$}").set_style(state.theme.stat_secondary),
            ]),
            Line::from(vec![
                "Total playtime: ".into(),
                format!("{total_playtime:>playtime_width$}").set_style(state.theme.stat_primary),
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
    if let (Some(levelstat_area), Some(profile)) = (main_layout.levelstat_area, active_profile) {
        render_levelstat(state, frame, levelstat_area, profile, shown_sessions);
    }
    render_commandline(
        state,
        frame,
        main_layout.commandline_area,
        &commandline_prefix(main_layout.commandline_collapsed),
        &commandline_input,
        is_editing,
    );

    render_global_options(state, frame, main_layout.global_options_area);
}

/// Its hotkeys are handled by `handle_profile_option_key`. `is_warp` is as in `launch_skill`.
pub fn render_profile_options(
    state: &State,
    frame: &mut Frame,
    area: Rect,
    profile: Option<&Profile>,
    is_warp: bool,
) {
    let complevel_style = match profile {
        Some(p) if !p.supports_complevel() => state.theme.placeholder,
        Some(p) if p.usable_complevel().is_some() => state.theme.wrapper_on,
        _ => state.theme.file_secondary,
    };
    let complevel = profile
        .map_or("Auto".into(), complevel_label)
        .set_style(complevel_style);
    let skill_style = match profile.and_then(|p| p.skill) {
        Some(_) => state.theme.wrapper_on,
        None => state.theme.file_secondary,
    };
    let skill = profile
        .map_or("Auto".into(), |p| launch_skill_label(p, is_warp))
        .set_style(skill_style);
    let tics_style = match profile {
        Some(p) if p.longtics_choices().len() == 1 => state.theme.placeholder,
        Some(p) if p.usable_longtics().is_some() => state.theme.wrapper_on,
        _ => state.theme.file_secondary,
    };
    let tics = profile
        .map_or("Auto".into(), tics_label)
        .set_style(tics_style);
    let profile_options_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " Profile options ".set_style(state.theme.block_header),
        ]));
    frame.render_widget(&profile_options_block, area);
    frame.render_widget(
        List::new(vec![
            Line::from(vec![
                "Ctrl+L: ".fg(state.theme.hotkey_fg),
                "Complevel: ".into(),
                complevel,
            ]),
            Line::from(vec![
                "Ctrl+S: ".fg(state.theme.hotkey_fg),
                "Skill:     ".into(),
                skill,
            ]),
            Line::from(vec![
                "Ctrl+T: ".fg(state.theme.hotkey_fg),
                "Tics:      ".into(),
                tics,
            ]),
            Line::from(vec![
                "Ctrl+U: ".fg(state.theme.hotkey_fg),
                "Umu-Run:   ".into(),
                profile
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
                "Ctrl+P: ".fg(state.theme.hotkey_fg),
                "Prime-Run: ".into(),
                profile
                    .and_then(|p| {
                        p.primerun_mode
                            .map(|m| m.to_string().set_style(state.theme.wrapper_on))
                    })
                    .unwrap_or("No".set_style(state.theme.wrapper_off)),
            ]),
            Line::from(vec![
                "Ctrl+H: ".fg(state.theme.hotkey_fg),
                "Mangohud:  ".into(),
                profile
                    .and_then(|p| {
                        p.mangohud_mode
                            .map(|m| m.to_string().set_style(state.theme.wrapper_on))
                    })
                    .unwrap_or("No".set_style(state.theme.wrapper_off)),
            ]),
        ]),
        profile_options_block.inner(area),
    );
}

/// Its hotkeys are handled by `handle_global_option_key`.
fn render_global_options(state: &State, frame: &mut Frame, area: Rect) {
    let global_options_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " Global options ".set_style(state.theme.block_header),
        ]));
    frame.render_widget(&global_options_block, area);
    let global_options_inner_area = global_options_block.inner(area);
    let full_labels = [
        "Color scheme:      ",
        "Profile ordering:  ",
        "Screenshot folder: ",
        "Demo folder:       ",
    ];
    let short_labels = ["Colors: ", "Order:  ", "Shots:  ", "Demos:  "];
    // With short labels, the last resort, a folder too long even as `.../name` shows as `...`
    let folder_line = |key: &'static str, label: &'static str, folder: &str, last_resort: bool| {
        let width = (global_options_inner_area.width as usize)
            .saturating_sub(key.len() + label.chars().count());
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
        .all(|line| line.width() <= global_options_inner_area.width as usize);
    let lines = if fits {
        full_lines
    } else {
        option_lines(short_labels, true)
    };
    frame.render_widget(List::new(lines), global_options_inner_area);
}

/// The commandline to show before the extra args, "..." if `collapsed`.
pub fn commandline_prefix<'a>(
    theme: &Theme,
    base: Option<&'a str>,
    placeholder: &'a str,
    collapsed: bool,
) -> [(&'a str, Style); 1] {
    [match base {
        Some(_) if collapsed => ("...", theme.commandline_preview),
        Some(base) => (base, theme.commandline_preview),
        None => (placeholder, theme.placeholder),
    }]
}

/// The extra args being edited, else the saved ones.
pub fn commandline_input(state: &State, profile: Option<&Profile>) -> TextInput {
    state.extra_args_input.clone().unwrap_or_else(|| {
        TextInput::new(
            profile
                .and_then(|p| p.extra_args.as_deref())
                .unwrap_or_default(),
        )
    })
}

/// `is_editing` is whether any text input has focus, not only the extra args.
pub fn render_commandline(
    state: &State,
    frame: &mut Frame,
    area: Rect,
    prefix: &[(&str, Style)],
    input: &TextInput,
    is_editing: bool,
) {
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
            area.width,
        ));
    let commandline_inner_area = commandline_block.inner(area);
    frame.render_widget(commandline_block, area);
    input.render(
        frame,
        commandline_inner_area,
        prefix,
        state.theme.option_primary,
        state.extra_args_input.is_some(),
    );
}

/// What a launch passes: "Boom", "Auto (Boom)" if chosen automatically, just "Auto" if
/// nothing is passed, or the extra args' own argument.
pub fn complevel_label(profile: &Profile) -> String {
    if let Some(arg) = extra_complevel(&profile.extra_args_list()) {
        return format!("{arg} (extra args)");
    }
    if !profile.supports_complevel() {
        return "Not supported".to_string();
    }
    let passed = profile
        .launch_complevel(profile.recording)
        .map(complevel_name);
    match (passed, profile.usable_complevel()) {
        (Some(name), Some(_)) => name.to_string(),
        (Some(name), None) => format!("Auto ({name})"),
        (None, _) => "Auto".to_string(),
    }
}

/// Like `complevel_label`: "4: Ultra-Violence", "Auto (4: Ultra-Violence)" or "Auto".
pub fn launch_skill_label(profile: &Profile, is_warp: bool) -> String {
    if let Some(arg) = extra_skill(&profile.extra_args_list()) {
        return format!("{arg} (extra args)");
    }
    let passed =
        (profile.launch_skill(profile.recording, is_warp)).map(|s| skill_label(profile, s));
    match (passed, profile.skill) {
        (Some(label), Some(_)) => label,
        (Some(label), None) => format!("Auto ({label})"),
        (None, _) => "Auto".to_string(),
    }
}

/// Like `complevel_label`: "Long", "Short", "Auto (Long)" or "Auto"; "Long only" if it's fixed.
pub fn tics_label(profile: &Profile) -> String {
    if let Some(arg) = extra_tics(&profile.extra_args_list()) {
        return format!("{arg} (extra args)");
    }
    let label = match profile.usable_longtics() {
        Some(true) => "Long",
        Some(false) => "Short",
        None if profile.longtics_choices().len() == 1 => match profile.longtics_support() {
            Longtics::Always => "Long only",
            _ => "Not supported",
        },
        None if !profile.recording => "Auto",
        None if profile.records_longtics() => "Auto (Long)",
        None => "Auto (Short)",
    };
    label.to_string()
}

/// Bottom hints while a value that Enter saves is being edited
pub const TEXT_INPUT_HINTS: &[&[(&str, &str)]] = &[
    &[("Left/Right, Home/End", "Move Cursor")],
    &[("Ctrl+W", "Delete Word")],
    &[("Enter", "Save")],
    &[("Esc", "Cancel")],
];

/// Bottom hints, none during a confirmation, which takes their place.
fn main_hints(state: &State, page_count: usize) -> Vec<Vec<(&'static str, &'static str)>> {
    if state.extra_args_input.is_some() || state.title_input.is_some() {
        return TEXT_INPUT_HINTS
            .iter()
            .map(|group| group.to_vec())
            .collect();
    }
    if state.profile_filter_input.is_some() {
        return vec![
            vec![("Left/Right, Home/End", "Move Cursor")],
            vec![("Ctrl+W", "Delete Word")],
            vec![("Enter", "Apply")],
            vec![("Esc", "Cancel")],
        ];
    }
    if state.pending_confirmation.is_some() {
        return Vec::new();
    }
    let mut nav = vec![("Up/Down, J/K, Tab", "Navigate")];
    // Profiles can only be reordered with manual sorting
    if state.profile_ordering == ProfileSorting::Manual {
        nav.push(("Ctrl+Navigate", "Reorder"));
    }
    // Last, so that on two rows it goes below navigation
    let screens_key = match page_count {
        0 | 1 => None,
        2 => Some("F1-F2"),
        3 => Some("F1-F3"),
        4 => Some("F1-F4"),
        5 => Some("F1-F5"),
        _ => Some("F1-F6"), // Each of the 5 hideable sections on its own page
    };
    if let Some(key) = screens_key {
        nav.push((key, "Screens"));
    }
    let mut hints = vec![nav];
    let active_profile = active_visible_profile(state);
    if active_profile.is_none() {
        hints.push(vec![("A", "Add")]);
    } else {
        hints.push(vec![("Enter", "Run"), ("Space", "Rename")]);
        if active_profile.is_some_and(Profile::has_setup) {
            hints.push(vec![("W", "Warp"), ("S", "Setup")]);
        } else {
            hints.push(vec![("W", "Warp")]);
        }
        hints.push(vec![("A", "Add"), ("X", "Delete")]);
    }
    hints.push(vec![("/", "About"), ("Esc, Q", "Quit")]);
    hints
}

/// On the bottom border of the profiles section at `area`: a plain hint without a filter,
/// else the hint with the filter's text, editable in place.
fn render_profile_filter(state: &State, frame: &mut Frame, area: Rect, is_editing: bool) {
    let Some(border_area) = area.inner(Margin::new(1 /* corners */, 0)).rows().last() else {
        return;
    };
    let filter = current_profile_filter(state);
    if filter.is_empty() && state.profile_filter_input.is_none() {
        let hints: &[(&str, &str)] = if is_editing { &[] } else { &[("F", "Filter")] };
        let line = border_hints(&state.theme, hints, None, area.width);
        frame.render_widget(line, border_area);
        return;
    }
    let [key, label] = hint_spans(&state.theme, "F", "Filter:");
    let full_width = Span::raw(filter).width() + 1 /* cursor past the end */;
    let width_for = |label_width: usize| {
        (border_area.width as usize)
            .saturating_sub(key.width() + label_width + 2 /* margins */)
    };
    let with_label = full_width <= width_for(label.width());
    let width = full_width.min(width_for(if with_label { label.width() } else { 0 }));
    let style = state.theme.option_primary.bg(state.theme.hint_bg);

    let mut spans = vec![" ".into(), key];
    if with_label {
        spans.push(label);
    }
    spans.push(Span::styled(" ".repeat(width), style)); // The input is drawn over it
    spans.push(" ".into());
    frame.render_widget(Line::from(spans).right_aligned(), border_area);

    let input_area = Rect {
        x: border_area.right().saturating_sub(width as u16 + 1),
        width: width as u16,
        ..border_area
    };
    match &state.profile_filter_input {
        Some(input) => input.render(frame, input_area, &[], style, true),
        None => TextInput::new(filter).render(frame, input_area, &[], style, false),
    }
}

/// A section's entries count, for the right of its top border.
pub fn total_title<'a>(theme: &Theme, count: usize) -> Line<'a> {
    Line::from(format!(" {count} total ").set_style(theme.block_header)).right_aligned()
}

/// The latest `shown` sessions, those that fit.
fn render_levelstat(state: &State, frame: &mut Frame, area: Rect, profile: &Profile, shown: usize) {
    let title = Line::from(vec![
        " L: "
            .set_style(state.theme.block_header)
            .fg(state.theme.hotkey_fg),
        "Levelstat ".set_style(state.theme.block_header),
    ]);
    let block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(title)
        .title(total_title(&state.theme, profile.levelstats.len()));
    let inner_area = block.inner(area);
    frame.render_widget(block, area);
    if profile.levelstats.is_empty() {
        frame.render_widget(
            "No levels completed yet".set_style(state.theme.placeholder),
            inner_area,
        );
        return;
    }
    let lines = (profile.levelstats[..shown].iter()).flat_map(|s| levelstat_lines(&state.theme, s));
    frame.render_widget(List::new(lines), inner_area);
}

/// Latest personal demos, then external ones, as many as fit.
fn render_demos(state: &State, frame: &mut Frame, area: Rect, profile: Option<&Profile>) {
    // A hint with its value, on the bottom border like other hints
    let recording_hint = |with_label: bool| {
        let (value, style) = if profile.is_some_and(|p| p.recording) {
            ("On ", state.theme.wrapper_on)
        } else {
            ("Off ", state.theme.wrapper_off)
        };
        let [key, label] = hint_spans(&state.theme, "R", "Recording:");
        let value = Span::styled(value, style.bg(state.theme.hint_bg));
        let spans = match with_label {
            true => vec![" ".into(), key, label, value, " ".into()],
            false => vec![" ".into(), key, value, " ".into()],
        };
        Line::from(spans).right_aligned()
    };
    let demos_title = Line::from(vec![
        " D: "
            .set_style(state.theme.block_header)
            .fg(state.theme.hotkey_fg),
        "Demos ".set_style(state.theme.block_header),
    ]);
    let full_recording_hint = recording_hint(true);
    let recording_hint = match full_recording_hint.width() + 2 /* corners */ <= area.width as usize
    {
        true => full_recording_hint,
        false => recording_hint(false),
    };
    let block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(demos_title)
        .title(profile.map_or_else(Line::default, |p| {
            total_title(
                &state.theme,
                p.personal_demos.len() + p.external_demos.len(),
            )
        }))
        .title_bottom(recording_hint);
    let inner_area = block.inner(area);
    frame.render_widget(block, area);
    let demos = profile.map_or(&[][..], |p| &p.personal_demos);
    let external_demos = profile.map_or(&[][..], |p| &p.external_demos);
    if demos.is_empty() && external_demos.is_empty() {
        frame.render_widget(
            "No demos recorded".set_style(state.theme.placeholder),
            inner_area,
        );
        return;
    }
    let style = |path: &str, style| match fs::exists(path).unwrap_or(false) {
        true => style,
        false => state.theme.file_error,
    };
    let personal = (demos.iter().rev())
        .map(|d| Line::from(d.stem().set_style(style(&d.path, state.theme.file_primary))));
    let external = external_demos.iter().map(|path| {
        let stem = Path::new(path).file_stem().and_then(|s| s.to_str());
        Line::from(
            stem.unwrap_or(path)
                .set_style(style(path, state.theme.sourceport)),
        )
    });
    frame.render_widget(List::new(personal.chain(external)), inner_area);
}

pub fn handle_main_screen_event(
    event: &Event,
    mut state: &mut State,
    terminal: &mut DefaultTerminal,
) {
    match event {
        Event::Key(k) if k.kind == KeyEventKind::Press => {
            if state.extra_args_input.is_some() {
                handle_extra_args_key(k, state);
            } else if let Some(input) = state.title_input.as_mut() {
                state.title_error = None;
                match input.handle_key(k) {
                    TextInputAction::Submit => {
                        let title = input.value().to_string();
                        match rename_profile(state, state.active_profile_idx, &title) {
                            Ok(()) => state.title_input = None,
                            Err(e) => state.title_error = Some(e),
                        }
                    }
                    TextInputAction::Cancel => state.title_input = None,
                    TextInputAction::None => {}
                }
            } else if let Some(input) = state.profile_filter_input.as_mut() {
                match input.handle_key(k) {
                    TextInputAction::Submit => {
                        state.profile_filter = input.value().to_string();
                        state.profile_filter_input = None;
                    }
                    TextInputAction::Cancel => state.profile_filter_input = None,
                    TextInputAction::None => {}
                }
            } else if let Some(confirmation) = state.pending_confirmation.take() {
                match (confirmation, k.code) {
                    (Confirmation::Delete, KeyCode::Char('x')) => {
                        state.profiles.remove(state.active_profile_idx);
                        select_visible_profile(state);
                    }
                    (Confirmation::EmptyRun, KeyCode::Enter) => {
                        run_active_profile(state, terminal, Run::Play);
                    }
                    _ => {}
                }
            } else {
                let active_profile = (state.profiles.get_mut(state.active_profile_idx))
                    .filter(|p| matches_filter(p, &state.profile_filter));
                let has_active_profile = active_profile.is_some();
                let is_ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
                let is_alt = k.modifiers.contains(KeyModifiers::ALT);
                match k.code {
                    KeyCode::Esc | KeyCode::Char('q') => state.should_exit = true,
                    KeyCode::Char('/') => open_about_screen(state),
                    KeyCode::F(n) if (1..=state.main_page_count.get()).contains(&(n as usize)) => {
                        state.main_page = n as usize - 1;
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
                    KeyCode::Char('l' | 's' | 't' | 'u' | 'p' | 'h')
                        if is_ctrl && has_active_profile =>
                    {
                        handle_profile_option_key(k, state);
                    }
                    KeyCode::Char('c' | 'o' | 's' | 'd') if is_alt => {
                        handle_global_option_key(k, state);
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
                    KeyCode::Char('a') if !is_alt => {
                        state.profiles.push(create_new_profile(state));
                        state.active_profile_idx = state.profiles.len() - 1;
                        refresh_profile(state, state.active_profile_idx);
                        state.profile_filter.clear(); // It could hide the new profile
                    }
                    KeyCode::Char('f') => {
                        state.profile_filter_input = Some(TextInput::new(&state.profile_filter));
                    }
                    KeyCode::Char('w') if has_active_profile => open_warp_screen(state),
                    KeyCode::Char('s')
                        if active_profile.as_deref().is_some_and(Profile::has_setup) =>
                    {
                        run_active_profile_setup(state, terminal);
                    }
                    KeyCode::Char('x') if has_active_profile => {
                        state.pending_confirmation = Some(Confirmation::Delete);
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
                    KeyCode::Char(' ') if has_active_profile => {
                        if let Some(profile) = &active_profile {
                            state.title_input = Some(TextInput::new(profile.display_title()));
                        }
                    }
                    KeyCode::Char('1') if has_active_profile => {
                        open_sourceport_picker(state);
                    }
                    KeyCode::Char('2') if has_active_profile => {
                        open_iwad_picker(state);
                    }
                    KeyCode::Char('3') if has_active_profile => {
                        state.active_screen = Screen::FileManager;
                    }
                    KeyCode::Char('e') if has_active_profile => {
                        edit_extra_args(state);
                        state.main_page = 0; // Commandline is on the main page
                    }
                    KeyCode::Char('c') => {
                        if let Some(cmd) = active_profile.as_deref().and_then(|p| {
                            let launch = Launch::Play {
                                record: p.recording,
                                warp: None,
                            };
                            p.build_cmd(&state.profiles_dir, true, launch)
                        }) {
                            copy_commandline(state, &cmd);
                        }
                    }
                    KeyCode::Char('l')
                        if active_profile
                            .as_deref()
                            .is_some_and(Profile::supports_levelstat) =>
                    {
                        open_levelstat_screen(state);
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// Changes a profile option by its hotkey, `false` if `key` isn't one.
pub fn handle_profile_option_key(key: &KeyEvent, state: &mut State) -> bool {
    if !key.modifiers.contains(KeyModifiers::CONTROL) {
        return false;
    }
    let Some(profile) = state.profiles.get_mut(state.active_profile_idx) else {
        return false;
    };
    match key.code {
        KeyCode::Char('l') => {
            if profile.supports_complevel() {
                profile.complevel = cycle(&profile.complevel_choices(), profile.complevel);
            }
        }
        KeyCode::Char('s') => {
            let skills: Vec<_> = std::iter::once(None).chain(SKILLS.map(Some)).collect();
            profile.skill = cycle(&skills, profile.skill);
        }
        KeyCode::Char('t') => {
            let choices = profile.longtics_choices();
            if choices.len() > 1 {
                profile.longtics = cycle(&choices, profile.usable_longtics());
            }
        }
        KeyCode::Char('u') => open_proton_picker(state),
        KeyCode::Char('p') => {
            profile.primerun_mode = cycle(&WrapperMode::ALL, profile.primerun_mode);
        }
        KeyCode::Char('h') /* Ctrl+M is Enter in many terminals */ => {
            profile.mangohud_mode = cycle(&WrapperMode::ALL, profile.mangohud_mode);
        }
        _ => return false,
    }
    true
}

/// Changes a global option by its hotkey, which is with Alt.
fn handle_global_option_key(key: &KeyEvent, state: &mut State) {
    match key.code {
        KeyCode::Char('c') => state.color_scheme = cycle(&ThemeType::ALL, state.color_scheme),
        KeyCode::Char('o') => {
            state.profile_ordering = cycle(&ProfileSorting::ALL, state.profile_ordering);
            sort_profiles(state);
        }
        KeyCode::Char('s') => {
            let folder = state.screenshot_folder.clone();
            open_folder_browser(state, Screen::ScreenshotFolderBrowser, folder);
        }
        KeyCode::Char('d') => {
            let folder = state.demo_folder.clone();
            open_folder_browser(state, Screen::DemoFolderBrowser, folder);
        }
        _ => {}
    }
}

fn open_folder_browser(state: &mut State, browser: Screen, folder: String) {
    cd_to_path_or_home(
        &mut state.file_explorer,
        &mut state.file_explorer_path,
        Some(folder),
    );
    state.active_screen = browser;
}

pub fn edit_extra_args(state: &mut State) {
    if let Some(profile) = state.profiles.get(state.active_profile_idx) {
        let extra_args = profile.extra_args.clone().unwrap_or_default();
        state.extra_args_input = Some(TextInput::new(extra_args));
    }
}

/// Handles a key while the extra args are being edited.
pub fn handle_extra_args_key(key: &KeyEvent, state: &mut State) {
    let Some(input) = state.extra_args_input.as_mut() else {
        return;
    };
    match input.handle_key(key) {
        TextInputAction::Submit => {
            if let Some(profile) = state.profiles.get_mut(state.active_profile_idx) {
                profile.set_extra_args(input.value());
            }
            state.extra_args_input = None;
        }
        TextInputAction::Cancel => state.extra_args_input = None,
        TextInputAction::None => {}
    }
}

pub fn copy_commandline(state: &mut State, cmd: &Command) {
    state.just_copied_commandline = true;
    state
        .clipboard
        .get_or_insert_with(|| Clipboard::new().unwrap())
        .set_text(format!("{cmd:?}"))
        .unwrap();
}

/// Shorter sessions (e.g. crashes, quick config checks) leave stats and levelstat untouched,
/// unless they recorded a demo or completed a level.
const MIN_COUNTED_SESSION: Duration = Duration::from_secs(60);

pub enum Run<'a> {
    Play,
    /// To a map
    Warp(&'a str),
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

fn run_active_profile_setup(state: &mut State, terminal: &mut DefaultTerminal) {
    restore_terminal();
    if let Err(e) = run_profile_setup(state, state.active_profile_idx) {
        error!("{e}");
    }
    *terminal = init_terminal();
}

/// Runs the profile's sourceport setup tool. Expects the terminal free for it.
fn run_profile_setup(state: &State, idx: usize) -> Result<(), String> {
    let Some(profile) = state.profiles.get(idx) else {
        return Err("no profile selected".into());
    };
    let Some(mut cmd) = profile.build_setup_cmd(&state.profiles_dir) else {
        return Err(format!(
            "sourceport of profile `{}` has no setup tool",
            profile.display_title()
        ));
    };
    if profile.ignores_protonpath() {
        warn!("{IGNORED_PROTON_WARNING}");
    }
    info!(
        "Running setup of profile \"{}\": {:?}",
        profile.display_title(),
        cmd
    );
    let work_dir = profile.work_dir(&state.profiles_dir);
    if let Err(e) = fs::create_dir_all(&work_dir) {
        warn!("Failed to create {work_dir:?}: {e}");
    }
    if let Some(setup) = profile.sourceport.as_ref().and_then(Sourceport::setup) {
        setup.ensure_executable();
    }
    let status = cmd
        .spawn()
        .and_then(|mut child| child.wait())
        .map_err(|e| format!("failed to run {:?}: {e}", cmd.get_program()))?;
    if !status.success() {
        warn!("Setup exited with {status}");
    }
    Ok(())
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
        Run::Warp(map) => Launch::Play {
            record,
            warp: Some(map),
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
    if let Some(sourceport) = &profile.sourceport {
        sourceport.ensure_executable();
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
        if record || completed_levels || session_playtime >= MIN_COUNTED_SESSION {
            profile.last_played = Some(started_at_local);
            profile.last_session_playtime = session_playtime;
            profile.total_playtime = profile.total_playtime.add(session_playtime);
            if profile.supports_levelstat() {
                let session = levelstat.unwrap_or_else(|| LevelstatSession {
                    started_at: started_at_local,
                    lines: Vec::new(),
                });
                info!("Saved levelstat of {} levels", session.lines.len());
                profile.levelstats.insert(0, session);
            }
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
            let stem = match recorded.len() {
                1 => session_stem.clone(),
                _ => format!("{session_stem}, attempt {}", attempt + 1),
            };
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

/// The filter in effect: the one being typed, else the applied one.
fn current_profile_filter(state: &State) -> &str {
    (state.profile_filter_input.as_ref()).map_or(&state.profile_filter, TextInput::value)
}

fn matches_filter(profile: &Profile, filter: &str) -> bool {
    let title = profile.display_title().to_lowercase();
    title.contains(&filter.to_lowercase())
}

/// Indices into `state.profiles` of those matching the filter.
fn visible_profile_indices(state: &State) -> Vec<usize> {
    let filter = current_profile_filter(state);
    (state.profiles.iter().enumerate())
        .filter(|(_, p)| matches_filter(p, filter))
        .map(|(idx, _)| idx)
        .collect()
}

/// `None` if the filter hides it, which happens only when nothing matches.
fn active_visible_profile(state: &State) -> Option<&Profile> {
    (state.profiles.get(state.active_profile_idx))
        .filter(|p| matches_filter(p, current_profile_filter(state)))
}

/// If the selected profile is hidden by the filter or was deleted, selects the next visible
/// one, or the last one if there's none after it.
pub fn select_visible_profile(state: &mut State) {
    let visible = visible_profile_indices(state);
    let next = (visible.iter()).find(|&&idx| idx >= state.active_profile_idx);
    match next.or(visible.last()) {
        Some(&idx) => select_profile(state, idx),
        None => {
            let last_idx = state.profiles.len().saturating_sub(1);
            state.active_profile_idx = state.active_profile_idx.min(last_idx);
        }
    }
}

fn select_profile(state: &mut State, idx: usize) {
    state.active_profile_idx = idx;
    if !state.profiles[idx].is_initialized {
        load_profile_files(state, idx);
    }
}

/// The visible profile `offset` rows away from the selected one, wrapping around.
fn visible_neighbor(state: &State, offset: i32) -> Option<usize> {
    let visible = visible_profile_indices(state);
    let position = (visible.iter()).position(|&idx| idx == state.active_profile_idx)?;
    Some(visible[wrap_index_offset(position, offset, visible.len())])
}

fn handle_profile_nav(state: &mut State, offset: i32) {
    if let Some(idx) = visible_neighbor(state, offset) {
        select_profile(state, idx);
    }
}

fn handle_profile_swap(state: &mut State, offset: i32) {
    if let Some(idx) = visible_neighbor(state, offset) {
        state.profiles.swap(state.active_profile_idx, idx);
        state.active_profile_idx = idx;
    }
}

/// Its title is set by `refresh_profile` once it's in the list.
pub fn create_new_profile(state: &State) -> Profile {
    let default_profile = Profile {
        id: Uuid::new_v4(),
        sourceport: state.last_sourceport.clone(),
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

/// Sourceport, completed levels and total playtime: "umu-nugget", "1/12", "2h 03m".
fn profile_details(profile: &Profile) -> [String; 3] {
    let unknown = || "-".to_string();
    [
        profile.short_sourceport_name().unwrap_or_else(unknown),
        (profile.level_progress())
            .map_or_else(unknown, |(completed, total)| format!("{completed}/{total}")),
        format_playtime(profile.total_playtime),
    ]
}

pub fn format_playtime(duration: Duration) -> String {
    let minutes = duration.as_secs() / 60;
    format!("{}h {:02}m", minutes / 60, minutes % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::complevel::Complevel;
    use ratatui::{Terminal, backend::TestBackend};

    fn state_with_profiles(titles: &[&str]) -> State {
        let profiles = titles.iter().map(|title| {
            let mut profile = Profile::default();
            profile.set_title(title);
            profile
        });
        State {
            profiles: profiles.collect(),
            ..Default::default()
        }
    }

    fn rendered(state: &State, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|f| render_main_screen(state, f)).unwrap();
        terminal.backend().to_string()
    }

    #[test]
    fn navigation_and_selection_skip_filtered_out_profiles() {
        let mut state = state_with_profiles(&["Doom", "Heretic", "DOOM 2", "Hexen"]);
        state.active_profile_idx = 1;
        state.profile_filter = "doom".into();
        select_visible_profile(&mut state);
        assert_eq!(state.active_profile_idx, 2);
        handle_profile_nav(&mut state, 1);
        assert_eq!(state.active_profile_idx, 0);
        handle_profile_nav(&mut state, -1);
        assert_eq!(state.active_profile_idx, 2);

        state.profile_filter = "zzz".into();
        select_visible_profile(&mut state);
        assert!(active_visible_profile(&state).is_none());
        handle_profile_nav(&mut state, 1);
        assert_eq!(state.active_profile_idx, 2);
    }

    #[test]
    fn title_error_takes_the_place_of_hints() {
        let mut state = state_with_profiles(&["Doom"]);
        state.title_input = Some(TextInput::new("Heretic"));
        state.title_error = Some("Profile `Heretic` already exists".into());
        let screen = rendered(&state, 120, 40);
        assert!(
            screen.contains("Profile `Heretic` already exists"),
            "{screen}"
        );
        assert!(!screen.contains("Move Cursor"), "{screen}");
    }

    #[test]
    fn deleting_the_last_visible_profile_selects_the_one_before() {
        let mut state = state_with_profiles(&["Doom", "Doom 2", "Hexen"]);
        state.profile_filter = "doom".into();
        state.profiles.remove(1);
        state.active_profile_idx = 1;
        select_visible_profile(&mut state);
        assert_eq!(state.active_profile_idx, 0);
    }

    #[test]
    fn filter_is_shown_on_the_border_and_applied_while_typing() {
        let mut state = state_with_profiles(&["Doom", "Heretic"]);
        assert!(rendered(&state, 120, 40).contains("F: Filter  ┘"));

        state.profile_filter_input = Some(TextInput::new("HERE"));
        select_visible_profile(&mut state);
        let screen = rendered(&state, 120, 40);
        assert!(screen.contains("F: Filter: HERE  ┘"), "{screen}");
        assert!(screen.contains("> Heretic"), "{screen}");
        assert!(!screen.contains("Doom"), "{screen}");

        state.profile_filter_input = Some(TextInput::new("zzz"));
        let screen = rendered(&state, 120, 40);
        assert!(screen.contains("No matching profiles"), "{screen}");
        for (width, height) in [(1, 1), (10, 5), (30, 12)] {
            rendered(&state, width, height);
        }
    }

    #[test]
    fn hidden_sections_take_as_many_pages_as_needed() {
        let mut state = state_with_profiles(&["Doom"]);
        for (height, hint) in [
            (60, None),
            (20, Some("F1-F2")),
            (19, Some("F1-F3")),
            (16, Some("F1-F4")),
        ] {
            state.main_page = 0;
            let mut screens = rendered(&state, 160, height);
            assert_eq!(screens.contains(": Screens "), hint.is_some(), "{screens}");
            for page in 1..state.main_page_count.get() {
                state.main_page = page;
                screens += &rendered(&state, 160, height);
            }
            for text in [hint.unwrap_or_default(), "Created:", "Mangohud:", "Alt+D:"] {
                assert!(screens.contains(text), "{text} missing in:\n{screens}");
            }
        }
        // Page left over from a smaller window
        state.main_page = 5;
        assert!(rendered(&state, 160, 60).contains("Commandline"));
    }

    #[test]
    fn empty_sections_show_placeholders() {
        let mut state = state_with_profiles(&["Doom"]);
        for filter in ["", "zzz" /* No profile selected */] {
            state.profile_filter = filter.into();
            let screen = rendered(&state, 120, 40);
            for text in [
                "No sourceport selected",
                "No IWAD selected",
                "No files added",
                "Select sourceport and IWAD first",
            ] {
                assert!(screen.contains(text), "{text} missing in:\n{screen}");
            }
        }
    }

    #[test]
    fn profile_options_show_complevel_and_skill() {
        let mut state = state_with_profiles(&["Doom"]);
        let profile = &mut state.profiles[0];
        profile.sourceport = Some(Sourceport::Executable("/usr/bin/dsda-doom".into()));
        let screen = rendered(&state, 120, 40);
        assert!(screen.contains("Ctrl+L: Complevel: Auto  "), "{screen}");
        assert!(screen.contains("Ctrl+S: Skill:     Auto  "), "{screen}");

        state.profiles[0].recording = true;
        let screen = rendered(&state, 120, 40);
        assert!(screen.contains("Complevel: Auto (MBF21)"), "{screen}");
        assert!(
            screen.contains("Ctrl+T: Tics:      Auto (Long)"),
            "{screen}"
        );
        assert!(screen.contains("Auto (4: Ultra-Violence)"), "{screen}");
        state.profiles[0].wad_complevel = Some(Complevel::Boom);
        assert_eq!(complevel_label(&state.profiles[0]), "Auto (Boom)");
        assert_eq!(tics_label(&state.profiles[0]), "Auto (Short)");
        state.profiles[0].longtics = Some(true); // Not allowed by Boom
        assert_eq!(tics_label(&state.profiles[0]), "Auto (Short)");
        state.profiles[0].longtics = Some(false);
        assert_eq!(tics_label(&state.profiles[0]), "Short");
        state.profiles[0].longtics = None;

        state.profiles[0].set_extra_args("-cl 11 -uv");
        assert_eq!(complevel_label(&state.profiles[0]), "-cl 11 (extra args)");
        assert_eq!(
            launch_skill_label(&state.profiles[0], false),
            "-uv (extra args)"
        );
        state.profiles[0].extra_args = None;

        state.profiles[0].complevel = Some(Complevel::Mbf21);
        state.profiles[0].skill = Some(4);
        let screen = rendered(&state, 120, 40);
        assert!(screen.contains("Complevel: MBF21"), "{screen}");
        assert!(screen.contains("4: Ultra-Violence"), "{screen}");

        state.profiles[0].iwad = Some("/g/heretic.wad".into());
        let screen = rendered(&state, 120, 40);
        assert!(screen.contains("Complevel: Not supported"), "{screen}");
    }

    #[test]
    fn empty_profile_list_shows_placeholder() {
        let screen = rendered(&state_with_profiles(&[]), 120, 40);
        assert!(screen.contains("No profiles added"), "{screen}");
        assert!(!screen.contains("No matching profiles"), "{screen}");
    }

    #[test]
    fn no_matching_profiles_has_placeholder_color() {
        let mut state = state_with_profiles(&["Doom"]);
        state.profile_filter = "zzz".into();
        for theme_type in ThemeType::ALL {
            state.theme = crate::theme::get_theme(theme_type);
            let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
            terminal.draw(|f| render_main_screen(&state, f)).unwrap();
            let cell = &terminal.backend().buffer()[(2, 2)];
            assert_eq!(cell.symbol(), "N");
            assert_eq!(Some(cell.fg), state.theme.placeholder.fg);
        }
    }
}
