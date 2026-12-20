use crossterm::event::{Event, KeyCode, KeyEventKind};
use ratatui::{
    Frame,
    layout::{Constraint::Length, Flex, Layout, Margin, Rect},
    style::{Color, Styled, Stylize},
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

/// Disciple of D'Sparil (WZRDC1 from heretic.wad), RGBA rows
const SPRITE: &[u8] = include_bytes!("about_sprite.rgba");
const SPRITE_WIDTH: usize = 69;
const SPRITE_HEIGHT: usize = 87;
const _: () = assert!(SPRITE.len() == SPRITE_WIDTH * SPRITE_HEIGHT * 4);
/// Blank cells kept between the logo or link and the sprite
const TEXT_CLEARANCE: u16 = 2;

/// Braille dot bits by (column, row) within a cell
const BRAILLE_DOTS: [(usize, usize, u8); 8] = [
    (0, 0, 0x01),
    (0, 1, 0x02),
    (0, 2, 0x04),
    (1, 0, 0x08),
    (1, 1, 0x10),
    (1, 2, 0x20),
    (0, 3, 0x40),
    (1, 3, 0x80),
];

fn sprite_pixel(x: usize, y: usize) -> Option<[u8; 3]> {
    let i = (y * SPRITE_WIDTH + x) * 4;
    (SPRITE[i + 3] > 0).then(|| [SPRITE[i], SPRITE[i + 1], SPRITE[i + 2]])
}

/// Source pixel range covered by dot `d` at `scale`, at least one pixel wide.
fn dot_span(d: usize, scale: f32, len: usize) -> std::ops::Range<usize> {
    let start = ((d as f32 / scale) as usize).min(len - 1);
    let end = (((d + 1) as f32 / scale) as usize).clamp(start + 1, len);
    start..end
}

/// Draws the sprite fit and centered in `area` as braille: a cell's 2x4 dots are about square, so
/// the sprite keeps its proportions. A dot is lit when most of its pixels are opaque; a cell takes
/// the most common color of its opaque pixels, so it stays within the sprite's palette.
fn render_sprite(frame: &mut Frame, area: Rect) {
    let scale = (area.width as f32 * 2.0 / SPRITE_WIDTH as f32)
        .min(area.height as f32 * 4.0 / SPRITE_HEIGHT as f32);
    let dots_width = (SPRITE_WIDTH as f32 * scale) as usize;
    let dots_height = (SPRITE_HEIGHT as f32 * scale) as usize;
    let cells_width = dots_width.div_ceil(2) as u16;
    let cells_height = dots_height.div_ceil(4) as u16;
    let left = area.x + area.width.saturating_sub(cells_width) / 2;
    let top = area.y + area.height.saturating_sub(cells_height) / 2;
    let buf = frame.buffer_mut();
    for cy in 0..cells_height.min(area.height) {
        for cx in 0..cells_width.min(area.width) {
            let mut bits = 0;
            let mut colors: Vec<([u8; 3], u32)> = Vec::new();
            for (dx, dy, bit) in BRAILLE_DOTS {
                let (x, y) = (cx as usize * 2 + dx, cy as usize * 4 + dy);
                if x >= dots_width || y >= dots_height {
                    continue;
                }
                let (mut opaque, mut total) = (0, 0);
                for sy in dot_span(y, scale, SPRITE_HEIGHT) {
                    for sx in dot_span(x, scale, SPRITE_WIDTH) {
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
                if opaque * 2 > total {
                    bits |= bit;
                }
            }
            let most_common = colors.iter().max_by_key(|(_, n)| *n);
            let Some(&([r, g, b], _)) = most_common.filter(|_| bits != 0) else {
                continue;
            };
            buf[(left + cx, top + cy)]
                .set_char(char::from_u32(0x2800 + bits as u32).unwrap())
                .set_fg(Color::Rgb(r, g, b));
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
    clear_around_text(frame, logo_area, &logo_text, main_area);
    clear_around_text(frame, link_area, &link_text, main_area);
    frame.render_widget(logo_text, logo_area);
    frame.render_widget(link_text, link_area);
}

/// Blanks cells near `text`'s glyphs so the sprite doesn't crowd it, following the text's outline.
fn clear_around_text(frame: &mut Frame, area: Rect, text: &Text, bounds: Rect) {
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
                buf[position].set_char(' ');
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
