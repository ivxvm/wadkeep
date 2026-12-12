use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Position, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};

pub enum TextInputAction {
    None,
    Submit,
    Cancel,
}

/// Single-line text editor. `cursor` is a char index, not a byte index.
#[derive(Debug, Default, Clone)]
pub struct TextInput {
    value: String,
    cursor: usize,
}

impl TextInput {
    pub fn new(value: impl Into<String>) -> Self {
        let value = value.into();
        let cursor = value.chars().count();
        Self { value, cursor }
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> TextInputAction {
        let len = self.value.chars().count();
        match key.code {
            KeyCode::Enter => return TextInputAction::Submit,
            KeyCode::Esc => return TextInputAction::Cancel,
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(len),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = len,
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.value.remove(self.byte_index(self.cursor));
            }
            KeyCode::Delete if self.cursor < len => {
                self.value.remove(self.byte_index(self.cursor));
            }
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.value.insert(self.byte_index(self.cursor), c);
                self.cursor += 1;
            }
            _ => {}
        }
        TextInputAction::None
    }

    /// Renders the input word-wrapped after a read-only `prefix`, with the cursor inside it.
    pub fn render_after(
        &self,
        frame: &mut Frame,
        area: Rect,
        prefix: &[(&str, Style)],
        style: Style,
    ) {
        let mut segments: Vec<(&str, Style)> = prefix.to_vec();
        segments.push((&self.value, style));
        let prefix_len: usize = prefix.iter().map(|(text, _)| text.chars().count()).sum();
        render_wrapped(frame, area, &segments, Some(prefix_len + self.cursor));
    }

    fn byte_index(&self, char_index: usize) -> usize {
        self.value
            .char_indices()
            .nth(char_index)
            .map_or(self.value.len(), |(i, _)| i)
    }
}

/// Word-wraps styled segments into `area`. With `cursor` (a char index into the joined
/// segments), scrolls to keep it visible and places the terminal cursor there.
pub fn render_wrapped(
    frame: &mut Frame,
    area: Rect,
    segments: &[(&str, Style)],
    cursor: Option<usize>,
) {
    let width = area.width as usize;
    if width == 0 || area.height == 0 {
        return;
    }
    let chars: Vec<(char, Style)> = segments
        .iter()
        .flat_map(|(text, style)| text.chars().map(move |c| (c, *style)))
        .collect();
    let positions = wrap_positions(&chars, width);
    let row_count = positions.last().map_or(0, |(row, _)| row + 1);
    let mut rows: Vec<Vec<Span>> = vec![Vec::new(); row_count];
    for (&(c, style), &(row, _)) in chars.iter().zip(&positions) {
        match rows[row].last_mut() {
            Some(span) if span.style == style => span.content.to_mut().push(c),
            _ => rows[row].push(Span::styled(c.to_string(), style)),
        }
    }
    let scroll = cursor.map_or(0, |i| {
        positions[i].0.saturating_sub(area.height as usize - 1)
    });
    let lines: Vec<Line> = rows.into_iter().map(Line::from).collect();
    frame.render_widget(Paragraph::new(lines).scroll((scroll as u16, 0)), area);
    if let Some(i) = cursor {
        let (row, col) = positions[i];
        frame.set_cursor_position(Position::new(
            area.x + col as u16,
            area.y + (row - scroll) as u16,
        ));
    }
}

/// `(row, col)` of each char plus one past the end. Words move to the next row when they
/// don't fit; words longer than `width` are broken.
fn wrap_positions(chars: &[(char, Style)], width: usize) -> Vec<(usize, usize)> {
    let mut positions = Vec::with_capacity(chars.len() + 1);
    let (mut row, mut col) = (0, 0);
    let mut i = 0;
    while i < chars.len() {
        let word_len = chars[i..].iter().take_while(|(c, _)| *c != ' ').count();
        if word_len == 0 {
            // Spaces at the edge hang off the row instead of starting the next one
            positions.push((row, col.min(width)));
            col = (col + 1).min(width);
            i += 1;
            continue;
        }
        if col > 0 && col + word_len > width {
            (row, col) = (row + 1, 0);
        }
        for _ in 0..word_len {
            if col == width {
                (row, col) = (row + 1, 0);
            }
            positions.push((row, col));
            col += 1;
        }
        i += word_len;
    }
    if col == width {
        (row, col) = (row + 1, 0);
    }
    positions.push((row, col));
    positions
}
