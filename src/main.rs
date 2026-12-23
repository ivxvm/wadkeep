use arboard::Clipboard;
use chrono::prelude::*;
use color_eyre::eyre::WrapErr;
use crossterm::event::{Event, KeyCode, KeyEventKind};
use educe::Educe;
use log::{info, warn};
use ratatui::{DefaultTerminal, Frame};
use ratatui_explorer::FileExplorer;
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    fs::rename,
    path::{Path, PathBuf},
};

mod archive;
mod cli;
mod complevel;
mod components;
mod demos;
mod helpers;
mod launch;
mod levelstat;
mod logging;
mod mapstats;
mod maptexts;
mod profile;
mod screens;
mod screenshots;
mod sourceport;
mod theme;
mod titles;
mod warp;
use archive::ArchivedProfile;
use components::{confirmation::Confirmation, file_explorer::*, text_input::TextInput};
use helpers::*;
use logging::*;
use profile::{Profile, ProfileSorting};
use screens::{
    Screen, about_screen::*, demo_manager::*, file_browser::*, file_manager::*, iwad_picker::*,
    levelstat_screen::*, main_screen::*, proton_picker::*, sourceport_picker::*, warp_screen::*,
};
use sourceport::{FlatpakApp, Sourceport};
use theme::*;
use titles::{load_profile_files, refresh_profile, upgrade_profiles};

#[derive(Educe, Serialize, Deserialize)]
#[educe(Default)]
#[serde(default)]
struct State {
    /// Persisted so the selection, including one made with `wadkeep select`, survives restarts
    active_profile_idx: usize,
    #[serde(skip)]
    active_file_idx: usize,
    #[serde(skip)]
    active_proton_idx: usize,
    #[serde(skip)]
    active_sourceport_idx: usize,
    #[serde(skip)]
    profile_sourceports: Vec<(Sourceport, usize)>,
    #[serde(skip)]
    active_iwad_idx: usize,
    #[serde(skip)]
    profile_iwads: Vec<(String, usize)>,
    #[serde(skip)]
    active_flatpak_idx: usize,
    #[serde(skip)]
    flatpak_apps: Vec<FlatpakApp>,
    #[serde(skip)]
    active_screen: Screen,
    #[serde(skip)]
    active_file_manager_screen: FileManagerScreen,
    #[serde(skip)]
    active_demo_manager_screen: DemoManagerScreen,
    /// Personal demos newest first, then external ones
    #[serde(skip)]
    active_demo_idx: usize,
    #[serde(skip)]
    demo_rename_input: Option<TextInput>,
    /// Read as the warp screen opens
    #[serde(skip)]
    warp_maps: Vec<String>,
    #[serde(skip)]
    warp_maps_source: Option<String>,
    /// Map lump name to level name, read as the warp screen opens
    #[serde(skip)]
    warp_map_names: std::collections::HashMap<String, String>,
    /// In seconds, by map lump name
    #[serde(skip)]
    warp_map_pars: std::collections::HashMap<String, u32>,
    #[serde(skip)]
    warp_map_stats: std::collections::HashMap<String, mapstats::MapStats>,
    /// Maps in the active profile's demos, by demo path
    #[serde(skip)]
    warp_demo_maps: std::collections::HashMap<String, std::collections::HashSet<String>>,
    #[serde(skip)]
    should_exit: bool,
    #[serde(skip)]
    extra_args_input: Option<TextInput>,
    #[serde(skip)]
    title_input: Option<TextInput>,
    /// Why the profile couldn't be renamed or deleted, or the config loaded or saved, shown on
    /// the main screen until the next key press
    #[serde(skip)]
    profile_error: Option<String>,
    /// Profiles whose titles don't contain it are hidden from the main screen
    #[serde(skip)]
    profile_filter: String,
    /// Takes the place of `profile_filter` while editing
    #[serde(skip)]
    profile_filter_input: Option<TextInput>,
    #[serde(skip)]
    pending_confirmation: Option<Confirmation>,
    // TODO: if more Cell fields (values written while rendering) appear, move them out of State
    // into a separate RenderState that only render_main_screen takes as &mut, and drop the Cells
    /// Main screen page: 0 is the main one (F1), next ones (F2, F3...) show the sections that
    /// don't fit on it. Can be past the last page after a resize or profile change
    #[serde(skip)]
    main_page: usize,
    /// As last rendered
    #[serde(skip)]
    main_page_count: Cell<usize>,
    /// Whether copying it just now worked, shown until the next event
    #[serde(skip)]
    commandline_copied: Option<bool>,
    /// Profiles' work dirs go here, beside the config file
    #[serde(skip)]
    profiles_dir: PathBuf,
    /// Sessions from the latest shown on the main screen as last rendered, whose demos are
    /// highlighted; Cell because rendering only borrows State
    #[serde(skip)]
    levelstat_shown_sessions: Cell<usize>,
    /// Latest session first
    #[serde(skip)]
    active_levelstat_idx: usize,
    #[serde(skip)]
    #[educe(Default(expression = new_file_explorer()))]
    file_explorer: FileExplorer,
    /// Path input above the file explorer, kept in sync with its selection
    #[serde(skip)]
    file_explorer_path: String,
    #[serde(skip)]
    clipboard: Option<Clipboard>, // created on first copy
    #[serde(skip)]
    proton_runners: Vec<ProtonRunner>,
    #[serde(skip)]
    theme: Theme,
    profiles: Vec<Profile>,
    /// Deleted ones, latest last
    #[serde(skip_serializing_if = "Vec::is_empty")]
    archived_profiles: Vec<ArchivedProfile>,
    profile_ordering: ProfileSorting,
    color_scheme: ThemeType,
    /// Screenshots are moved here, grouped by profile, unless empty
    screenshot_folder: String,
    /// Recorded demos are moved here, grouped by profile, unless empty
    demo_folder: String,
    recent_sourceports: Vec<String>,
    recent_iwads: Vec<String>,
    #[serde(alias = "last_sourceport_path")]
    last_sourceport: Option<Sourceport>,
    last_iwad_path: Option<String>,
    last_file_path: Option<String>,
    last_demo_path: Option<String>,
}

fn parse_args() -> Result<(Option<PathBuf>, Option<cli::Command>), String> {
    let mut config_path = None;
    let mut positional = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        // Arguments after the command name are its own, as in clap
        if !positional.is_empty() {
            positional.push(arg);
            continue;
        }
        match arg.as_str() {
            "-c" | "--config" => {
                let path = args.next().ok_or_else(|| {
                    let arg = cli::quote(format!("{arg} <PATH>"));
                    format!("a value is required for {arg} but none was supplied")
                })?;
                config_path = Some(PathBuf::from(path));
            }
            "-h" | "--help" => return Ok((config_path, Some(cli::Command::Help))),
            _ => match arg.strip_prefix("--config=") {
                Some(path) => config_path = Some(PathBuf::from(path)),
                None if arg.starts_with('-') => {
                    return Err(format!("unexpected argument {} found", cli::quote(&arg)));
                }
                None => positional.push(arg),
            },
        }
    }
    let mut positional = positional.into_iter();
    let command = match positional.next() {
        Some(name) => Some(cli::parse_command(&name, positional.collect())?),
        None => None,
    };
    Ok((config_path, command))
}

fn main() -> color_eyre::Result<()> {
    let (config_path, command) = match parse_args() {
        Ok(args) => args,
        Err(e) => {
            cli::print_usage_error(&e);
            std::process::exit(2);
        }
    };
    if let Some(cli::Command::Help) = command {
        cli::print_help();
        return Ok(());
    }
    // Printed before the TUI starts, so stderr is still safe to use here
    match init_logging() {
        Ok(_) => info!("Starting wadkeep v{}", env!("CARGO_PKG_VERSION")),
        Err(e) => cli::print_warning(&format!("logging disabled: {e}")),
    }
    color_eyre::install()?;
    let config_path = match config_path {
        Some(path) => path,
        None => confy::get_configuration_file_path("wadkeep", None)?,
    };
    info!("Using config {}", config_path.display());
    match command {
        Some(command) => {
            let mut state = load_state(&config_path).unwrap_or_else(|e| {
                cli::print_error(&format!("{e:#}"));
                std::process::exit(1);
            });
            match cli::run_command(command, &mut state) {
                Ok(true) => confy::store_path(&config_path, &state)?,
                Ok(false) => {}
                Err(e) => {
                    cli::print_error(&e);
                    std::process::exit(1);
                }
            }
        }
        None => app(&config_path)?,
    }
    Ok(())
}

/// Leaves a config that can't be loaded as it is.
fn load_state(config_path: &Path) -> color_eyre::Result<State> {
    let mut state: State = confy::load_path(config_path)
        .wrap_err_with(|| format!("failed to load config {}", config_path.display()))?;
    state.active_profile_idx = state
        .active_profile_idx
        .min(state.profiles.len().saturating_sub(1));
    state.profiles_dir = std::path::absolute(config_path)?
        .parent()
        .map_or_else(PathBuf::new, Path::to_path_buf)
        .join("profiles");
    // Saved right away, as commands that only print something don't save
    if upgrade_profiles(&mut state)
        && let Err(e) = confy::store_path(config_path, &state)
    {
        warn!("Failed to save upgraded config: {e}");
    }
    Ok(state)
}

/// Starts anew if the config can't be loaded, keeping a backup of it. Fails without a backup,
/// as saving would overwrite the config.
fn load_state_or_reset(config_path: &Path) -> color_eyre::Result<State> {
    let error = match load_state(config_path) {
        Ok(state) => return Ok(state),
        Err(e) => e,
    };
    warn!("{error:#}");
    let backup_name = format!("backup_{}.toml", Local::now().timestamp());
    if let Err(e) = rename(config_path, config_path.with_file_name(&backup_name)) {
        warn!("Failed to back up config: {e}");
        return Err(error);
    }
    info!("Moved config to {backup_name}, starting with a new one");
    let mut state = load_state(config_path)?;
    state.profile_error = Some(format!("Config is unreadable, moved to {backup_name}"));
    Ok(state)
}

fn app(config_path: &Path) -> color_eyre::Result<()> {
    let mut state = load_state_or_reset(config_path)?;
    let mut terminal = init_terminal();
    state.should_exit = false;
    state.active_file_idx = 0;
    state.active_proton_idx = 0;
    state.active_screen = Screen::Main;
    let active_profile_idx = state.active_profile_idx;
    load_profile_files(&mut state, active_profile_idx);
    // Saved without maps, e.g. by an earlier version or while their files were missing
    for idx in 0..state.profiles.len() {
        if state.profiles[idx].maps.is_empty() && !state.profiles[idx].is_initialized {
            load_profile_files(&mut state, idx);
        }
    }
    loop {
        state.theme = get_theme(state.color_scheme);
        state
            .file_explorer
            .set_theme(get_file_explorer_theme(&state.theme));
        terminal.draw(|frame| render(&state, frame))?;
        state.commandline_copied = None;
        handle_event(&crossterm::event::read()?, &mut state, &mut terminal);
        // Only on the main screen, as other screens keep editing the profile they opened with
        if matches!(state.active_screen, Screen::Main) {
            select_visible_profile(&mut state);
        }
        let saved = confy::store_path(config_path, &state);
        if state.should_exit {
            info!("Exiting wadkeep");
            restore_terminal();
            break saved.wrap_err("failed to save config");
        }
        if let Err(e) = saved {
            warn!("Failed to save config: {e}");
            state.profile_error = Some(format!("Changes aren't saved: {e}"));
        }
    }
}

fn render(state: &State, frame: &mut Frame) {
    let area = frame.area();
    frame.buffer_mut().set_style(area, state.theme.base);
    match state.active_screen {
        Screen::Main => render_main_screen(state, frame),
        Screen::SourceportPicker => render_sourceport_picker_screen(state, frame),
        Screen::FlatpakPicker => render_flatpak_picker_screen(state, frame),
        Screen::IwadPicker => render_iwad_picker_screen(state, frame),
        Screen::FileManager => match state.active_file_manager_screen {
            FileManagerScreen::Main => render_file_manager_screen(state, frame),
            _ => render_file_browser_screen(state, frame),
        },
        Screen::DemoManager => match state.active_demo_manager_screen {
            DemoManagerScreen::Main => render_demo_manager_screen(state, frame),
            _ => render_file_browser_screen(state, frame),
        },
        Screen::ProtonPicker => render_proton_picker_screen(state, frame),
        Screen::Warp => render_warp_screen(state, frame),
        Screen::About => render_about_screen(state, frame),
        Screen::Levelstat => render_levelstat_screen(state, frame),
        Screen::SourceportFileBrowser
        | Screen::IwadFileBrowser
        | Screen::ScreenshotFolderBrowser
        | Screen::DemoFolderBrowser => render_file_browser_screen(state, frame),
    }
}

fn handle_event(event: &Event, mut state: &mut State, terminal: &mut DefaultTerminal) {
    match state.active_screen {
        Screen::Main => handle_main_screen_event(&event, &mut state, terminal),
        Screen::SourceportPicker => handle_sourceport_picker_event(&event, &mut state),
        Screen::FlatpakPicker => handle_flatpak_picker_event(&event, &mut state),
        Screen::IwadPicker => handle_iwad_picker_event(&event, &mut state),
        Screen::FileManager => handle_file_manager_event(&event, &mut state),
        Screen::DemoManager => handle_demo_manager_event(&event, &mut state, terminal),
        Screen::ProtonPicker => handle_proton_picker_event(&event, &mut state),
        Screen::Warp => handle_warp_screen_event(event, state, terminal),
        Screen::About => handle_about_screen_event(event, state),
        Screen::Levelstat => handle_levelstat_screen_event(event, state),
        Screen::SourceportFileBrowser
        | Screen::IwadFileBrowser
        | Screen::ScreenshotFolderBrowser
        | Screen::DemoFolderBrowser => {
            if let Event::Key(k) = event
                && k.kind == KeyEventKind::Press
            {
                match k.code {
                    KeyCode::Esc => {
                        state.active_screen = match state.active_screen {
                            Screen::SourceportFileBrowser => Screen::SourceportPicker,
                            Screen::IwadFileBrowser => iwad_file_browser_back_screen(state),
                            _ => Screen::Main,
                        };
                    }
                    KeyCode::Delete if is_folder_browser(&state.active_screen) => {
                        match state.active_screen {
                            Screen::ScreenshotFolderBrowser => state.screenshot_folder.clear(),
                            _ => state.demo_folder.clear(),
                        }
                        state.active_screen = Screen::Main;
                    }
                    KeyCode::Enter
                        if path_input_is_valid(&state.file_explorer, &state.file_explorer_path) =>
                    {
                        if (is_folder_browser(&state.active_screen)
                            || !try_open_folder(
                                &mut state.file_explorer,
                                &mut state.file_explorer_path,
                            ))
                            && let Some(path) = state
                                .file_explorer
                                .current()
                                .map(|f| f.path.display().to_string())
                        {
                            match state.active_screen {
                                Screen::SourceportFileBrowser => {
                                    set_sourceport(state, Sourceport::Executable(path));
                                }
                                Screen::IwadFileBrowser => {
                                    let active_profile =
                                        &mut state.profiles[state.active_profile_idx];
                                    active_profile.iwad = Some(path.clone());
                                    refresh_profile(state, state.active_profile_idx);
                                    state.last_iwad_path = Some(path);
                                }
                                Screen::ScreenshotFolderBrowser => {
                                    state.screenshot_folder = path.clone();
                                }
                                Screen::DemoFolderBrowser => {
                                    state.demo_folder = path.clone();
                                }
                                _ => {}
                            }
                            state.active_screen = Screen::Main;
                        }
                    }
                    _ => {
                        handle_file_explorer_event(
                            &mut state.file_explorer,
                            &mut state.file_explorer_path,
                            event,
                        );
                    }
                }
            }
        }
    }
}

fn is_folder_browser(screen: &Screen) -> bool {
    matches!(
        screen,
        Screen::ScreenshotFolderBrowser | Screen::DemoFolderBrowser
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn unreadable_config_is_backed_up_only_on_reset() {
        let dir = std::env::temp_dir().join(format!("wadkeep-config-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let config = dir.join("config.toml");
        fs::write(&config, "profiles = [").unwrap();

        assert!(load_state(&config).is_err());
        assert_eq!(fs::read_to_string(&config).unwrap(), "profiles = [");

        let state = load_state_or_reset(&config).unwrap();
        assert!(state.profiles.is_empty() && state.profile_error.is_some());
        let backup = (fs::read_dir(&dir).unwrap().flatten())
            .find(|e| e.file_name().to_string_lossy().starts_with("backup_"))
            .unwrap();
        assert_eq!(fs::read_to_string(backup.path()).unwrap(), "profiles = [");
        assert!(load_state(&config).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }
}
