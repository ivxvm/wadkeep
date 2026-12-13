use arboard::Clipboard;
use chrono::prelude::*;
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use educe::Educe;
use log::{info, warn};
use ratatui::{DefaultTerminal, Frame};
use ratatui_explorer::FileExplorer;
use serde::{Deserialize, Serialize};
use std::{
    fs::rename,
    path::{Path, PathBuf},
    process::Command,
};

mod helpers;
mod logging;
mod profile;
mod screens;
mod screenshots;
mod theme;
mod widgets;
use helpers::*;
use logging::*;
use profile::{Profile, ProfileSorting, WrapperMode};
use screens::{Screen, file_browser::*, file_manager::*, main_screen::*, proton_picker::*};
use screenshots::{ScreenshotAction, ScreenshotMode};
use theme::*;
use widgets::text_input::TextInput;

#[derive(Educe, Serialize, Deserialize)]
#[educe(Default)]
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
    extra_args_input: Option<TextInput>,
    #[serde(skip)]
    title_input: Option<TextInput>,
    #[serde(skip)]
    pending_confirmation: Option<Confirmation>,
    #[serde(skip)]
    just_copied_commandline: bool,
    #[serde(skip)]
    #[educe(Default(expression = FileExplorer::new().expect("failed to read current directory")))]
    file_explorer: FileExplorer,
    #[serde(skip)]
    clipboard: Option<Clipboard>, // created on first copy
    #[serde(skip)]
    proton_runners: Vec<PathBuf>,
    #[serde(skip)]
    theme: Theme,
    profiles: Vec<Profile>,
    profile_ordering: ProfileSorting,
    color_scheme: ThemeType,
    screenshot_action: ScreenshotAction,
    screenshot_mode: ScreenshotMode,
    screenshot_folder: String,
    recent_sourceports: Vec<String>,
    recent_iwads: Vec<String>,
    last_sourceport_path: Option<String>,
    last_iwad_path: Option<String>,
    last_file_path: Option<String>,
}

fn main() -> color_eyre::Result<()> {
    // Printed before the TUI starts, so stderr is still safe to use here
    match init_logging() {
        Ok(_) => info!("Starting avtui v{}", env!("CARGO_PKG_VERSION")),
        Err(e) => eprintln!("Logging disabled: {e}"),
    }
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
    if let Some(profile) = state.profiles.get_mut(state.active_profile_idx) {
        profile.invalidate();
    }
    loop {
        state.theme = get_theme(state.color_scheme);
        state
            .file_explorer
            .set_theme(get_file_explorer_theme(&state.theme));
        terminal.draw(|frame| render(&state, frame))?;
        state.just_copied_commandline = false;
        handle_event(&crossterm::event::read()?, &mut state, &mut terminal);
        confy::store("avtui", None, &state).unwrap();
        if state.should_exit {
            info!("Exiting avtui");
            ratatui::restore();
            break Ok(());
        }
    }
}

fn render(state: &State, frame: &mut Frame) {
    match state.active_screen {
        Screen::Main => {
            render_main_screen(state, frame);
        }
        Screen::SourceportPicker | Screen::IwadPicker | Screen::ScreenshotFolderPicker => {
            render_file_browser_screen(state, frame)
        }
        Screen::FileManager => match state.active_file_manager_screen {
            FileManagerScreen::Main => render_file_manager_screen(state, frame),
            _ => render_file_browser_screen(state, frame),
        },
        Screen::ProtonPicker => {
            render_proton_picker_screen(state, frame);
        }
    }
}

fn handle_event(event: &Event, mut state: &mut State, terminal: &mut DefaultTerminal) {
    match state.active_screen {
        Screen::Main => handle_main_screen_event(&event, &mut state, terminal),
        Screen::FileManager => handle_file_manager_event(&event, &mut state),
        Screen::ProtonPicker => handle_proton_picker_event(&event, &mut state),
        Screen::SourceportPicker | Screen::IwadPicker | Screen::ScreenshotFolderPicker => {
            if let Event::Key(k) = event
                && k.kind == KeyEventKind::Press
            {
                match k.code {
                    KeyCode::Char(c) if k.modifiers.contains(KeyModifiers::ALT) => {
                        jump_to_letter(&mut state.file_explorer, c);
                    }
                    KeyCode::Esc | KeyCode::Char('q') => {
                        state.active_screen = Screen::Main;
                    }
                    KeyCode::Enter => {
                        if state.active_screen == Screen::ScreenshotFolderPicker
                            || !try_open_folder(&mut state.file_explorer)
                        {
                            let path = state.file_explorer.current().path.display().to_string();
                            let active_profile = &mut state.profiles[state.active_profile_idx];
                            match state.active_screen {
                                Screen::SourceportPicker => {
                                    active_profile.sourceport = Some(path.clone());
                                    state.last_sourceport_path = Some(path);
                                }
                                Screen::IwadPicker => {
                                    active_profile.iwad = Some(path.clone());
                                    active_profile.invalidate();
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
                    KeyCode::Tab => {
                        jump_to_next_file(&mut state.file_explorer);
                    }
                    _ => {
                        state.file_explorer.handle(event).unwrap();
                    }
                }
            }
        }
    }
}

/// DeHackEd (.deh, .bex) and Heretic HHE (.hhe) patches load via `-deh`;
/// ports treat everything passed to `-file` as a PWAD.
fn is_dehacked_patch(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["deh", "bex", "hhe"].contains(&e.to_ascii_lowercase().as_str()))
}

fn build_cmd(active_profile: &Profile, include_extra: bool) -> Option<Command> {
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
    let (patches, pwads): (Vec<&str>, Vec<&str>) = active_profile
        .files
        .iter()
        .map(String::as_str)
        .partition(|f| is_dehacked_patch(f));
    if !pwads.is_empty() {
        argv.push("-file");
        argv.extend(pwads);
    }
    if !patches.is_empty() {
        argv.push("-deh");
        argv.extend(patches);
    }
    let mut cmd = Command::new(argv[0]);
    cmd.current_dir(
        active_profile
            .sourceport
            .as_ref()
            .and_then(|f| Path::new(f).parent().and_then(|p| p.to_str()))
            .unwrap_or("."),
    );
    cmd.args(&argv[1..]);
    if include_extra {
        cmd.args(active_profile.extra_args_list());
    }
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
