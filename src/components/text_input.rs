use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Position, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};

/// Bottom hints while a value that Enter saves is being edited
pub const TEXT_INPUT_HINTS: &[&[(&str, &str)]] = &[
    &[("Left/Right, Home/End", "Move Cursor")],
    &[("Ctrl+W", "Delete Word")],
    &[("Enter", "Save")],
    &[("Esc", "Cancel")],
];

pub enum TextInputAction {
    None,
    Submit,
    Cancel,
}

/// Editor for a value with no line breaks,
/// displayed word-wrapped after optional read-only text.
///
/// `cursor` is a char index, not a byte index.
///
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
            KeyCode::Char('w') if key.modifiers == KeyModifiers::CONTROL => {
                let chars: Vec<char> = self.value.chars().take(self.cursor).collect();
                let start = last_term_start(&chars);
                let end = self.byte_index(self.cursor);
                self.value.replace_range(self.byte_index(start)..end, "");
                self.cursor = start;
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

    /// Rows `render` needs at `width` to show everything without scrolling.
    pub fn height(&self, prefix: &[(&str, Style)], width: u16) -> u16 {
        if width == 0 {
            return 0;
        }
        let chars = self.styled_chars(prefix, Style::default());
        let positions = wrap_positions(&chars, width as usize);
        positions.last().map_or(0, |(row, _)| row + 1) as u16
    }

    /// `prefix`, a separating space if `prefix` has text, then the value.
    fn styled_chars<'a>(&'a self, prefix: &[(&'a str, Style)], style: Style) -> Vec<(char, Style)> {
        let separator = prefix
            .iter()
            .rev()
            .find(|(text, _)| !text.is_empty())
            .map(|&(_, prefix_style)| (" ", prefix_style));
        prefix
            .iter()
            .chain(&separator)
            .chain([&(self.value.as_str(), style)])
            .flat_map(|(text, style)| text.chars().map(move |c| (c, *style)))
            .collect()
    }

    /// Renders the value word-wrapped after a read-only `prefix` and a space, sharing its
    /// rows; with an empty `prefix`, the value alone. With `focused`, scrolls to keep the
    /// cursor visible and places the terminal cursor there.
    pub fn render(
        &self,
        frame: &mut Frame,
        area: Rect,
        prefix: &[(&str, Style)],
        style: Style,
        focused: bool,
    ) {
        let width = area.width as usize;
        if width == 0 || area.height == 0 {
            return;
        }
        let chars = self.styled_chars(prefix, style);
        let cursor = focused.then(|| chars.len() - self.value.chars().count() + self.cursor);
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

    fn byte_index(&self, char_index: usize) -> usize {
        self.value
            .char_indices()
            .nth(char_index)
            .map_or(self.value.len(), |(i, _)| i)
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

/// Where Ctrl+W starts deleting: the last term's opening quote if it has one, else the
/// term's start, plus one whitespace char before it. Trailing whitespace counts as part of
/// the term, and whitespace inside quotes doesn't split terms.
fn last_term_start(chars: &[char]) -> usize {
    let mut term_start = 0;
    let mut quote_start = None;
    let mut open_quote = None;
    let mut after_space = true;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match open_quote {
            Some(q) if c == q => open_quote = None,
            Some('"') if c == '\\' => i += 1, // Escaped char inside double quotes
            Some(_) => {}
            None if c.is_whitespace() => after_space = true,
            None => {
                if after_space {
                    (term_start, quote_start, after_space) = (i, None, false);
                }
                match c {
                    '"' | '\'' => (open_quote, quote_start) = (Some(c), Some(i)),
                    '\\' => i += 1,
                    _ => {}
                }
            }
        }
        i += 1;
    }
    let start = quote_start.unwrap_or(term_start);
    if start > 0 && chars[start - 1].is_whitespace() {
        start - 1
    } else {
        start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delete_last_term(text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        chars[..last_term_start(&chars)].iter().collect()
    }

    #[test]
    fn last_term_start_finds_term_boundaries() {
        assert_eq!(delete_last_term(""), "");
        assert_eq!(delete_last_term("abc"), "");
        assert_eq!(delete_last_term("a bc"), "a");
        assert_eq!(delete_last_term("a bc  "), "a");
        assert_eq!(delete_last_term("a \"b c\""), "a");
        assert_eq!(delete_last_term("a \"b c"), "a");
        assert_eq!(delete_last_term("a --opt=\"b c\""), "a --opt=");
        assert_eq!(delete_last_term("a 'b \" c'"), "a");
        assert_eq!(delete_last_term("a \"b \\\" c\""), "a");
        assert_eq!(delete_last_term("a b\\ c"), "a");
    }
}
