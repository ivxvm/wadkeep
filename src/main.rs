use arboard::Clipboard;
use chrono::prelude::*;
// TODO: migrate to fern
use cli_log::warn;
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use crustywad::Wad;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout,
    },
    style::{Color, Style, Styled, Stylize},
    text::{Line, Text},
    widgets::{Block, FrameExt, List, ListState, Padding, Paragraph, Wrap},
};
use ratatui_explorer::{FileExplorer, FileExplorerBuilder};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    fmt::Debug,
    fs::{self, rename},
    ops::Add,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

const STATS_DATE_FORMAT: &str = "%d %b %Y, %H:%M";
const SCREENSHOT_DATE_FORMAT: &str = "%Y_%m_%d__%H_%M_%S__%3f";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
enum WrapperMode {
    Env,
    Bin,
}

impl ToString for WrapperMode {
    fn to_string(&self) -> String {
        match self {
            WrapperMode::Env => "Env".to_string(),
            WrapperMode::Bin => "Bin".to_string(),
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Profile {
    title: String,
    sourceport: Option<String>,
    iwad: Option<String>,
    files: Vec<String>,
    created_at: DateTime<Local>,
    last_played: Option<DateTime<Local>>,
    total_playtime: Duration,
    last_session_playtime: Duration,
    mangohud_mode: Option<WrapperMode>,
    primerun_mode: Option<WrapperMode>,
    umu_protonpath: Option<String>,
    #[serde(skip)]
    primary_file: Option<String>,
    #[serde(skip)]
    primary_wad: Option<Wad>,
    #[serde(skip)]
    is_initialized: bool,
}

impl Profile {
    fn invalidate(&mut self) {
        let (file, wad) = find_primary_game_file(&self.files);
        self.title = file
            .as_ref()
            .and_then(|f| Path::new(f).file_stem())
            .and_then(|f| f.to_str())
            .unwrap_or("New profile")
            .to_string();
        self.primary_file = file.clone();
        self.primary_wad = wad;
        self.is_initialized = true;
    }
}

struct Theme {
    block_border: Style,
    block_header: Style,
    hint_bg: Color,
    hotkey_fg: Color,
    profile_primary: Style,
    profile_secondary: Style,
    sourceport: Style,
    file_primary: Style,
    file_secondary: Style,
    file_error: Style,
    wrapper_on: Style,
    wrapper_off: Style,
    proton_version: Style,
    option_primary: Style,
    option_secondary: Style,
    stat_primary: Style,
    stat_secondary: Style,
    commandline_preview: Style,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
enum Screen {
    #[default]
    Main,
    SourceportPicker,
    IwadPicker,
    FileManager,
    ScreenshotFolderPicker,
    ProtonPicker,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
enum FileManagerScreen {
    #[default]
    Main,
    AddFile,
    ModifyFile,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq)]
enum ProfileSorting {
    #[default]
    Recency,
    Playtime,
    Manual,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq)]
enum ThemeType {
    #[default]
    Native,
    Alternative,
    BlackAndWhite,
    Custom,
}

// TODO: move everything related to screenshots to separate module
#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq)]
enum ScreenshotMode {
    // TODO: remove nonsensical "Default" mode
    #[default]
    Default,
    SingleFolder,
    FolderPerProfile,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    #[serde(skip)]
    active_profile_idx: usize,
    #[serde(skip)]
    active_file_idx: usize,
    #[serde(skip)]
    active_proton_idx: usize,
    #[serde(skip)]
    active_screen: Screen,
    #[serde(skip)]
    active_file_manager_screen: FileManagerScreen,
    #[serde(skip)]
    should_exit: bool,
    #[serde(skip)]
    should_confirm_deletion: bool,
    #[serde(skip)]
    just_copied_commandline: bool,
    profiles: Vec<Profile>,
    profile_ordering: ProfileSorting,
    color_scheme: ThemeType,
    screenshot_mode: ScreenshotMode,
    screenshot_folder: String,
    recent_sourceports: Vec<String>,
    recent_iwads: Vec<String>,
    last_sourceport_path: Option<String>,
    last_iwad_path: Option<String>,
    last_file_path: Option<String>,
}

struct Context {
    file_explorer: FileExplorer,
    clipboard: Clipboard,
    commandline: Option<Command>,
    proton_runners: Vec<PathBuf>,
    theme: Theme,
    zdoom_regex: Regex,
    nugget_regex: Regex,
    image_regex: Regex,
}

fn main() -> color_eyre::Result<()> {
    cli_log::init_cli_log!();
    color_eyre::install()?;
    app()?;
    Ok(())
}

fn app() -> std::io::Result<()> {
    let mut terminal = ratatui::init();
    let mut state: State = match confy::load("avtui", None) {
        Ok(state) => state,
        Err(_) => {
            warn!("Failed to load config, backing up last config before initializing new");
            if let Ok(path) = confy::get_configuration_file_path("avtui", None) {
                let backup_file_name = format!("backup_{}.toml", Local::now().timestamp());
                rename(&path, &path.with_file_name(backup_file_name)).unwrap_or_else(|e| {
                    warn!("Failed to backup last config: {}", e);
                });
            }
            Default::default()
        }
    };
    state.should_exit = false;
    state.active_file_idx = 0;
    state.active_proton_idx = 0;
    state.active_screen = Screen::Main;
    if state.screenshot_folder.is_empty() {
        state.screenshot_folder = dirs::picture_dir()
            .or_else(|| dirs::home_dir())
            .map(|p| p.join("avtui/").display().to_string())
            .unwrap_or_default();
    }
    let theme = get_theme(state.color_scheme);
    let mut context = Context {
        // TODO: fix folder highlight color to match theme
        file_explorer: FileExplorerBuilder::build_with_theme(
            ratatui_explorer::Theme::default()
                .add_default_title()
                .with_highlight_item_style(theme.profile_primary),
        )?,
        clipboard: Clipboard::new().unwrap(),
        commandline: None,
        proton_runners: Vec::new(),
        theme,
        zdoom_regex: Regex::new(r"(?i)uzdoom").unwrap(),
        nugget_regex: Regex::new(r"(?i)nugget").unwrap(),
        image_regex: Regex::new(r"(?i)\.(png|jpe?g)$").unwrap(),
    };
    if let Some(profile) = state.profiles.get_mut(state.active_profile_idx) {
        profile.invalidate();
    }
    loop {
        context.commandline = build_cmd(&state);
        context.theme = get_theme(state.color_scheme);
        terminal.draw(|frame| render(&state, &mut context, frame))?;
        state.just_copied_commandline = false;
        handle_event(
            &crossterm::event::read()?,
            &mut state,
            &mut context,
            &mut terminal,
        );
        confy::store("avtui", None, &state).unwrap();
        if state.should_exit {
            ratatui::restore();
            break Ok(());
        }
    }
}

fn render(state: &State, context: &mut Context, frame: &mut Frame) {
    match state.active_screen {
        Screen::Main => {
            render_main_screen(state, context, frame);
        }
        Screen::SourceportPicker | Screen::IwadPicker | Screen::ScreenshotFolderPicker => {
            frame.render_widget_ref(context.file_explorer.widget(), frame.area())
        }
        Screen::FileManager => match state.active_file_manager_screen {
            FileManagerScreen::Main => render_file_manager_screen(state, frame),
            _ => frame.render_widget_ref(context.file_explorer.widget(), frame.area()),
        },
        Screen::ProtonPicker => {
            render_proton_picker_screen(state, context, frame);
        }
    }
}

fn render_main_screen(state: &State, context: &mut Context, frame: &mut Frame) {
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
                "Alt+S: ".fg(context.theme.hotkey_fg),
                "Screenshot mode:    ".into(),
                format!("{:?}", state.screenshot_mode).set_style(context.theme.option_primary),
            ]),
            if state.screenshot_mode == ScreenshotMode::Default {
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

fn render_file_manager_screen(state: &State, frame: &mut Frame) {
    let files_instructions = vec![
        " Up/Down:".blue(),
        " Prev/Next ".into(),
        "A:".blue(),
        " Add ".into(),
        "D: ".blue(),
        " Delete ".into(),
        "E:".blue().into(),
        " Edit ".into(),
        "Q:".blue(),
        " Quit ".into(),
    ];
    let files_block = Block::bordered()
        .title(" Files ")
        .title_bottom(Line::from(files_instructions).centered());
    let files_inner_area = files_block.inner(frame.area());
    let active_profile = &state.profiles[state.active_profile_idx];
    let files_list = List::new(active_profile.files.clone()).highlight_symbol("> ");
    let mut files_list_state = ListState::default().with_selected(Some(state.active_file_idx));
    frame.render_widget(files_block, frame.area());
    frame.render_stateful_widget(files_list, files_inner_area, &mut files_list_state);
}

fn render_proton_picker_screen(state: &State, context: &Context, frame: &mut Frame) {
    let instructions = vec![
        " Up/Down:".blue(),
        " Prev/Next ".into(),
        " Enter:".blue(),
        " Select ".into(),
        "Q:".blue(),
        " Quit ".into(),
    ];
    let protons_list = List::new(
        context
            .proton_runners
            .iter()
            .filter_map(|p| p.file_stem().and_then(|f| f.to_str().map(|s| s.green())))
            .chain(std::iter::once("None".red())),
    )
    .highlight_symbol("> ");
    let mut protons_list_state = ListState::default().with_selected(Some(state.active_proton_idx));
    let protons_block = Block::bordered()
        .title(" Protons ")
        .title_bottom(Line::from(instructions).centered());
    let protons_inner_area = protons_block.inner(frame.area());
    frame.render_widget(protons_block, frame.area());
    frame.render_stateful_widget(protons_list, protons_inner_area, &mut protons_list_state);
}

fn handle_event(
    event: &Event,
    mut state: &mut State,
    context: &mut Context,
    terminal: &mut DefaultTerminal,
) {
    match state.active_screen {
        Screen::Main => handle_main_screen_event(&event, &mut state, context, terminal),
        Screen::FileManager => handle_file_manager_event(&event, &mut state, context),
        Screen::ProtonPicker => handle_proton_picker_event(&event, &mut state, context),
        Screen::SourceportPicker | Screen::IwadPicker | Screen::ScreenshotFolderPicker => {
            if let Event::Key(k) = event
                && k.kind == KeyEventKind::Press
            {
                match k.code {
                    KeyCode::Esc => {
                        state.active_screen = Screen::Main;
                    }
                    KeyCode::Enter => {
                        if state.active_screen == Screen::ScreenshotFolderPicker
                            || !try_open_folder(&mut context.file_explorer)
                        {
                            let path = context.file_explorer.current().path.display().to_string();
                            let active_profile = &mut state.profiles[state.active_profile_idx];
                            match state.active_screen {
                                Screen::SourceportPicker => {
                                    active_profile.sourceport = Some(path.clone());
                                    state.last_sourceport_path = Some(path);
                                }
                                Screen::IwadPicker => {
                                    active_profile.iwad = Some(path.clone());
                                    state.last_iwad_path = Some(path);
                                }
                                Screen::ScreenshotFolderPicker => {
                                    state.screenshot_folder = path.clone();
                                }
                                _ => {}
                            }
                            state.active_screen = Screen::Main;
                        }
                    }
                    KeyCode::Char(c) if k.modifiers.contains(KeyModifiers::ALT) => {
                        jump_to_letter(&mut context.file_explorer, c);
                    }
                    KeyCode::Tab => {
                        jump_to_next_file(&mut context.file_explorer);
                    }
                    _ => {
                        context.file_explorer.handle(event).unwrap();
                    }
                }
            }
        }
    }
}

fn handle_main_screen_event(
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
                                let now = Instant::now();
                                profile.last_played = Some(Local::now());
                                ratatui::restore();
                                cmd.spawn().unwrap().wait().unwrap();
                                profile.last_session_playtime = now.elapsed();
                                profile.total_playtime =
                                    profile.total_playtime.add(profile.last_session_playtime);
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
                                        )
                                        .unwrap();
                                    }
                                    _ => {}
                                }
                                sort_profiles(state);
                                *terminal = ratatui::init();
                            }
                        }
                    }
                    KeyCode::Char('a') => {
                        state.profiles.push(create_new_profile(state));
                        state.active_profile_idx = state.profiles.len() - 1;
                    }
                    KeyCode::Char('d') => {
                        state.should_confirm_deletion = true;
                    }
                    KeyCode::Char('s') if profiles_count > 0 => {
                        if k.modifiers.contains(KeyModifiers::ALT) {
                            state.screenshot_mode =
                                toggle_screenshot_storage(state.screenshot_mode);
                        } else {
                            cd_to_path_or_home(
                                active_profile
                                    .and_then(|p| p.sourceport.as_ref())
                                    .or(state.last_sourceport_path.as_ref())
                                    .cloned(),
                                context,
                            );
                            state.active_screen = Screen::SourceportPicker;
                        }
                    }
                    KeyCode::Char('i') if profiles_count > 0 => {
                        cd_to_path_or_home(
                            active_profile
                                .and_then(|p| p.iwad.as_ref())
                                .or(state.last_iwad_path.as_ref())
                                .cloned(),
                            context,
                        );
                        state.active_screen = Screen::IwadPicker;
                    }
                    KeyCode::Char('f') if profiles_count > 0 => {
                        if k.modifiers.contains(KeyModifiers::ALT) {
                            cd_to_path_or_home(state.screenshot_folder.clone().into(), context);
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

fn handle_file_manager_event(event: &Event, mut state: &mut State, context: &mut Context) {
    let path = context.file_explorer.current().path.display().to_string();
    let active_profile = &mut state.profiles[state.active_profile_idx];
    let active_file = active_profile
        .files
        .get(state.active_file_idx)
        .cloned()
        .or_else(|| state.last_file_path.clone());
    match event {
        Event::Key(k) if k.kind == KeyEventKind::Press => match state.active_file_manager_screen {
            FileManagerScreen::Main => match k.code {
                KeyCode::Char('q') | KeyCode::Esc | KeyCode::Enter => {
                    active_profile.invalidate();
                    state.active_screen = Screen::Main;
                }
                KeyCode::Tab => {
                    handle_file_manager_nav(&mut state, 1);
                }
                KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('K') => {
                    if k.modifiers.contains(KeyModifiers::SHIFT) {
                        handle_file_manager_swap(&mut state, -1);
                    } else {
                        handle_file_manager_nav(&mut state, -1);
                    };
                }
                KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('J') => {
                    if k.modifiers.contains(KeyModifiers::SHIFT) {
                        handle_file_manager_swap(&mut state, 1);
                    } else {
                        handle_file_manager_nav(&mut state, 1);
                    };
                }
                KeyCode::Char('a') => {
                    cd_to_path_or_home(active_file, context);
                    state.active_file_manager_screen = FileManagerScreen::AddFile;
                }
                KeyCode::Char('d') => {
                    active_profile.files.remove(state.active_file_idx);
                    if state.active_file_idx == active_profile.files.len()
                        && state.active_file_idx > 0
                    {
                        state.active_file_idx -= 1;
                    }
                }
                KeyCode::Char('e') => {
                    cd_to_path_or_home(active_file, context);
                    state.active_file_manager_screen = FileManagerScreen::ModifyFile
                }
                _ => {}
            },
            FileManagerScreen::AddFile => match k.code {
                KeyCode::Esc | KeyCode::Char('q') => {
                    state.active_file_manager_screen = FileManagerScreen::Main
                }
                KeyCode::Enter => {
                    if !try_open_folder(&mut context.file_explorer) {
                        active_profile.files.push(path.clone());
                        state.active_file_idx = active_profile.files.len() - 1;
                        state.last_file_path = Some(path);
                        state.active_file_manager_screen = FileManagerScreen::Main;
                    }
                }
                KeyCode::Char(c) if k.modifiers.contains(KeyModifiers::ALT) => {
                    jump_to_letter(&mut context.file_explorer, c);
                }
                KeyCode::Tab => {
                    jump_to_next_file(&mut context.file_explorer);
                }
                _ => context.file_explorer.handle(event).unwrap(),
            },
            FileManagerScreen::ModifyFile => match k.code {
                KeyCode::Esc | KeyCode::Char('q') => {
                    state.active_file_manager_screen = FileManagerScreen::Main
                }
                KeyCode::Enter => {
                    if !try_open_folder(&mut context.file_explorer) {
                        active_profile.files[state.active_file_idx] = path.clone();
                        state.last_file_path = Some(path);
                        state.active_file_manager_screen = FileManagerScreen::Main;
                    }
                }
                KeyCode::Tab => {
                    jump_to_next_file(&mut context.file_explorer);
                }
                KeyCode::Char(c) if k.modifiers.contains(KeyModifiers::ALT) => {
                    jump_to_letter(&mut context.file_explorer, c);
                }
                _ => context.file_explorer.handle(event).unwrap(),
            },
        },
        _ => {}
    }
}

fn handle_proton_picker_event(event: &Event, mut state: &mut State, context: &mut Context) {
    match event {
        Event::Key(k) if k.kind == KeyEventKind::Press => match k.code {
            KeyCode::Char('q') | KeyCode::Esc => {
                state.active_screen = Screen::Main;
            }
            KeyCode::Enter => {
                if state.active_proton_idx == context.proton_runners.len() {
                    state.profiles[state.active_profile_idx].umu_protonpath = None;
                } else {
                    state.profiles[state.active_profile_idx].umu_protonpath = Some(
                        context.proton_runners[state.active_proton_idx]
                            .to_str()
                            .unwrap_or_default()
                            .to_string(),
                    );
                }
                state.active_screen = Screen::Main;
            }
            KeyCode::Up | KeyCode::Char('k') => handle_proton_picker_nav(&mut state, context, -1),
            KeyCode::Down | KeyCode::Char('j') => handle_proton_picker_nav(&mut state, context, 1),
            _ => {}
        },
        _ => {}
    }
}

fn wrap_index_offset(index: usize, offset: i32, total: usize) -> usize {
    let new_idx = (index as i32) + offset;
    if new_idx < 0 {
        total - 1
    } else if new_idx >= total as i32 {
        0
    } else {
        new_idx as usize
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

fn handle_file_manager_nav(state: &mut State, offset: i32) {
    let active_profile = &state.profiles[state.active_profile_idx];
    state.active_file_idx =
        wrap_index_offset(state.active_file_idx, offset, active_profile.files.len());
}

fn handle_file_manager_swap(state: &mut State, offset: i32) {
    let active_profile = &mut state.profiles[state.active_profile_idx];
    let new_idx = wrap_index_offset(state.active_file_idx, offset, active_profile.files.len());
    active_profile.files.swap(state.active_file_idx, new_idx);
    state.active_file_idx = new_idx;
}

fn handle_proton_picker_nav(state: &mut State, context: &Context, offset: i32) {
    state.active_proton_idx = wrap_index_offset(
        state.active_proton_idx,
        offset,
        context.proton_runners.len() + 1,
    );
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

fn cd_to_path_or_home(path: Option<String>, context: &mut Context) {
    path.and_then(|f| {
        context
            .file_explorer
            .set_working_file(f)
            .inspect_err(|e| warn!("Couldn't set working file: {:?}", e))
            .ok()
    })
    .or_else(|| {
        context
            .file_explorer
            .set_cwd(dirs::home_dir().unwrap_or("/".into()))
            .ok()
    });
}

fn find_primary_game_file(paths: &[String]) -> (Option<String>, Option<Wad>) {
    let re = Regex::new(r"^MAP\d\d$").unwrap();
    for path in paths {
        let p = Path::new(&path);
        if let (Some(ext), Some(name)) = (p.extension(), p.file_stem()) {
            if ext == "wad" {
                if let Ok(wad) = Wad::from_path_mapped(p)
                    && wad.lumps().iter().any(|l| re.is_match(l.name()))
                {
                    return (Some(path.clone()), Some(wad));
                }
            } else if ext == "pk3" && name != "brightmaps" && name != "lights" {
                return (Some(path.clone()), None);
            }
        }
    }
    (None, None)
}

fn jump_to_letter(file_explorer: &mut FileExplorer, letter: char) {
    for (idx, file) in file_explorer
        .files()
        .iter()
        .chain(file_explorer.files().iter())
        .enumerate()
        .skip(file_explorer.selected_idx() + 1)
    {
        if file.name.starts_with(letter.to_ascii_lowercase())
            || file.name.starts_with(letter.to_ascii_uppercase())
        {
            file_explorer.set_selected_idx(idx % file_explorer.files().len());
            break;
        }
    }
}

fn jump_to_next_file(file_explorer: &mut FileExplorer) {
    file_explorer
        .set_selected_idx((file_explorer.selected_idx() + 1) % file_explorer.files().len());
}

fn try_open_folder(file_explorer: &mut FileExplorer) -> bool {
    if file_explorer.current().is_dir {
        file_explorer
            .set_cwd(file_explorer.current().path.clone())
            .map_or(false, |_| true)
    } else {
        false
    }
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

fn toggle_screenshot_storage(mode: ScreenshotMode) -> ScreenshotMode {
    match mode {
        ScreenshotMode::Default => ScreenshotMode::SingleFolder,
        ScreenshotMode::SingleFolder => ScreenshotMode::FolderPerProfile,
        ScreenshotMode::FolderPerProfile => ScreenshotMode::Default,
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

fn find_installed_proton_runners() -> Vec<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    let mut options = Vec::new();
    let compat_tool_dirs = [
        home.join(".steam/steam/compatibilitytools.d"),
        home.join(".var/app/com.valvesoftware.Steam/data/Steam/compatibilitytools.d"),
    ];
    for dir in compat_tool_dirs {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    options.push(entry.path().to_path_buf());
                }
            }
        }
    }
    let common_dir = home.join(".steam/steam/steamapps/common");
    if let Ok(entries) = fs::read_dir(common_dir) {
        for entry in entries.flatten() {
            if entry.path().is_dir() {
                if let Some(name) = entry.file_name().to_str()
                    && name.contains("Proton")
                {
                    options.push(entry.path().to_path_buf());
                }
            }
        }
    }
    options
}

fn build_cmd(state: &State) -> Option<Command> {
    let active_profile = state.profiles.get(state.active_profile_idx)?;
    let sourceport = active_profile.sourceport.as_ref()?;
    let iwad = active_profile.iwad.as_ref()?;
    let mut argv: Vec<&str> = Vec::new();
    if active_profile.mangohud_mode == Some(WrapperMode::Bin) {
        argv.push("mangohud");
    }
    if active_profile.primerun_mode == Some(WrapperMode::Bin) {
        argv.push("prime-run");
    }
    if active_profile.umu_protonpath.is_some() {
        argv.push("umu-run");
    }
    argv.push(sourceport.as_str());
    argv.push("-iwad");
    argv.push(iwad.as_str());
    argv.push("-file");
    argv.extend(active_profile.files.iter().map(String::as_str));
    let mut cmd = Command::new(argv[0]);
    cmd.current_dir(
        active_profile
            .sourceport
            .as_ref()
            .and_then(|f| Path::new(f).parent().and_then(|p| p.to_str()))
            .unwrap_or("."),
    );
    cmd.args(&argv[1..]);
    if let Some(protonpath) = &active_profile.umu_protonpath {
        cmd.env("PROTONPATH", protonpath);
        cmd.env("UMU_RUNTIME_UPDATE", "0");
    }
    if active_profile.mangohud_mode == Some(WrapperMode::Env) {
        cmd.env("MANGOHUD", "1");
    }
    if active_profile.primerun_mode == Some(WrapperMode::Env) {
        cmd.env("__NV_PRIME_RENDER_OFFLOAD", "1")
            .env("__GLX_VENDOR_LIBRARY_NAME", "nvidia")
            .env("__VK_LAYER_NV_optimus", "NVIDIA_only");
    }
    Some(cmd)
}

fn format_playtime(duration: Duration) -> String {
    let minutes = duration.as_secs() / 60;
    let hours = minutes / 60;
    format!("{}h {}m", hours, minutes - hours * 60)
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

fn get_theme(theme_type: ThemeType) -> Theme {
    match theme_type {
        ThemeType::BlackAndWhite => Theme {
            block_border: Color::White.into(),
            block_header: Style::default().white(),
            hint_bg: Color::Reset.into(),
            hotkey_fg: Color::White.into(),
            profile_primary: Color::White.into(),
            profile_secondary: Color::White.into(),
            sourceport: Color::White.into(),
            file_primary: Color::White.into(),
            file_secondary: Color::White.into(),
            file_error: Color::White.into(),
            wrapper_on: Color::White.into(),
            wrapper_off: Color::White.into(),
            proton_version: Color::White.into(),
            option_primary: Color::White.into(),
            option_secondary: Color::White.into(),
            stat_primary: Color::White.into(),
            stat_secondary: Color::White.into(),
            commandline_preview: Color::White.into(),
        },
        _ => Theme {
            block_border: Color::White.into(),
            block_header: Style::default().white(),
            hint_bg: Color::Black,
            hotkey_fg: Color::Yellow,
            profile_primary: Style::default().bg(Color::Black).fg(Color::Reset),
            profile_secondary: Color::White.into(),
            sourceport: Color::Magenta.into(),
            file_primary: Style::default().fg(Color::Blue),
            file_secondary: Style::default().fg(Color::Green),
            file_error: Style::default().fg(Color::Red),
            wrapper_on: Color::Green.into(),
            wrapper_off: Color::Red.into(),
            proton_version: Color::Magenta.into(),
            stat_primary: Color::Blue.into(),
            stat_secondary: Color::Green.into(),
            commandline_preview: Color::DarkGray.into(),
            option_primary: Color::Green.into(),
            option_secondary: Color::Cyan.into(),
        },
    }
}

// TODO: copy works as currently, move removes original files after copy, none does nothing
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
enum ScreenshotAction {
    None,
    Copy,
    Move,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
enum ScreenshotBehaviour {
    Cwd,
    UZDoom,
}

fn get_screenshot_behaviour(context: &Context, sourceport: &str) -> ScreenshotBehaviour {
    if context.zdoom_regex.is_match(sourceport) {
        ScreenshotBehaviour::UZDoom
    } else {
        ScreenshotBehaviour::Cwd
    }
}

fn get_screenshots_folder(context: &Context, sourceport: &str) -> Option<PathBuf> {
    match get_screenshot_behaviour(context, sourceport) {
        ScreenshotBehaviour::UZDoom => {
            // TODO: make this work on Windows, Mac OS
            // TODO: make this work with Linux native version of UZDoom/GZDoom
            let wineprefix = std::env::var("WINEPREFIX")
                .map(PathBuf::from)
                .ok()
                .or_else(|| dirs::home_dir().map(|p| p.join("Games/umu/umu-default")));
            // TODO: fix hardcoded path username
            // TODO: make path work for GZDoom as well
            wineprefix.map(|p| p.join("drive_c/users/ivxvm/Pictures/Screenshots/UZDoom/"))
        }
        ScreenshotBehaviour::Cwd => PathBuf::from(sourceport).parent().map(PathBuf::from),
    }
}

fn copy_screenshots(
    context: &Context,
    source_folder: impl AsRef<Path>,
    target_folder: impl AsRef<Path>,
    from_date: DateTime<Local>,
) -> std::io::Result<()> {
    fs::create_dir_all(&target_folder)?;
    for screenshot in fs::read_dir(source_folder)? {
        if let Ok(screenshot) = screenshot {
            let path = screenshot.path();
            if context
                .image_regex
                .is_match(path.to_str().unwrap_or_default())
            {
                let modified = DateTime::<Local>::from(fs::metadata(&path)?.modified()?);
                if modified >= from_date {
                    let target_path = target_folder
                        .as_ref()
                        .join(modified.format(SCREENSHOT_DATE_FORMAT).to_string())
                        .with_extension(path.extension().unwrap_or_default());
                    if !fs::exists(&target_path).unwrap_or(false) {
                        fs::copy(path, &target_path)?;
                        fs::File::options()
                            .write(true)
                            .open(&target_path)?
                            .set_modified(modified.into())?;
                    }
                }
            }
        }
    }
    Ok(())
}
