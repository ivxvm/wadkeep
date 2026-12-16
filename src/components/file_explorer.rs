use crossterm::event::{Event, KeyCode};
use log::warn;
use ratatui_explorer::{FileExplorer, FileExplorerBuilder, Input};

use crate::helpers::natural_cmp;

pub fn new_file_explorer() -> FileExplorer {
    FileExplorerBuilder::default()
        .sort_by(|a, b| natural_cmp(&a.name, &b.name))
        .build()
        .expect("failed to read current directory")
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
    match file_explorer.current().filter(|f| f.is_dir) {
        Some(dir) => file_explorer.set_cwd(dir.path.clone()).is_ok(),
        None => false,
    }
}

/// Adds Tab/Shift+Tab to the explorer's own Up/Down bindings.
pub fn handle_file_explorer_event(file_explorer: &mut FileExplorer, event: &Event) {
    let input = match event {
        Event::Key(k) if k.code == KeyCode::Tab => Input::Down,
        Event::Key(k) if k.code == KeyCode::BackTab /* Shift+Tab */ => Input::Up,
        _ => event.into(),
    };
    file_explorer.handle(input).unwrap();
}
