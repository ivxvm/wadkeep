use crossterm::event::{Event, KeyCode, KeyEventKind};
use ratatui::{
    Frame,
    layout::{Constraint::Length, Flex, Layout, Margin, Rect},
    style::{Color, Style, Styled, Stylize},
    text::{Line, Text},
};

use crate::{
    State,
    components::hints::{hint_spans, split_off_hints},
    screens::Screen,
    theme::ThemeType,
};

const BACK_HINT: (&str, &str) = ("Esc, Q", "Back");
const HINTS: &[&[(&str, &str)]] = &[&[BACK_HINT]];

const LOGO: &str = r"
 _    _           _ _            ______
| |  | |         | | |           | ___ \
| |  | | __ _  __| | | _____  ___| |_/ /
| |/\| |/ _` |/ _` | |/ / _ \/ _ \  __/
\  /\  / (_| | (_| |   <  __/  __/ |
 \/  \/ \__,_|\__,_|_|\_\___|\___\_|";

/// Disciple of D'Sparil (WZRDC1 from heretic.wad, a stray dark pixel atop the hood retouched), RGBA rows
const SPRITE: &[u8] = include_bytes!("about_sprite.rgba");
const SPRITE_WIDTH: usize = 69;
const SPRITE_HEIGHT: usize = 87;
const _: () = assert!(SPRITE.len() == SPRITE_WIDTH * SPRITE_HEIGHT * 4);
/// Blank cells kept between the logo or link and the sprite
const TEXT_CLEARANCE: u16 = 2;

fn sprite_pixel(x: usize, y: usize) -> Option<[u8; 3]> {
    let i = (y * SPRITE_WIDTH + x) * 4;
    (SPRITE[i + 3] > 0).then(|| [SPRITE[i], SPRITE[i + 1], SPRITE[i + 2]])
}

/// Source pixel range covered by output pixel `d` at `scale`, at least one pixel wide.
fn pixel_span(d: usize, scale: f32, len: usize) -> std::ops::Range<usize> {
    let start = ((d as f32 / scale) as usize).min(len - 1);
    let end = (((d + 1) as f32 / scale) as usize).clamp(start + 1, len);
    start..end
}

/// Color of output pixel (x, y) at `scale`: lit when most of its source pixels are opaque, taking
/// their most common color so it stays within the sprite's palette.
fn scaled_pixel(x: usize, y: usize, scale: f32) -> Option<[u8; 3]> {
    let (mut opaque, mut total) = (0, 0);
    let mut colors: Vec<([u8; 3], u32)> = Vec::new();
    for sy in pixel_span(y, scale, SPRITE_HEIGHT) {
        for sx in pixel_span(x, scale, SPRITE_WIDTH) {
            total += 1;
            if let Some(rgb) = sprite_pixel(sx, sy) {
                opaque += 1;
                match colors.iter_mut().find(|(c, _)| *c == rgb) {
                    Some((_, n)) => *n += 1,
                    None => colors.push((rgb, 1)),
                }
            }
        }
    }
    if opaque * 2 <= total {
        return None;
    }
    colors.into_iter().max_by_key(|(_, n)| *n).map(|(c, _)| c)
}

/// Draws the sprite fit and centered in `area` with half blocks: a cell holds two about square
/// pixels, top as foreground and bottom as background. Block elements are in nearly every
/// monospace font, unlike braille, whose font fallback can stall the terminal for seconds.
fn render_sprite(frame: &mut Frame, area: Rect) {
    let scale = (area.width as f32 / SPRITE_WIDTH as f32)
        .min(area.height as f32 * 2.0 / SPRITE_HEIGHT as f32);
    let pixels_width = (SPRITE_WIDTH as f32 * scale) as usize;
    let pixels_height = (SPRITE_HEIGHT as f32 * scale) as usize;
    let cells_width = pixels_width as u16;
    let cells_height = pixels_height.div_ceil(2) as u16;
    let left = area.x + area.width.saturating_sub(cells_width) / 2;
    let top = area.y + area.height.saturating_sub(cells_height) / 2;
    let buf = frame.buffer_mut();
    for cy in 0..cells_height.min(area.height) {
        for cx in 0..cells_width.min(area.width) {
            let x = cx as usize;
            let y = cy as usize * 2;
            let upper = scaled_pixel(x, y, scale);
            let lower = (y + 1 < pixels_height)
                .then(|| scaled_pixel(x, y + 1, scale))
                .flatten();
            let cell = &mut buf[(left + cx, top + cy)];
            match (upper, lower) {
                (Some([r, g, b]), lower) => {
                    cell.set_char('▀').set_fg(Color::Rgb(r, g, b));
                    if let Some([r, g, b]) = lower {
                        cell.set_bg(Color::Rgb(r, g, b));
                    }
                }
                (None, Some([r, g, b])) => {
                    cell.set_char('▄').set_fg(Color::Rgb(r, g, b));
                }
                (None, None) => {}
            }
        }
    }
}

pub fn open_about_screen(state: &mut State) {
    state.active_screen = Screen::About;
}

pub fn render_about_screen(state: &State, frame: &mut Frame) {
    let [main_area, hints_area] = split_off_hints(frame.area(), HINTS);
    let theme = &state.theme;
    let (key, label) = BACK_HINT;
    frame.render_widget(
        Line::from(hint_spans(theme, key, label).to_vec()).centered(),
        hints_area,
    );

    let logo: Vec<&str> = LOGO.trim_start_matches('\n').lines().collect();
    let logo_width = logo.iter().map(|l| l.len()).max().unwrap_or(0) as u16;
    let link = env!("CARGO_PKG_REPOSITORY");

    // The monochrome theme has no shade to set the sprite apart from the text
    if state.color_scheme != ThemeType::BlackAndWhite {
        render_sprite(frame, main_area);
    }

    // Art lines are left-aligned within one centered box; centering each line would skew them
    let fits = logo_width <= main_area.width && logo.len() as u16 + 2 <= main_area.height;
    let logo_text = if fits {
        Text::from_iter(logo.into_iter().map(|l| Line::from(l.fg(theme.hotkey_fg))))
    } else {
        Text::from(Line::from("wadkeep".fg(theme.hotkey_fg)))
    };
    let [text_area] = Layout::vertical([Length(logo_text.height() as u16 + 2)])
        .flex(Flex::Center)
        .areas(main_area);

    let [logo_area, _, link_area] =
        Layout::vertical([Length(logo_text.height() as u16), Length(1), Length(1)])
            .areas(text_area);
    let [logo_area] = Layout::horizontal([Length(logo_text.width() as u16)])
        .flex(Flex::Center)
        .areas(logo_area);
    let link_text = Text::from(link.set_style(theme.block_header));
    let [link_area] = Layout::horizontal([Length(link_text.width() as u16)])
        .flex(Flex::Center)
        .areas(link_area);
    clear_around_text(frame, logo_area, &logo_text, main_area, theme.base);
    clear_around_text(frame, link_area, &link_text, main_area, theme.base);
    frame.render_widget(logo_text, logo_area);
    frame.render_widget(link_text, link_area);
}

/// Blanks cells near `text`'s glyphs so the sprite doesn't crowd it, following the text's outline.
fn clear_around_text(frame: &mut Frame, area: Rect, text: &Text, bounds: Rect, base: Style) {
    let buf = frame.buffer_mut();
    for (line, y) in text.lines.iter().zip(area.y..) {
        let chars = line.spans.iter().flat_map(|span| span.content.chars());
        for (ch, x) in chars.zip(area.x..) {
            if ch == ' ' {
                continue;
            }
            let near = Rect::new(x, y, 1, 1)
                .outer(Margin::new(TEXT_CLEARANCE, TEXT_CLEARANCE))
                .intersection(bounds);
            for position in near.positions() {
                buf[position].reset();
                buf[position].set_style(base); // Half blocks may have set a background
            }
        }
    }
}

pub fn handle_about_screen_event(event: &Event, state: &mut State) {
    let Event::Key(k) = event else { return };
    if k.kind != KeyEventKind::Press {
        return;
    }
    if let KeyCode::Char('q') | KeyCode::Esc = k.code {
        state.active_screen = Screen::Main;
    }
}
