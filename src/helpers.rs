use crossterm::{
    event::{
        Event, KeyCode, KeyModifiers, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
        PushKeyboardEnhancementFlags,
    },
    execute,
};
use log::warn;
use ratatui::DefaultTerminal;
use ratatui_explorer::{FileExplorer, Input};
use std::io::stdout;

pub fn wrap_index_offset(index: usize, offset: i32, total: usize) -> usize {
    let new_idx = (index as i32) + offset;
    if new_idx < 0 {
        total - 1
    } else if new_idx >= total as i32 {
        0
    } else {
        new_idx as usize
    }
}

pub fn cd_to_path_or_home(file_explorer: &mut FileExplorer, path: Option<String>) {
    path.and_then(|f| {
        file_explorer
            .set_working_file(f)
            .inspect_err(|e| warn!("Couldn't set working file: {:?}", e))
            .ok()
    })
    .or_else(|| {
        file_explorer
            .set_cwd(dirs::home_dir().unwrap_or("/".into()))
            .ok()
    });
}

pub fn jump_to_letter(file_explorer: &mut FileExplorer, letter: char) {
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

pub fn try_open_folder(file_explorer: &mut FileExplorer) -> bool {
    if file_explorer.current().is_dir {
        file_explorer
            .set_cwd(file_explorer.current().path.clone())
            .map_or(false, |_| true)
    } else {
        false
    }
}

/// Adds W/S and Tab/Shift+Tab to the explorer's own Up/Down bindings.
pub fn handle_file_explorer_event(file_explorer: &mut FileExplorer, event: &Event) {
    let input = match event {
        Event::Key(k) if k.code == KeyCode::Tab => Input::Down,
        Event::Key(k) if k.code == KeyCode::BackTab /* Shift+Tab */ => Input::Up,
        Event::Key(k) if k.modifiers == KeyModifiers::NONE && k.code == KeyCode::Char('w') => {
            Input::Up
        }
        Event::Key(k) if k.modifiers == KeyModifiers::NONE && k.code == KeyCode::Char('s') => {
            Input::Down
        }
        _ => event.into(),
    };
    file_explorer.handle(input).unwrap();
}

/// Opts into the kitty keyboard protocol where supported, so Ctrl+Tab is distinguishable from Tab.
pub fn init_terminal() -> DefaultTerminal {
    let terminal = ratatui::init();
    let _ = execute!(
        stdout(),
        PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
    );
    terminal
}

pub fn restore_terminal() {
    // Pop before leaving the alternate screen, which has its own flags stack
    let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
    ratatui::restore();
}
