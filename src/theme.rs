use ratatui::{
    style::{Color, Style, Styled},
    text::Line,
    widgets::{Block, Padding},
};
use serde::{Deserialize, Serialize};

pub struct Theme {
    /// Background and default text color for the whole frame; `Style::default()` keeps the terminal's
    pub base: Style,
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
    pub file_dir: Style,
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
    Doom,
    Heretic,
    BlackAndWhite,
}

impl ThemeType {
    pub const ALL: [Self; 4] = [Self::Native, Self::Doom, Self::Heretic, Self::BlackAndWhite];
}

// PLAYPAL entries: tan walls, status bar digits, keycards, armor and fire. Text roles follow
// dsda-doom's defaults: gold totals, green values, grey for absent
const DOOM_BG: Color = Color::Rgb(0x17, 0x0f, 0x07);
const DOOM_BG_RAISED: Color = Color::Rgb(0x2b, 0x23, 0x0f);
const DOOM_HIGHLIGHT: Color = Color::Rgb(0x2f, 0x1b, 0x0b);
const DOOM_TAN: Color = Color::Rgb(0xbf, 0xa7, 0x8f);
const DOOM_TAN_DARK: Color = Color::Rgb(0x8b, 0x73, 0x5b);
const DOOM_GREY: Color = Color::Rgb(0x8b, 0x8b, 0x8b); // digits of weapons not owned
const DOOM_GOLD: Color = Color::Rgb(0xd7, 0xbb, 0x43);
const DOOM_YELLOW: Color = Color::Rgb(0xeb, 0xdb, 0x57); // digits of weapons owned
const DOOM_RED: Color = Color::Rgb(0xff, 0x3f, 0x3f);
const DOOM_FIRE: Color = Color::Rgb(0xff, 0x7f, 0x1b);
const DOOM_GREEN: Color = Color::Rgb(0x5b, 0xbf, 0x4f);
const DOOM_GREEN_BRIGHT: Color = Color::Rgb(0x77, 0xff, 0x6f);
const DOOM_BLUE: Color = Color::Rgb(0x87, 0xaf, 0xd7); // with yellow hotkeys, the title logo's blue and gold

// Heretic PLAYPAL entries, as used by its graphics: chain steel ramp for backgrounds and borders, logo and
// menu font green, message font silver, status bar digit gold, life gem gold
const HERETIC_BG: Color = Color::Rgb(0x14, 0x10, 0x24);
const HERETIC_BG_RAISED: Color = Color::Rgb(0x24, 0x24, 0x3c); // hint bar and selection
const HERETIC_SILVER: Color = Color::Rgb(0xb1, 0xb1, 0xb1);
const HERETIC_GREY: Color = Color::Rgb(0x7c, 0x7c, 0x7c);
const HERETIC_CHAIN: Color = Color::Rgb(0x6c, 0x6c, 0x88);
const HERETIC_GREEN: Color = Color::Rgb(0x5b, 0xbf, 0x4f);
const HERETIC_GOLD: Color = Color::Rgb(0xdc, 0x94, 0x1c);
const HERETIC_GOLD_BRIGHT: Color = Color::Rgb(0xfc, 0xc2, 0x46);
const HERETIC_GEM_GOLD: Color = Color::Rgb(0xf8, 0xbe, 0x03);
const HERETIC_YELLOW_KEY: Color = Color::Rgb(0xff, 0xdf, 0x00);
const HERETIC_PURPLE: Color = Color::Rgb(0x97, 0x8f, 0xdb);
const HERETIC_RED: Color = Color::Rgb(0xff, 0x4a, 0x4a);

pub fn get_theme(theme_type: ThemeType) -> Theme {
    match theme_type {
        ThemeType::BlackAndWhite => Theme {
            base: Style::default(),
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
            file_dir: Color::LightBlue.into(),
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
        ThemeType::Native => Theme {
            base: Style::default(),
            block_border: Color::White.into(),
            block_header: Style::default().white(),
            hint_bg: Color::Black,
            hotkey_fg: Color::Yellow,
            profile_primary: Style::default().bg(Color::Black).fg(Color::Reset),
            profile_secondary: Color::White.into(),
            sourceport: Color::Magenta.into(),
            file_primary: Style::default().fg(Color::Green),
            file_secondary: Style::default().fg(Color::Blue),
            file_error: Style::default().fg(Color::Red),
            file_dir: Color::LightBlue.into(),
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
        ThemeType::Doom => Theme {
            base: Style::default().bg(DOOM_BG).fg(DOOM_TAN),
            block_border: DOOM_TAN_DARK.into(),
            block_header: DOOM_BLUE.into(),
            hint_bg: DOOM_BG_RAISED,
            hotkey_fg: DOOM_YELLOW,
            profile_primary: Style::default().bg(DOOM_HIGHLIGHT).fg(Color::White),
            profile_secondary: DOOM_TAN.into(),
            sourceport: DOOM_FIRE.into(),
            file_primary: DOOM_GREEN_BRIGHT.into(),
            file_secondary: DOOM_GREEN.into(),
            file_error: DOOM_RED.into(),
            file_dir: DOOM_GOLD.into(),
            wrapper_on: DOOM_GREEN.into(),
            wrapper_off: DOOM_GREY.into(),
            proton_version: DOOM_FIRE.into(),
            proton_used: DOOM_FIRE.into(),
            proton_unused: DOOM_GREEN.into(),
            proton_special: DOOM_YELLOW.into(),
            proton_annotation: DOOM_GREY.into(),
            option_primary: DOOM_GREEN.into(),
            option_secondary: DOOM_FIRE.into(),
            stat_primary: DOOM_GOLD.into(),
            stat_secondary: DOOM_GREEN.into(),
            commandline_preview: DOOM_GREY.into(),
            placeholder: DOOM_GREY.into(),
        },
        ThemeType::Heretic => Theme {
            base: Style::default().bg(HERETIC_BG).fg(HERETIC_SILVER),
            block_border: HERETIC_CHAIN.into(),
            block_header: HERETIC_GREEN.into(),
            hint_bg: HERETIC_BG_RAISED,
            hotkey_fg: HERETIC_GEM_GOLD,
            profile_primary: Style::default().bg(HERETIC_BG_RAISED).fg(Color::White),
            profile_secondary: HERETIC_SILVER.into(),
            sourceport: HERETIC_PURPLE.into(),
            file_primary: HERETIC_GOLD_BRIGHT.into(),
            file_secondary: HERETIC_GOLD.into(),
            file_error: HERETIC_RED.into(),
            file_dir: HERETIC_GOLD.into(),
            wrapper_on: HERETIC_GREEN.into(),
            wrapper_off: HERETIC_GREY.into(),
            proton_version: HERETIC_PURPLE.into(),
            proton_used: HERETIC_GOLD.into(),
            proton_unused: HERETIC_GREEN.into(),
            proton_special: HERETIC_YELLOW_KEY.into(),
            proton_annotation: HERETIC_GREY.into(),
            option_primary: HERETIC_GREEN.into(),
            option_secondary: HERETIC_GOLD.into(),
            stat_primary: HERETIC_GOLD.into(),
            stat_secondary: HERETIC_GREEN.into(),
            commandline_preview: HERETIC_GREY.into(),
            placeholder: HERETIC_GREY.into(),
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
        .with_dir_style(theme.file_dir)
        .with_highlight_item_style(theme.profile_primary)
        .with_highlight_dir_style(theme.profile_primary)
        .with_highlight_symbol("> ")
}
