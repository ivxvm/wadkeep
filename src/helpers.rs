use crossterm::{
    event::{
        Event, KeyCode, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
        PushKeyboardEnhancementFlags,
    },
    execute,
};
use log::warn;
use ratatui::{DefaultTerminal, text::Span};
use ratatui_explorer::{FileExplorer, FileExplorerBuilder, Input};
use std::{cmp::Ordering, io::stdout};

pub fn new_file_explorer() -> FileExplorer {
    FileExplorerBuilder::default()
        .sort_by(|a, b| natural_cmp(&a.name, &b.name))
        .build()
        .expect("failed to read current directory")
}

/// Case-insensitive, with digit runs compared by value (`map2` < `map10`).
/// Names equal under that order fall back to plain comparison to keep sorting deterministic.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        let ordering = match (ai.peek(), bi.peek()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take_number = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(d) = it.next_if(char::is_ascii_digit) {
                        digits.push(d);
                    }
                    digits.trim_start_matches('0').to_string()
                };
                let (x, y) = (take_number(&mut ai), take_number(&mut bi));
                x.len().cmp(&y.len()).then_with(|| x.cmp(&y))
            }
            _ => {
                let x = ai.next().unwrap().to_lowercase();
                let y = bi.next().unwrap().to_lowercase();
                x.cmp(y)
            }
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
}

pub fn wrap_index_offset(index: usize, offset: i32, total: usize) -> usize {
    let new_idx = (index as i32) + offset;
    if total == 0 {
        0
    } else if new_idx < 0 {
        total - 1
    } else if new_idx >= total as i32 {
        0
    } else {
        new_idx as usize
    }
}

/// The value after `current` in `all`, wrapping around; the first one if `current` isn't in `all`.
pub fn cycle<T: Copy + PartialEq>(all: &[T], current: T) -> T {
    let next = all.iter().position(|&v| v == current).map_or(0, |i| i + 1);
    all[next % all.len()]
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

/// Shortens `path` to fit `max_width` columns by replacing leading directories with `...`,
/// keeping as many trailing components as fit. The file name is always kept whole.
pub fn ellipsize_path(path: &str, max_width: usize) -> String {
    let width = |s: &str| Span::raw(s).width();
    if width(path) <= max_width {
        return path.to_string();
    }
    const ELLIPSIS: &str = "...";
    let mut components = path.trim_end_matches('/').rsplit('/');
    let mut suffix = components.next().unwrap_or_default().to_string();
    for component in components {
        let candidate = format!("{component}/{suffix}");
        if width(ELLIPSIS) + 1 + width(&candidate) > max_width {
            break;
        }
        suffix = candidate;
    }
    format!("{ELLIPSIS}/{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_advances_and_wraps() {
        let all = [None, Some(1), Some(2)];
        assert_eq!(cycle(&all, None), Some(1));
        assert_eq!(cycle(&all, Some(1)), Some(2));
        assert_eq!(cycle(&all, Some(2)), None);
        assert_eq!(cycle(&all, Some(9)), None);
    }

    #[test]
    fn natural_cmp_orders_case_insensitively_and_numerically() {
        let mut names = vec![
            "b.wad",
            "map10.wad",
            "A.wad",
            "Map2.wad",
            "a.wad",
            "map02.wad",
            "B",
        ];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            [
                "A.wad",
                "a.wad",
                "B",
                "b.wad",
                "Map2.wad",
                "map02.wad",
                "map10.wad"
            ]
        );
    }

    #[test]
    fn ellipsize_path_keeps_trailing_components_that_fit() {
        let p = "/home/ivxvm/games/crispy-heretic-7.2.0-win64/crispy-heretic.exe";
        assert_eq!(ellipsize_path(p, 100), p);
        assert_eq!(
            ellipsize_path(p, 50),
            ".../crispy-heretic-7.2.0-win64/crispy-heretic.exe"
        );
        assert_eq!(ellipsize_path(p, 30), ".../crispy-heretic.exe");
        assert_eq!(ellipsize_path(p, 5), ".../crispy-heretic.exe");
    }
}
