use crossterm::event::{Event, KeyCode, KeyEventKind};
use ratatui::{
    Frame,
    layout::Rect,
    style::Styled,
    text::Line,
    widgets::{Block, List, Padding},
};

use crate::{
    State,
    components::hints::{hint_spans, render_hints, split_off_hints},
    levelstat::LevelstatSession,
    screens::{
        Screen,
        main_layout::SECTION_CHROME,
        main_screen::{STATS_DATE_FORMAT, total_title},
    },
    theme::Theme,
};

pub fn open_levelstat_screen(state: &mut State) {
    state.levelstat_scroll = 0;
    state.active_screen = Screen::Levelstat;
}

/// Each session as a date header over its lines as the port wrote them, `spaced` with
/// a blank line between sessions and the lines indented.
pub fn levelstat_lines<'a>(
    theme: &'a Theme,
    sessions: &'a [LevelstatSession],
    spaced: bool,
) -> impl Iterator<Item = Line<'a>> {
    sessions.iter().enumerate().flat_map(move |(idx, session)| {
        let gap = (spaced && idx > 0).then(Line::default);
        let started_at = session.started_at.format(STATS_DATE_FORMAT);
        let mut header = Line::from(started_at.to_string().set_style(theme.stat_secondary));
        if session.lines.is_empty() {
            header.push_span(" - no levels completed".set_style(theme.placeholder));
        }
        let indent = if spaced { "  " } else { "" };
        let lines = (session.lines.iter())
            .map(move |l| Line::from(format!("{indent}{l}").set_style(theme.stat_primary)));
        gap.into_iter().chain([header]).chain(lines)
    })
}

/// All sessions of the active profile, latest first, scrolled if they don't fit.
pub fn render_levelstat_screen(state: &State, frame: &mut Frame) {
    let sessions = &state.profiles[state.active_profile_idx].levelstats;
    let gaps_count = sessions.len().saturating_sub(1);
    let rows_count = gaps_count + sessions.iter().map(|s| 1 + s.lines.len()).sum::<usize>();
    let hints_with = |scrolls: bool| -> Vec<&[(&str, &str)]> {
        match scrolls {
            true => vec![&[("Up/Down, J/K", "Scroll")], &[("Esc, Q", "Back")]],
            false => vec![&[("Esc, Q", "Back")]],
        }
    };
    let mut hints = hints_with(false);
    let mut areas = split_off_hints(frame.area(), &hints);
    let inner_height =
        |[main_area, _]: [Rect; 2]| main_area.height.saturating_sub(SECTION_CHROME) as usize;
    // The scroll hint can take another hints row, which only leaves less room
    if rows_count > inner_height(areas) {
        hints = hints_with(true);
        areas = split_off_hints(frame.area(), &hints);
    }
    let [main_area, hints_area] = areas;
    let spans =
        (hints.iter().flat_map(|group| group.iter()).enumerate()).flat_map(|(i, &(key, label))| {
            let gap = (i > 0).then(|| "  ".into());
            gap.into_iter().chain(hint_spans(&state.theme, key, label))
        });
    // Centered on one line if it fits, like the about screen's
    let line = Line::from_iter(spans).centered();
    match line.width() <= hints_area.width as usize {
        true => frame.render_widget(line, hints_area),
        false => render_hints(frame, hints_area, &state.theme, &hints),
    }

    let block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Levelstat ".set_style(state.theme.block_header))
        .title(total_title(&state.theme, sessions.len()));
    let inner_area = block.inner(main_area);
    frame.render_widget(block, main_area);
    if sessions.is_empty() {
        frame.render_widget(
            "No levels completed yet".set_style(state.theme.placeholder),
            inner_area,
        );
        return;
    }
    let max_scroll = rows_count.saturating_sub(inner_area.height as usize);
    state.levelstat_max_scroll.set(max_scroll);
    let lines =
        levelstat_lines(&state.theme, sessions, true).skip(state.levelstat_scroll.min(max_scroll));
    frame.render_widget(List::new(lines), inner_area);
}

pub fn handle_levelstat_screen_event(event: &Event, state: &mut State) {
    let Event::Key(k) = event else { return };
    if k.kind != KeyEventKind::Press {
        return;
    }
    let max_scroll = state.levelstat_max_scroll.get();
    match k.code {
        KeyCode::Esc | KeyCode::Char('q') => state.active_screen = Screen::Main,
        KeyCode::Up | KeyCode::Char('k') => {
            state.levelstat_scroll = state.levelstat_scroll.min(max_scroll).saturating_sub(1);
        }
        KeyCode::Down | KeyCode::Char('j') => {
            state.levelstat_scroll = (state.levelstat_scroll + 1).min(max_scroll);
        }
        _ => {}
    }
}
