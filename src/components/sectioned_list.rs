use ratatui::{
    Frame,
    layout::{
        Constraint::{Fill, Length},
        Layout, Rect,
    },
    style::Styled,
    text::Line,
    widgets::{Block, Padding, Widget},
};

use crate::theme::Theme;

/// Item id plus its rendered line; ids are what `selected` is matched against.
pub type Item<'a> = (usize, Line<'a>);

/// Item id for rows that can't be selected.
pub const UNSELECTABLE: usize = usize::MAX;

/// Horizontal space taken by the block's borders, padding and the selection marker.
pub const ITEM_CHROME: usize = 6;

enum Row<'a> {
    Blank,
    Divider(&'a str),
    Item(usize, Line<'a>),
}

/// Renders sections as one bordered block: the first section's label is the block title,
/// the rest become dividers. Empty sections are skipped.
/// Returns the area of the selected item's text, if it's on screen.
pub fn render_sectioned_list(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    sections: Vec<(&str, Vec<Item>)>,
    selected: usize,
) -> Option<Rect> {
    let mut sections = sections.into_iter().filter(|(_, items)| !items.is_empty());
    let Some((title, first_items)) = sections.next() else {
        return None;
    };
    let mut rows = vec![Row::Blank];
    rows.extend(first_items.into_iter().map(|(i, l)| Row::Item(i, l)));
    for (label, items) in sections {
        rows.extend([Row::Blank, Row::Divider(label), Row::Blank]);
        rows.extend(items.into_iter().map(|(i, l)| Row::Item(i, l)));
    }
    rows.push(Row::Blank);

    let block = Block::bordered()
        .border_style(theme.block_border)
        .padding(Padding::horizontal(1))
        .title(format!(" {title} ").set_style(theme.block_header));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let selected_row = rows
        .iter()
        .position(|r| matches!(r, Row::Item(i, _) if *i == selected))
        .unwrap_or(0);
    // Unselectable rows right after the selection belong to it, e.g. its details
    let selected_end = selected_row
        + (rows.iter().skip(selected_row + 1))
            .take_while(|r| matches!(r, Row::Item(UNSELECTABLE, _)))
            .count();
    let height = inner.height as usize;
    // keep the row below the selection visible too, so the trailing padding shows at the end
    let offset = (selected_end + 2)
        .saturating_sub(height)
        .min(selected_row)
        .min(rows.len().saturating_sub(height));
    let mut selected_area = None;
    let buf = frame.buffer_mut();
    for (y, row) in (inner.y..inner.bottom()).zip(rows.iter().skip(offset)) {
        match row {
            Row::Blank => {}
            Row::Divider(label) => {
                let width = area.width as usize;
                let text = format!(" {label} ");
                let fill = width.saturating_sub(text.chars().count() + 2);
                let line = Line::from(vec![
                    "├".set_style(theme.block_border),
                    text.set_style(theme.block_header),
                    format!("{}┤", "─".repeat(fill)).set_style(theme.block_border),
                ]);
                line.render(Rect::new(area.x, y, area.width, 1), buf);
            }
            Row::Item(i, line) => {
                let row_area = Rect::new(inner.x, y, inner.width, 1);
                let is_selected = *i == selected;
                let mut line = line.clone();
                let marker = if is_selected { "> " } else { "  " };
                line.spans.insert(0, marker.into());
                line.render(row_area, buf);
                if is_selected {
                    buf.set_style(row_area, theme.profile_primary);
                    let [_, text_area] = row_area
                        .layout(&Layout::horizontal([Length(marker.len() as u16), Fill(1)]));
                    selected_area = Some(text_area);
                }
            }
        }
    }
    selected_area
}

/// " (N use[s])" suffix, or None when unused.
pub fn uses_annotation(uses: usize) -> Option<String> {
    match uses {
        0 => None,
        1 => Some(" (1 use)".into()),
        n => Some(format!(" ({n} uses)")),
    }
}
