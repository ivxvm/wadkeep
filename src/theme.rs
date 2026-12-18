use ratatui::{
    style::{Color, Style, Styled},
    text::Line,
    widgets::{Block, Padding},
};
use serde::{Deserialize, Serialize};

pub struct Theme {
    pub block_border: Style,
    pub block_header: Style,
    pub hint_bg: Color,
    pub hotkey_fg: Color,
    pub profile_primary: Style,
    pub profile_secondary: Style,
    pub sourceport: Style,
    pub file_primary: Style,
    pub file_secondary: Style,
    pub file_error: Style,
    pub wrapper_on: Style,
    pub wrapper_off: Style,
    pub proton_version: Style,
    pub proton_used: Style,
    pub proton_unused: Style,
    pub proton_special: Style, // floating aliases: UMU-Latest, Proton - Experimental, ...
    pub proton_annotation: Style,
    pub option_primary: Style,
    pub option_secondary: Style,
    pub stat_primary: Style,
    pub stat_secondary: Style,
    pub commandline_preview: Style,
    /// Text standing in for missing data, e.g. "No demos recorded"
    pub placeholder: Style,
}

impl Default for Theme {
    fn default() -> Self {
        get_theme(ThemeType::default())
    }
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum ThemeType {
    #[default]
    Native,
    Alternative,
    BlackAndWhite,
    Custom,
}

impl ThemeType {
    pub const ALL: [Self; 4] = [
        Self::Native,
        Self::Alternative,
        Self::BlackAndWhite,
        Self::Custom,
    ];
}

pub fn get_theme(theme_type: ThemeType) -> Theme {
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
            proton_used: Color::White.into(),
            proton_unused: Color::White.into(),
            proton_special: Color::White.into(),
            proton_annotation: Color::White.into(),
            option_primary: Color::White.into(),
            option_secondary: Color::White.into(),
            stat_primary: Color::White.into(),
            stat_secondary: Color::White.into(),
            commandline_preview: Color::White.into(),
            placeholder: Color::White.into(),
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
            wrapper_off: Color::Cyan.into(),
            proton_version: Color::Magenta.into(),
            proton_used: Color::Blue.into(),
            proton_unused: Color::Green.into(),
            proton_special: Color::Yellow.into(),
            proton_annotation: Color::DarkGray.into(),
            stat_primary: Color::Blue.into(),
            stat_secondary: Color::Green.into(),
            commandline_preview: Color::DarkGray.into(),
            placeholder: Color::DarkGray.into(),
            option_primary: Color::Green.into(),
            option_secondary: Color::Cyan.into(),
        },
    }
}

pub fn get_file_explorer_theme(theme: &Theme) -> ratatui_explorer::Theme {
    let header = theme.block_header;
    ratatui_explorer::Theme::default()
        .with_block(
            Block::bordered()
                .border_style(theme.block_border)
                .padding(Padding::uniform(1)),
        )
        .with_title_top(move |file_explorer| {
            Line::from(format!(" {} ", file_explorer.cwd().display()).set_style(header))
        })
        .with_item_style(theme.profile_secondary)
        .with_highlight_item_style(theme.profile_primary)
        .with_highlight_dir_style(theme.profile_primary)
        .with_highlight_symbol("> ")
}
