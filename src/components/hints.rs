use ratatui::{
    Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout, Rect,
    },
    style::{Styled, Stylize},
    text::{Line, Span, Text},
};

use crate::theme::Theme;

/// Takes the place of hints.
pub fn render_error(frame: &mut Frame, area: Rect, theme: &Theme, error: &str) {
    let style = theme.file_error.bg(theme.hint_bg);
    let line = Line::from(format!(" {error} ").set_style(style));
    frame.render_widget(line.centered(), area);
}

pub fn hint_spans<'a>(theme: &Theme, key: &str, label: &str) -> [Span<'a>; 2] {
    [
        format!(" {key}: ").bg(theme.hint_bg).fg(theme.hotkey_fg),
        // `base` fg, else a label on a block border takes the border's color
        Span::styled(format!("{label} "), theme.base.bg(theme.hint_bg)),
    ]
}

/// Key-only form of `hint_spans`, for when labels don't fit.
pub fn hint_key_span<'a>(theme: &Theme, key: &str) -> Span<'a> {
    format!(" {key} ").bg(theme.hint_bg).fg(theme.hotkey_fg)
}

/// Right-aligned hints for a block's bottom border, keys only if labels don't fit
/// `block_width`. `status` takes the place of the hint with its key, e.g. a "Copied!" notice.
pub fn border_hints<'a>(
    theme: &Theme,
    hints: &[(&str, &str)],
    status: Option<(&str, Span<'a>)>,
    block_width: u16,
) -> Line<'a> {
    if hints.is_empty() {
        return Line::default();
    }
    let hints_with = |compact: bool| {
        let mut spans: Vec<Span> = vec![" ".into()];
        for &(key, label) in hints {
            match &status {
                Some((status_key, span)) if *status_key == key => spans.push(span.clone()),
                _ if compact => spans.push(hint_key_span(theme, key)),
                _ => spans.extend(hint_spans(theme, key, label)),
            }
            spans.push(" ".into());
        }
        Line::from(spans).right_aligned()
    };
    let max_width = (block_width as usize).saturating_sub(2 /* corners */);
    Some(hints_with(false))
        .filter(|line| line.width() <= max_width)
        .unwrap_or_else(|| hints_with(true))
}

type HintGroup<'a> = &'a [(&'a str, &'a str)];
/// Hints on one line of one column
type HintLine<'a> = HintGroup<'a>;
/// Columns spread evenly across a row of the hints area, each a stack of lines
type HintColumns<'a> = Vec<Vec<HintLine<'a>>>;

#[derive(Clone, Copy)]
enum HintsMode {
    OneRow,
    /// Each group's items split between two rows, e.g. "A: Add" above "D: Delete"
    TwoRows,
    /// Keys only, each in its own column, so they spread evenly
    Compact,
    /// Keys only, on two rows each spread evenly, split where the top row first gets at least as wide
    CompactTwoRows,
}

impl HintsMode {
    /// The first mode that fits `width`, else the last resort `CompactTwoRows`.
    fn pick(groups: &[HintGroup], width: u16) -> Self {
        [Self::OneRow, Self::TwoRows, Self::Compact]
            .into_iter()
            .find(|mode| {
                mode.bands(groups)
                    .iter()
                    .all(|columns| mode.total_width(columns) < width as usize)
            })
            .unwrap_or(Self::CompactTwoRows)
    }

    fn height(self) -> u16 {
        match self {
            Self::OneRow | Self::Compact => 1,
            Self::TwoRows | Self::CompactTwoRows => 2,
        }
    }

    fn is_compact(self) -> bool {
        matches!(self, Self::Compact | Self::CompactTwoRows)
    }

    /// Rows of columns, each row spread evenly on its own.
    fn bands<'a>(self, groups: &[HintGroup<'a>]) -> Vec<HintColumns<'a>> {
        // Without descriptions, groups only matter for order: each item is its own column
        let items: HintColumns = groups
            .iter()
            .flat_map(|g| g.iter())
            .map(|item| vec![std::slice::from_ref(item)])
            .collect();
        match self {
            Self::OneRow => vec![groups.iter().map(|&g| vec![g]).collect()],
            Self::TwoRows => vec![
                groups
                    .iter()
                    .map(|g| {
                        let (top, bottom) = g.split_at(g.len().div_ceil(2));
                        vec![top, bottom]
                    })
                    .collect(),
            ],
            Self::Compact => vec![items],
            Self::CompactTwoRows => {
                // Most balanced split with the top row no narrower, so leading keys stay on top
                let split = (1..items.len())
                    .find(|&i| {
                        let (top, bottom) = items.split_at(i);
                        self.total_width(top) >= self.total_width(bottom)
                    })
                    .unwrap_or(items.len());
                let (top, bottom) = items.split_at(split);
                vec![top.to_vec(), bottom.to_vec()]
            }
        }
    }

    /// Width of `hint_spans` output (or just the padded key when compact), with
    /// single-space gaps between items.
    fn line_width(self, line: HintLine) -> usize {
        let items_width: usize = line
            .iter()
            .map(|(key, label)| {
                if self.is_compact() {
                    key.chars().count() + 2
                } else {
                    key.chars().count() + label.chars().count() + 4
                }
            })
            .sum();
        items_width + line.len().saturating_sub(1)
    }

    fn column_width(self, column: &[HintLine]) -> usize {
        column
            .iter()
            .map(|&line| self.line_width(line))
            .max()
            .unwrap_or(0)
    }

    fn total_width(self, columns: &[Vec<HintLine>]) -> usize {
        columns.iter().map(|column| self.column_width(column)).sum()
    }
}

/// Groups as slices, whether given as slices, arrays or Vecs.
fn as_groups<'a>(groups: &'a [impl AsRef<[(&'a str, &'a str)]>]) -> Vec<HintGroup<'a>> {
    groups.iter().map(AsRef::as_ref).collect()
}

/// Splits `area` into the screen's main area and a bottom hints area sized for `groups`.
pub fn split_off_hints<'a>(
    area: Rect,
    groups: &'a [impl AsRef<[(&'a str, &'a str)]>],
) -> [Rect; 2] {
    let height = HintsMode::pick(&as_groups(groups), area.width).height();
    Layout::vertical([Fill(1), Length(height)]).areas(area)
}

/// Spreads `(key, label)` groups across `area` in the most readable mode that fits.
pub fn render_hints<'a>(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    groups: &'a [impl AsRef<[(&'a str, &'a str)]>],
) {
    let groups = &as_groups(groups);
    let mode = match HintsMode::pick(groups, area.width) {
        mode if mode.height() > area.height => HintsMode::Compact,
        mode => mode,
    };
    let bands = mode.bands(groups);
    let band_height = mode.height() / bands.len() as u16;
    let band_areas = Layout::vertical(vec![Length(band_height); bands.len()]).split(area);
    for (columns, band_area) in bands.iter().zip(band_areas.iter()) {
        let mut constraints = Vec::new();
        for (i, column) in columns.iter().enumerate() {
            if i > 0 {
                constraints.push(Fill(1));
            }
            constraints.push(Length(mode.column_width(column) as u16));
        }
        let column_areas = Layout::horizontal(constraints).split(*band_area);
        for (column, column_area) in columns.iter().zip(column_areas.iter().step_by(2)) {
            let lines: Vec<Line> = column
                .iter()
                .map(|line| {
                    let mut spans = Vec::new();
                    for (i, (key, label)) in line.iter().enumerate() {
                        if i > 0 {
                            spans.push(" ".into());
                        }
                        if mode.is_compact() {
                            spans.push(hint_key_span(theme, key));
                        } else {
                            spans.extend(hint_spans(theme, key, label));
                        }
                    }
                    Line::from(spans)
                })
                .collect();
            frame.render_widget(Text::from(lines), *column_area);
        }
    }
}
