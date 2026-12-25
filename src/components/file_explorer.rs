use crossterm::event::{Event, KeyCode, KeyModifiers};
use log::warn;
use ratatui::{
    Frame,
    layout::Rect,
    style::Styled,
    text::Line,
    widgets::{Block, Padding},
};
use ratatui_explorer::{FileExplorer, FileExplorerBuilder, Input};
use std::path::{Component, Path, PathBuf};

use crate::{helpers::natural_cmp, theme::Theme};

const PARENT_ENTRY: &str = "../";

pub fn new_file_explorer() -> FileExplorer {
    FileExplorerBuilder::default()
        .sort_by(|a, b| natural_cmp(&a.name, &b.name))
        .build()
        .expect("failed to read current directory")
}

pub fn cd_to_path_or_home(
    file_explorer: &mut FileExplorer,
    path_input: &mut String,
    path: Option<String>,
) {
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
    *path_input = selection_path_input(file_explorer);
}

pub fn try_open_folder(file_explorer: &mut FileExplorer, path_input: &mut String) -> bool {
    let opened = match file_explorer.current().filter(|f| f.is_dir) {
        Some(dir) => file_explorer.set_cwd(dir.path.clone()).is_ok(),
        None => false,
    };
    if opened {
        *path_input = with_trailing_slash(file_explorer.cwd());
    }
    opened
}

/// Typing and Backspace edit the path input, Tab/Shift+Tab cycle through entries matching it, the
/// rest goes to the explorer.
pub fn handle_file_explorer_event(
    file_explorer: &mut FileExplorer,
    path_input: &mut String,
    event: &Event,
) {
    let Event::Key(k) = event else {
        return;
    };
    match k.code {
        KeyCode::Char(c)
            if !k
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            path_input.push(c);
            sync_explorer_to_path_input(file_explorer, path_input);
        }
        KeyCode::Backspace => {
            path_input.pop();
            sync_explorer_to_path_input(file_explorer, path_input);
        }
        // These keep the input as typed, so that pressing them again goes on to further matches
        KeyCode::Tab => cycle_match(file_explorer, path_input, true),
        KeyCode::BackTab /* Shift+Tab */ => cycle_match(file_explorer, path_input, false),
        _ => {
            let input: Input = event.into();
            if input == Input::None {
                return;
            }
            let old_cwd = file_explorer.cwd().clone();
            let old_selection = file_explorer.current().map(|f| f.path.clone());
            file_explorer.handle(input).unwrap();
            let cwd_changed = *file_explorer.cwd() != old_cwd;
            // The explorer resets the selection on these, so restore it where it makes sense
            let reselect = match input {
                Input::Left if cwd_changed => Some(old_cwd.clone()),
                Input::ToggleShowHidden | Input::ToggleShowParent => old_selection,
                _ => None,
            };
            let reselected =
                reselect.and_then(|path| file_explorer.files().iter().position(|f| f.path == path));
            if let Some(idx) = reselected {
                file_explorer.set_selected_idx(idx);
            }
            // Left at the root changes nothing but still shouldn't show the selection
            let shows_dir = reselected.is_none()
                && (cwd_changed
                    || matches!(
                        input,
                        Input::Left | Input::ToggleShowHidden | Input::ToggleShowParent
                    ));
            *path_input = if shows_dir {
                with_trailing_slash(file_explorer.cwd())
            } else {
                selection_path_input(file_explorer)
            };
        }
    }
}

/// Whether the input names the explorer's dir and its last segment, if any, prefixes an entry.
pub fn path_input_is_valid(file_explorer: &FileExplorer, path_input: &str) -> bool {
    let (dir, segment) = split_path_input(path_input);
    resolve_dir(dir).is_some_and(|dir| dir == *file_explorer.cwd())
        && (segment.is_empty() || find_prefix_match(file_explorer, segment).is_some())
}

/// Bordered "Path" block with the input on one line, scrolled to keep its end in view.
pub fn render_path_input(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    file_explorer: &FileExplorer,
    path_input: &str,
) {
    let block = Block::bordered()
        .border_style(theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Path ".set_style(theme.block_header));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    if path_input.is_empty() {
        frame.render_widget("Type a path".set_style(theme.placeholder), inner);
        frame.set_cursor_position((inner.x, inner.y));
        return;
    }
    let style = if path_input_is_valid(file_explorer, path_input) {
        theme.option_primary
    } else {
        theme.file_error
    };
    let len = path_input.chars().count();
    // One column stays free for the cursor
    let skip = (len + 1).saturating_sub(inner.width as usize);
    let visible: String = path_input.chars().skip(skip).collect();
    frame.render_widget(Line::from(visible.set_style(style)), inner);
    frame.set_cursor_position((inner.x + (len - skip) as u16, inner.y));
}

/// Input text for the explorer's selection, or its dir with a trailing slash when it's empty or
/// on "../".
fn selection_path_input(file_explorer: &FileExplorer) -> String {
    match file_explorer.current() {
        Some(f) if f.name != PARENT_ENTRY => f.path.display().to_string(),
        _ => with_trailing_slash(file_explorer.cwd()),
    }
}

/// Enters the input's dir if it exists, normalizing the input's dir part, and selects the first
/// entry its last segment prefixes.
fn sync_explorer_to_path_input(file_explorer: &mut FileExplorer, path_input: &mut String) {
    let (dir, segment) = split_path_input(path_input);
    let Some(dir) = resolve_dir(dir) else {
        return;
    };
    if dir != *file_explorer.cwd() && (!dir.is_dir() || file_explorer.set_cwd(&dir).is_err()) {
        return;
    }
    let segment = segment.to_string();
    if let Some(idx) = find_prefix_match(file_explorer, &segment) {
        file_explorer.set_selected_idx(idx);
    }
    *path_input = format!("{}{segment}", with_trailing_slash(&dir));
}

/// Selects the next or previous entry, wrapping around, whose name starts with the
/// input's last segment, ignoring case.
fn cycle_match(file_explorer: &mut FileExplorer, path_input: &str, forward: bool) {
    let (_, segment) = split_path_input(path_input);
    if segment.is_empty() || !path_input_is_valid(file_explorer, path_input) {
        return;
    }
    let lower_prefix = segment.to_lowercase();
    let files = file_explorer.files();
    let found = (1..=files.len())
        .map(|step| if forward { step } else { files.len() - step })
        .map(|offset| (file_explorer.selected_idx() + offset) % files.len())
        .find(|&idx| {
            let name = &files[idx].name;
            is_matchable(name, segment) && name.to_lowercase().starts_with(&lower_prefix)
        });
    if let Some(idx) = found {
        file_explorer.set_selected_idx(idx);
    }
}

/// Splits after the last slash: "/a/b/c" into "/a/b/" and "c".
fn split_path_input(path_input: &str) -> (&str, &str) {
    match path_input.rfind('/') {
        Some(i) => path_input.split_at(i + 1),
        None => ("", path_input),
    }
}

/// Absolute dir with "~" expanded and "." and ".." resolved lexically; None for relative ones.
fn resolve_dir(dir: &str) -> Option<PathBuf> {
    let dir = match dir.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            format!("{}{rest}", dirs::home_dir()?.display())
        }
        _ => dir.to_string(),
    };
    let dir = Path::new(&dir);
    if !dir.is_absolute() {
        return None;
    }
    let mut resolved = PathBuf::new();
    for component in dir.components() {
        match component {
            Component::ParentDir => {
                resolved.pop();
            }
            Component::CurDir => {}
            c => resolved.push(c),
        }
    }
    Some(resolved)
}

fn with_trailing_slash(dir: &Path) -> String {
    let dir = dir.display().to_string();
    if dir.ends_with('/') { dir } else { dir + "/" }
}

/// "../" only matches a prefix starting with "..", so a bare dir selects its first real entry.
fn is_matchable(name: &str, prefix: &str) -> bool {
    name != PARENT_ENTRY || prefix.starts_with("..")
}

/// First entry whose name starts with `prefix`, preferring a case-sensitive match.
fn find_prefix_match(file_explorer: &FileExplorer, prefix: &str) -> Option<usize> {
    let candidates = || {
        (file_explorer.files().iter().enumerate()).filter(|(_, f)| is_matchable(&f.name, prefix))
    };
    let lower_prefix = prefix.to_lowercase();
    (candidates().find(|(_, f)| f.name.starts_with(prefix)))
        .or_else(|| candidates().find(|(_, f)| f.name.to_lowercase().starts_with(&lower_prefix)))
        .map(|(idx, _)| idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_path_input_splits_after_last_slash() {
        assert_eq!(split_path_input("/a/b/c"), ("/a/b/", "c"));
        assert_eq!(split_path_input("/a/b/"), ("/a/b/", ""));
        assert_eq!(split_path_input("/"), ("/", ""));
        assert_eq!(split_path_input("abc"), ("", "abc"));
    }

    #[test]
    #[cfg(unix)] // "/a" isn't absolute on Windows, which needs a drive prefix
    fn resolve_dir_normalizes_absolute_dirs() {
        assert_eq!(resolve_dir("/a/b/"), Some("/a/b".into()));
        assert_eq!(resolve_dir("/a/b/../"), Some("/a".into()));
        assert_eq!(resolve_dir("/a/./b//"), Some("/a/b".into()));
        assert_eq!(resolve_dir("/../"), Some("/".into()));
        assert_eq!(resolve_dir("a/"), None);
        assert_eq!(resolve_dir(""), None);
        assert_eq!(resolve_dir("~a/"), None);
    }
}
