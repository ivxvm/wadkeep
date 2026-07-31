use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};
use crustywad::Wad;
use ratatui::{
    DefaultTerminal, Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout,
    },
    style::Stylize,
    text::{Line, Text},
    widgets::{Block, FrameExt, List, ListState, Padding},
};
use ratatui_explorer::{FileExplorer, FileExplorerBuilder};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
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
struct Profile {
    title: String,
    sourceport: Option<String>,
    iwad: Option<String>,
    files: Vec<String>,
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
        if let Some((file, wad)) = find_primary_game_file(&self.files) {
            self.title = Path::new(&file)
                .file_stem()
                .and_then(|f| f.to_str())
                .unwrap_or("New profile")
                .to_string();
            self.primary_file = Some(file);
            self.primary_wad = Some(wad);
            self.is_initialized = true;
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
enum Area {
    Profiles,
    Settings,
    Stats,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
enum Screen {
    Main,
    SourceportPicker,
    IwadPicker,
    FileManager,
    FilePicker,
    WrapperManager,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
enum FileManagerScreen {
    Main,
    AddFile,
    ModifyFile,
}

#[derive(Debug, Serialize, Deserialize)]
struct State {
    active_profile_idx: usize,
    active_file_idx: usize,
    active_area: Area,
    active_screen: Screen,
    active_file_manager_screen: FileManagerScreen,
    should_exit: bool,
    should_confirm_deletion: bool,
    profiles: Vec<Profile>,
    recent_sourceports: Vec<String>,
    recent_iwads: Vec<String>,
    last_sourceport_path: Option<String>,
    last_iwad_path: Option<String>,
    last_file_path: Option<String>,
}

struct Context {
    file_explorer: FileExplorer,
    home_path: String,
}

impl Default for State {
    fn default() -> Self {
        State {
            active_profile_idx: 0,
            active_file_idx: 0,
            should_exit: false,
            should_confirm_deletion: false,
            active_area: Area::Profiles,
            active_screen: Screen::Main,
            active_file_manager_screen: FileManagerScreen::Main,
            profiles: vec![],
            recent_sourceports: vec![],
            recent_iwads: vec![],
            last_sourceport_path: None,
            last_iwad_path: None,
            last_file_path: None,
        }
    }
}

fn main() -> color_eyre::Result<()> {
    cli_log::init_cli_log!();
    color_eyre::install()?;
    ratatui::run(app)?;
    Ok(())
}

fn app(terminal: &mut DefaultTerminal) -> std::io::Result<()> {
    let mut state: State = confy::load("avtui", None).unwrap_or_default();
    state.should_exit = false;
    state.active_screen = Screen::Main;
    let mut context = Context {
        file_explorer: FileExplorerBuilder::build_with_theme(
            ratatui_explorer::Theme::default().add_default_title(),
        )?,
        home_path: std::env::home_dir()
            .and_then(|b| b.to_str().map(|s| s.to_string()))
            .unwrap_or_else(|| "/".to_owned()),
    };
    loop {
        terminal.draw(|frame| render(&state, &mut context, frame))?;
        handle_event(&crossterm::event::read()?, &mut state, &mut context);
        confy::store("avtui", None, &state).unwrap();
        if state.should_exit {
            break Ok(());
        }
    }
}

fn render(state: &State, context: &mut Context, frame: &mut Frame) {
    match state.active_screen {
        Screen::Main => {
            render_main_screen(state, frame);
        }
        Screen::FileManager => match state.active_file_manager_screen {
            FileManagerScreen::Main => render_file_manager_screen(state, frame),
            _ => frame.render_widget_ref(context.file_explorer.widget(), frame.area()),
        },
        Screen::SourceportPicker | Screen::IwadPicker => {
            frame.render_widget_ref(context.file_explorer.widget(), frame.area())
        }
        _ => {}
    }
}

fn render_main_screen(state: &State, frame: &mut Frame) {
    let main_layout = Layout::horizontal([Fill(1); 2]);
    let [profiles_area, details_area] = main_layout.areas(frame.area());

    let active_profile = state.profiles.get(state.active_profile_idx);
    let active_profile_files = active_profile.map(|p| p.files.clone()).unwrap_or_default();

    let profile_details_layout = Layout::vertical(vec![
        Length(5),
        Length(5),
        Length(u16::max(active_profile_files.len() as u16 + 4, 5)),
        Length(7),
        Fill(1),
    ]);
    let [
        sourceport_area,
        iwad_area,
        files_area,
        wrappers_area,
        extra_area,
    ] = profile_details_layout.areas(details_area);

    let profiles_instructions = if state.should_confirm_deletion {
        vec![
            " Press ".into(),
            "D".blue().bold(),
            " again to confirm ".into(),
        ]
    } else {
        vec![
            " Shift+Up/Down:".blue().bold(),
            " Move ".into(),
            "A:".blue().bold(),
            " Add ".into(),
            "D:".blue().bold(),
            " Delete ".into(),
            "Q:".blue().bold(),
            " Quit ".into(),
        ]
    };
    let profiles_block = Block::bordered()
        .padding(Padding::uniform(1))
        .title(" Profile ".bold())
        .title_bottom(Line::from(profiles_instructions).centered());
    let profiles_inner_area = profiles_block.inner(profiles_area);
    let profiles_list =
        List::new(state.profiles.iter().map(|p| p.title.clone())).highlight_symbol("> ");
    let mut profiles_list_state =
        ListState::default().with_selected(Some(state.active_profile_idx));
    frame.render_widget(profiles_block, profiles_area);
    frame.render_stateful_widget(profiles_list, profiles_inner_area, &mut profiles_list_state);

    let sourceport_block = Block::bordered()
        .padding(Padding::uniform(1))
        .title(Line::from(vec![" S: ".blue().bold(), "Sourceport ".bold()]));
    let sourceport_inner_area = sourceport_block.inner(sourceport_area);
    let sourceport_path = active_profile
        .and_then(|p| p.sourceport.clone())
        .unwrap_or(String::new())
        .yellow();
    frame.render_widget(sourceport_block, sourceport_area);
    frame.render_widget(Text::from(sourceport_path), sourceport_inner_area);

    let iwad_block = Block::bordered()
        .padding(Padding::uniform(1))
        .title(Line::from(vec![" I: ".blue().bold(), "IWAD ".bold()]));
    let iwad_inner_area = iwad_block.inner(iwad_area);
    let iwad_path = active_profile
        .and_then(|p| p.iwad.clone())
        .unwrap_or(String::new())
        .yellow();
    frame.render_widget(iwad_block, iwad_area);
    frame.render_widget(Text::from(iwad_path), iwad_inner_area);

    let files_block = Block::bordered()
        .padding(Padding::uniform(1))
        .title(Line::from(vec![" F: ".blue().bold(), "Files ".bold()]));
    let files_inner_area = files_block.inner(files_area);
    let files_list = List::new(active_profile_files);
    let mut files_list_state = ListState::default().with_selected(Some(state.active_file_idx));
    frame.render_widget(files_block, files_area);
    frame.render_stateful_widget(files_list, files_inner_area, &mut files_list_state);

    let wrappers_block = Block::bordered()
        .padding(Padding::uniform(1))
        .title(Line::from(vec![" Wrappers ".bold()]));
    frame.render_widget(&wrappers_block, wrappers_area);
    frame.render_widget(
        List::new(vec![
            Line::from(vec![
                "M: ".blue().bold(),
                "Mangohud:  ".into(),
                active_profile
                    .and_then(|p| p.mangohud_mode.map(|m| m.to_string().green()))
                    .unwrap_or("No".red()),
            ]),
            Line::from(vec![
                "P: ".blue().bold(),
                "Prime-Run: ".into(),
                active_profile
                    .and_then(|p| p.primerun_mode.map(|m| m.to_string().green()))
                    .unwrap_or("No".red()),
            ]),
            Line::from(vec!["U: ".blue().bold(), "Umu-Run:   ".into(), "No".red()]),
        ]),
        wrappers_block.inner(wrappers_area),
    );

    let extra_block = Block::bordered()
        .title(Line::from(vec![" E: ".blue().bold(), "Extra ".bold()]))
        .title_bottom(
            Line::from(vec![
                " L:".blue().bold(),
                " Layout".into(),
                " ?:".blue().bold(),
                " About ".into(),
            ])
            .centered(),
        );
    frame.render_widget(extra_block, extra_area);
}

fn render_file_manager_screen(state: &State, frame: &mut Frame) {
    let files_instructions = vec![
        " Up:".blue().bold(),
        " Prev ".into(),
        "Down:".blue().bold(),
        " Next ".into(),
        "A:".blue().bold(),
        " Add ".into(),
        "D: ".blue().bold(),
        " Delete ".into(),
        "E:".blue().into(),
        " Edit ".into(),
        "Q:".blue().bold(),
        " Quit ".into(),
    ];
    let files_block = Block::bordered()
        .title(" Files ".bold())
        .title_bottom(Line::from(files_instructions).centered());
    let files_inner_area = files_block.inner(frame.area());
    let active_profile = &state.profiles[state.active_profile_idx];
    let files_list = List::new(active_profile.files.clone()).highlight_symbol("> ");
    let mut files_list_state = ListState::default().with_selected(Some(state.active_file_idx));
    frame.render_widget(files_block, frame.area());
    frame.render_stateful_widget(files_list, files_inner_area, &mut files_list_state);
}

fn handle_event(event: &Event, mut state: &mut State, context: &mut Context) {
    match state.active_screen {
        Screen::Main => handle_main_screen_event(&event, &mut state, context),
        Screen::FileManager => handle_file_manager_event(&event, &mut state, context),
        Screen::SourceportPicker | Screen::IwadPicker => {
            if let Event::Key(k) = event
                && k.kind == KeyEventKind::Press
            {
                match k.code {
                    KeyCode::Esc => {
                        state.active_screen = Screen::Main;
                    }
                    KeyCode::Enter => {
                        if !try_open_folder(&mut context.file_explorer) {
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
                                _ => {}
                            }
                            state.active_screen = Screen::Main;
                        }
                    }
                    KeyCode::Char(c) => {
                        jump_to_letter(&mut context.file_explorer, c);
                    }
                    _ => {
                        context.file_explorer.handle(event).unwrap();
                    }
                }
            }
        }
        _ => {}
    }
}

fn handle_main_screen_event(event: &Event, mut state: &mut State, context: &mut Context) {
    match event {
        Event::Key(k) if k.kind == KeyEventKind::Press => {
            if state.should_confirm_deletion {
                match k.code {
                    KeyCode::Char('d') => {
                        state.profiles.remove(state.active_profile_idx);
                        if state.active_profile_idx == state.profiles.len() {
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
                    KeyCode::Up => handle_profile_nav(&mut state, -1),
                    KeyCode::Down => handle_profile_nav(&mut state, 1),
                    KeyCode::Char('a') => {
                        state.profiles.push(create_new_profile(state));
                    }
                    KeyCode::Char('d') => {
                        state.should_confirm_deletion = true;
                    }
                    KeyCode::Char('s') if profiles_count > 0 => {
                        cd_to_path_or_home(
                            active_profile
                                .and_then(|p| p.sourceport.as_ref())
                                .or(state.last_sourceport_path.as_ref())
                                .cloned(),
                            context,
                        );
                        state.active_screen = Screen::SourceportPicker;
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
                        state.active_screen = Screen::FileManager;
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
                KeyCode::Up => handle_file_manager_nav(&mut state, -1),
                KeyCode::Down => handle_file_manager_nav(&mut state, 1),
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
                KeyCode::Char(c) => {
                    jump_to_letter(&mut context.file_explorer, c);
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
                KeyCode::Char(c) => {
                    jump_to_letter(&mut context.file_explorer, c);
                }
                _ => context.file_explorer.handle(event).unwrap(),
            },
        },
        _ => {}
    }
}

fn handle_profile_nav(state: &mut State, offset: i32) {
    let new_idx = (state.active_profile_idx as i32) + offset;
    if new_idx < 0 {
        state.active_profile_idx = state.profiles.len() - 1;
    } else if new_idx >= state.profiles.len() as i32 {
        state.active_profile_idx = 0;
    } else {
        state.active_profile_idx = new_idx as usize;
    }
    let active_profile = &mut state.profiles[state.active_profile_idx];
    if !active_profile.is_initialized {
        active_profile.invalidate();
    }
}

fn handle_file_manager_nav(state: &mut State, offset: i32) {
    let active_profile = &state.profiles[state.active_profile_idx];
    let new_idx = (state.active_file_idx as i32) + offset;
    if new_idx < 0 {
        state.active_file_idx = active_profile.files.len() - 1;
    } else if new_idx >= active_profile.files.len() as i32 {
        state.active_file_idx = 0;
    } else {
        state.active_file_idx = new_idx as usize;
    }
}

fn create_new_profile(state: &State) -> Profile {
    let default_profile = Profile {
        title: "New profile".to_string(),
        ..Default::default()
    };
    if let Some(last_profile) = state.profiles.last() {
        Profile {
            sourceport: last_profile.sourceport.clone(),
            iwad: last_profile.iwad.clone(),
            mangohud_mode: last_profile.mangohud_mode,
            primerun_mode: last_profile.primerun_mode,
            umu_protonpath: last_profile.umu_protonpath.clone(),
            ..default_profile
        }
    } else {
        default_profile
    }
}

fn cd_to_path_or_home(path: Option<String>, context: &mut Context) {
    match path {
        Some(f) => context.file_explorer.set_working_file(f).unwrap(),
        None => context
            .file_explorer
            .set_cwd(context.home_path.clone())
            .unwrap(),
    }
}

fn find_primary_game_file(paths: &[String]) -> Option<(String, Wad)> {
    let re = Regex::new(r"^MAP\d\d$").unwrap();
    for path in paths {
        let p = Path::new(&path);
        if let Some(ext) = p.extension()
            && ext == "wad"
        {
            if let Ok(wad) = Wad::from_path_mapped(p)
                && wad.lumps().iter().any(|l| re.is_match(l.name()))
            {
                return Some((path.clone(), wad));
            }
        }
    }
    None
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
