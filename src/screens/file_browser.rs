//! Browser for picking a file or a folder, for whichever part of the state needs one.

use crossterm::event::{Event, KeyCode, KeyEventKind};
use ratatui::{
    Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout,
    },
    widgets::FrameExt,
};
use serde::{Deserialize, Serialize};

use crate::{
    State,
    components::file_explorer::{
        cd_to_path_or_home, handle_file_explorer_event, path_input_is_valid, render_path_input,
        try_open_folder,
    },
    components::hints::{render_hints, split_off_hints},
    screens::Screen,
    screens::demo_manager::{add_external_demo, replace_selected_demo},
    screens::file_manager::{add_file, replace_selected_file},
    screens::iwad_picker::set_iwad,
    screens::sourceport_picker::set_sourceport,
    sourceport::Sourceport,
};

/// What the picked path is for.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum BrowseTarget {
    Sourceport,
    Iwad,
    AddFile,
    /// The one selected in the file manager
    ModifyFile,
    AddDemo,
    /// The external one selected in the demo manager
    ModifyDemo,
    ScreenshotFolder,
    DemoFolder,
}

/// Folder targets take the selected folder itself and can be cleared; for the others, Enter
/// opens folders.
fn is_folder_target(target: BrowseTarget) -> bool {
    matches!(
        target,
        BrowseTarget::ScreenshotFolder | BrowseTarget::DemoFolder
    )
}

/// Starts at `start_path`, or at home if it's missing.
pub fn open_file_browser(state: &mut State, target: BrowseTarget, start_path: Option<String>) {
    cd_to_path_or_home(
        &mut state.file_explorer,
        &mut state.file_explorer_path,
        start_path,
    );
    state.active_screen = Screen::FileBrowser(target);
}

/// Where Esc leads.
fn back_screen(state: &State, target: BrowseTarget) -> Screen {
    match target {
        BrowseTarget::Sourceport => Screen::SourceportPicker,
        // The picker is skipped without IWADs to pick from
        BrowseTarget::Iwad if state.profile_iwads.is_empty() => Screen::Main,
        BrowseTarget::Iwad => Screen::IwadPicker,
        BrowseTarget::AddFile | BrowseTarget::ModifyFile => Screen::FileManager,
        BrowseTarget::AddDemo | BrowseTarget::ModifyDemo => Screen::DemoManager,
        BrowseTarget::ScreenshotFolder | BrowseTarget::DemoFolder => Screen::Main,
    }
}

/// Also leaves the browser.
fn apply_path(state: &mut State, target: BrowseTarget, path: String) {
    match target {
        BrowseTarget::Sourceport => set_sourceport(state, Sourceport::Executable(path)),
        BrowseTarget::Iwad => set_iwad(state, path),
        BrowseTarget::AddFile => add_file(state, path),
        BrowseTarget::ModifyFile => replace_selected_file(state, path),
        BrowseTarget::AddDemo => add_external_demo(state, path),
        BrowseTarget::ModifyDemo => replace_selected_demo(state, path),
        BrowseTarget::ScreenshotFolder => {
            state.screenshot_folder = path;
            state.active_screen = Screen::Main;
        }
        BrowseTarget::DemoFolder => {
            state.demo_folder = path;
            state.active_screen = Screen::Main;
        }
    }
}

pub fn render_file_browser_screen(state: &State, frame: &mut Frame, target: BrowseTarget) {
    let select_hints: &[(&str, &str)] = if is_folder_target(target) {
        &[("Enter", "Select"), ("Del", "Clear")]
    } else {
        &[("Enter", "Select")]
    };
    let hints: &[&[(&str, &str)]] = &[
        &[("Up/Down", "Navigate")],
        &[("(Shift+)Tab", "Prev/Next Match")],
        &[("Left", "Parent Dir"), ("Right", "Open Dir")],
        &[("Type", "Edit Path"), ("Backspace", "Erase")],
        select_hints,
        &[("Ctrl+H", "Toggle Hidden"), ("Esc", "Back")],
    ];
    let [main_area, hints_area] = split_off_hints(frame.area(), hints);
    let [path_area, explorer_area] = Layout::vertical([Length(5), Fill(1)]).areas(main_area);
    render_path_input(
        frame,
        path_area,
        &state.theme,
        &state.file_explorer,
        &state.file_explorer_path,
    );
    frame.render_widget_ref(state.file_explorer.widget(), explorer_area);
    render_hints(frame, hints_area, &state.theme, hints);
}

pub fn handle_file_browser_event(event: &Event, state: &mut State, target: BrowseTarget) {
    let Event::Key(k) = event else { return };
    if k.kind != KeyEventKind::Press {
        return;
    }
    match k.code {
        KeyCode::Esc => state.active_screen = back_screen(state, target),
        KeyCode::Delete if is_folder_target(target) => apply_path(state, target, String::new()),
        KeyCode::Enter if path_input_is_valid(&state.file_explorer, &state.file_explorer_path) => {
            if !is_folder_target(target)
                && try_open_folder(&mut state.file_explorer, &mut state.file_explorer_path)
            {
                return;
            }
            let selected = state.file_explorer.current();
            if let Some(path) = selected.map(|f| f.path.display().to_string()) {
                apply_path(state, target, path);
            }
        }
        _ => handle_file_explorer_event(
            &mut state.file_explorer,
            &mut state.file_explorer_path,
            event,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{handle_event, profile::Profile, render, screens::Screen, sourceport::Sourceport};
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    use ratatui::{
        DefaultTerminal, Terminal, TerminalOptions, Viewport,
        backend::{CrosstermBackend, TestBackend},
        layout::Rect,
    };
    use std::{fs, path::PathBuf};

    const MAIN: Screen = Screen::Main;
    const ALT: KeyModifiers = KeyModifiers::ALT;
    const NONE: KeyModifiers = KeyModifiers::NONE;

    /// Passed to handlers, which don't draw to it
    fn unused_terminal() -> DefaultTerminal {
        let viewport = Viewport::Fixed(Rect::new(0, 0, 80, 24));
        let backend = CrosstermBackend::new(std::io::stdout());
        Terminal::with_options(backend, TerminalOptions { viewport }).unwrap()
    }

    fn press(state: &mut State, code: KeyCode, modifiers: KeyModifiers) {
        let event = Event::Key(KeyEvent::new(code, modifiers));
        handle_event(&event, state, &mut unused_terminal());
    }

    fn is_browsing(state: &State) -> bool {
        let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
        terminal.draw(|frame| render(state, frame)).unwrap();
        terminal.backend().to_string().contains("Toggle Hidden")
    }

    /// On `screen` of a profile with everything set, then `key` pressed to open a browser.
    fn browsing(screen: Screen, key: char, modifiers: KeyModifiers) -> State {
        let mut state = State {
            profiles: vec![Profile {
                title: Some("Doom".into()),
                sourceport: Some(Sourceport::Executable("/old/woof".into())),
                iwad: Some("/old/doom2.wad".into()),
                files: vec!["/old/a.wad".into(), "/old/b.wad".into()],
                external_demos: vec!["/old/a.lmp".into(), "/old/b.lmp".into()],
                ..Default::default()
            }],
            profile_iwads: vec![("/old/doom2.wad".into(), 1)],
            screenshot_folder: "/old/shots".into(),
            demo_folder: "/old/demos".into(),
            active_screen: screen,
            ..Default::default()
        };
        assert!(!is_browsing(&state));
        press(&mut state, KeyCode::Char(key), modifiers);
        assert!(is_browsing(&state), "{key}");
        state
    }

    fn enter_path(state: &mut State, path: &str) {
        state.file_explorer_path.clear();
        for c in path.chars() {
            press(state, KeyCode::Char(c), NONE);
        }
        press(state, KeyCode::Enter, NONE);
    }

    /// A folder with a "sub" one and "new.wad" in it, which the caller removes.
    fn test_folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("wadkeep-browser-{name}-{}", std::process::id()));
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("new.wad"), b"x").unwrap();
        dir
    }

    #[test]
    fn esc_goes_back_without_changes() {
        for (screen, key, modifiers, back) in [
            (
                Screen::SourceportPicker,
                '1',
                NONE,
                Screen::SourceportPicker,
            ),
            (Screen::IwadPicker, '1', NONE, Screen::IwadPicker),
            (Screen::FileManager, 'a', NONE, Screen::FileManager),
            (Screen::FileManager, 'e', NONE, Screen::FileManager),
            (Screen::DemoManager, 'a', NONE, Screen::DemoManager),
            (Screen::DemoManager, 'e', NONE, Screen::DemoManager),
            (MAIN, 's', ALT, MAIN),
            (MAIN, 'd', ALT, MAIN),
        ] {
            let mut state = browsing(screen, key, modifiers);
            press(&mut state, KeyCode::Delete, NONE);
            // Only folder browsers have something to clear, and close then
            assert_eq!(is_browsing(&state), back != MAIN);
            let mut state = match back {
                Screen::Main => browsing(MAIN, key, modifiers),
                _ => state,
            };
            press(&mut state, KeyCode::Esc, NONE);
            assert!(!is_browsing(&state));
            assert!(state.active_screen == back, "{key} {back:?}");
            let profile = &state.profiles[0];
            assert_eq!(profile.iwad.as_deref(), Some("/old/doom2.wad"));
            assert_eq!(profile.files, ["/old/a.wad", "/old/b.wad"]);
            assert_eq!(profile.external_demos, ["/old/a.lmp", "/old/b.lmp"]);
            assert_eq!(state.screenshot_folder, "/old/shots");
            assert_eq!(state.demo_folder, "/old/demos");
        }
        // The IWAD picker is skipped without IWADs to pick from
        let mut state = browsing(Screen::IwadPicker, '1', NONE);
        state.profile_iwads.clear();
        press(&mut state, KeyCode::Esc, NONE);
        assert!(state.active_screen == MAIN);
    }

    #[test]
    fn enter_opens_folders_and_selects_files() {
        let dir = test_folder("files");
        let folder = dir.join("sub").display().to_string();
        let path = dir.join("new.wad").display().to_string();
        let select = |screen, key| {
            let mut state = browsing(screen, key, NONE);
            enter_path(&mut state, "/missing/new.wad");
            assert!(is_browsing(&state));
            enter_path(&mut state, &folder);
            assert!(is_browsing(&state));
            assert_eq!(state.file_explorer_path, format!("{folder}/"));
            enter_path(&mut state, &path);
            assert!(!is_browsing(&state));
            state
        };

        let state = select(Screen::SourceportPicker, '1');
        let sourceport = Some(Sourceport::Executable(path.clone()));
        assert!(state.active_screen == MAIN);
        assert_eq!(state.profiles[0].sourceport, sourceport);
        assert_eq!(state.last_sourceport, sourceport);

        let state = select(Screen::IwadPicker, '1');
        assert!(state.active_screen == MAIN);
        assert_eq!(state.profiles[0].iwad.as_ref(), Some(&path));
        assert_eq!(state.last_iwad_path.as_ref(), Some(&path));

        let state = select(Screen::FileManager, 'a');
        assert!(state.active_screen == Screen::FileManager);
        assert_eq!(state.profiles[0].files, ["/old/a.wad", "/old/b.wad", &path]);
        assert_eq!(state.active_file_idx, 2);
        assert_eq!(state.last_file_path.as_ref(), Some(&path));

        let state = select(Screen::FileManager, 'e');
        assert!(state.active_screen == Screen::FileManager);
        assert_eq!(state.profiles[0].files, [&path, "/old/b.wad"]);
        assert_eq!(state.active_file_idx, 0);
        assert_eq!(state.last_file_path.as_ref(), Some(&path));

        let state = select(Screen::DemoManager, 'a');
        let demos = &state.profiles[0].external_demos;
        assert!(state.active_screen == Screen::DemoManager);
        assert_eq!(*demos, ["/old/a.lmp", "/old/b.lmp", &path]);
        assert_eq!(state.active_demo_idx, 2);
        assert_eq!(state.last_demo_path.as_ref(), Some(&path));

        let state = select(Screen::DemoManager, 'e');
        assert!(state.active_screen == Screen::DemoManager);
        assert_eq!(state.profiles[0].external_demos, [&path, "/old/b.lmp"]);
        assert_eq!(state.active_demo_idx, 0);
        assert_eq!(state.last_demo_path.as_ref(), Some(&path));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tab_cycles_through_matches() {
        let dir = test_folder("matches");
        for name in ["doom1.wad", "DOOM2.wad", "doom3.wad", "other.wad"] {
            fs::write(dir.join(name), b"x").unwrap();
        }
        let mut state = browsing(Screen::FileManager, 'a', NONE);
        let selected = |state: &State| state.file_explorer.current().unwrap().name.clone();
        let type_path = |state: &mut State, name: &str| {
            state.file_explorer_path.clear();
            for c in dir.join(name).display().to_string().chars() {
                press(state, KeyCode::Char(c), NONE);
            }
        };

        type_path(&mut state, "doom");
        let typed = state.file_explorer_path.clone();
        let mut seen = vec![selected(&state)];
        for _ in 0..3 {
            press(&mut state, KeyCode::Tab, NONE);
            seen.push(selected(&state));
            assert_eq!(state.file_explorer_path, typed);
        }
        assert_eq!(seen[0], seen[3]);
        for expected in seen[..3].iter().rev() {
            press(&mut state, KeyCode::BackTab, KeyModifiers::SHIFT);
            assert_eq!(selected(&state), *expected);
            assert_eq!(state.file_explorer_path, typed);
        }
        seen.pop();
        seen.sort();
        assert_eq!(seen, ["DOOM2.wad", "doom1.wad", "doom3.wad"]);

        // Nothing to go to without a typed name or a match
        for name in ["", "missing"] {
            type_path(&mut state, name);
            let before = selected(&state);
            press(&mut state, KeyCode::Tab, NONE);
            assert_eq!(selected(&state), before);
        }

        type_path(&mut state, "doom");
        while selected(&state) != "DOOM2.wad" {
            press(&mut state, KeyCode::Tab, NONE);
        }
        press(&mut state, KeyCode::Enter, NONE);
        let path = dir.join("DOOM2.wad").display().to_string();
        assert_eq!(state.profiles[0].files.last(), Some(&path));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folder_browsers_select_and_clear_folders() {
        let dir = test_folder("folders");
        let folder = dir.join("sub").display().to_string();
        let folders =
            |state: &State| [&state.screenshot_folder, &state.demo_folder].map(Clone::clone);
        for (key, selected, cleared) in [
            ('s', [&folder, "/old/demos"], ["", "/old/demos"]),
            ('d', ["/old/shots", &folder], ["/old/shots", ""]),
        ] {
            let mut state = browsing(MAIN, key, ALT);
            enter_path(&mut state, &folder);
            assert!(state.active_screen == MAIN);
            assert_eq!(folders(&state), selected);

            let mut state = browsing(MAIN, key, ALT);
            press(&mut state, KeyCode::Delete, NONE);
            assert!(state.active_screen == MAIN);
            assert_eq!(folders(&state), cleared);
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
