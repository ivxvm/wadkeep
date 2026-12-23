//! Commandline section: extra args editing and copying included.

use arboard::Clipboard;
use crossterm::event::KeyEvent;
use log::warn;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Style, Styled, Stylize},
    text::Line,
    widgets::{Block, Padding},
};
use std::process::Command;

use crate::{
    State,
    components::hints::border_hints,
    components::text_input::{TextInput, TextInputAction},
    profile::Profile,
    theme::Theme,
};

/// In place of a commandline that can't be built
pub const NEEDS_SOURCEPORT_AND_IWAD: &str = "Select sourceport and IWAD first";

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
    let copied_status = state.commandline_copied.map(|copied| {
        let (text, style) = match copied {
            true => (" Copied! ", state.theme.option_primary),
            false => (" Copying failed ", state.theme.file_error),
        };
        ("C", text.set_style(style).bg(state.theme.hint_bg))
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
    let clipboard = match state.clipboard.take() {
        Some(clipboard) => Ok(clipboard),
        None => Clipboard::new(),
    };
    let result = clipboard.and_then(|mut clipboard| {
        clipboard.set_text(format!("{cmd:?}"))?;
        Ok(clipboard)
    });
    state.commandline_copied = Some(result.is_ok());
    match result {
        Ok(clipboard) => state.clipboard = Some(clipboard),
        Err(e) => warn!("Failed to copy commandline: {e}"),
    }
}
