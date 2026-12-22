use crossterm::event::{Event, KeyCode, KeyEventKind};
use ratatui::{
    Frame,
    layout::Rect,
    style::Styled,
    text::Line,
    widgets::{Block, Padding},
};

use crate::{
    State,
    components::confirmation::{Confirmation, render_confirmation},
    components::hints::{render_hints, split_off_hints},
    components::sectioned_list::{Item, UNSELECTABLE, render_sectioned_list},
    helpers::wrap_index_offset,
    levelstat::LevelstatSession,
    screens::{
        Screen,
        main_screen::{STATS_DATE_FORMAT, total_title},
    },
    theme::Theme,
};

pub fn open_levelstat_screen(state: &mut State) {
    state.active_levelstat_idx = 0;
    state.active_screen = Screen::Levelstat;
}

/// A date header, greyed out if no level was completed, over the session's lines
/// as the port wrote them, indented.
pub fn levelstat_lines<'a>(
    theme: &'a Theme,
    session: &'a LevelstatSession,
) -> impl Iterator<Item = Line<'a>> {
    let started_at = session.started_at.format(STATS_DATE_FORMAT);
    let header_style = match session.lines.is_empty() {
        true => theme.placeholder,
        false => theme.stat_secondary,
    };
    let header = Line::from(started_at.to_string().set_style(header_style));
    let lines =
        (session.lines.iter()).map(|l| Line::from(format!("  {l}").set_style(theme.stat_primary)));
    std::iter::once(header).chain(lines)
}

/// All sessions of the active profile, latest first.
pub fn render_levelstat_screen(state: &State, frame: &mut Frame) {
    let sessions = &state.profiles[state.active_profile_idx].levelstats;
    let hints: &[&[(&str, &str)]] = match state.pending_confirmation {
        Some(_) => &[],
        None if sessions.is_empty() => &[&[("Esc, Q", "Back")]],
        None => &[
            &[("Up/Down, J/K, Tab", "Navigate")],
            &[("X", "Delete")],
            &[("Esc, Q", "Back")],
        ],
    };
    let [main_area, hints_area] = split_off_hints(frame.area(), hints);
    match state.pending_confirmation {
        Some(confirmation) => render_confirmation(frame, hints_area, &state.theme, confirmation),
        None => render_hints(frame, hints_area, &state.theme, hints),
    }

    if sessions.is_empty() {
        let block = Block::bordered()
            .border_style(state.theme.block_border)
            .padding(Padding::uniform(1))
            .title(" Levelstat ".set_style(state.theme.block_header));
        let inner_area = block.inner(main_area);
        frame.render_widget(block, main_area);
        frame.render_widget(
            "No levels completed yet".set_style(state.theme.placeholder),
            inner_area,
        );
        return;
    }
    let items: Vec<Item> = (sessions.iter().enumerate())
        .flat_map(|(idx, session)| {
            let gap = (idx > 0).then(|| (UNSELECTABLE, Line::default()));
            let lines = (levelstat_lines(&state.theme, session).enumerate())
                .map(move |(row, line)| (if row == 0 { idx } else { UNSELECTABLE }, line));
            gap.into_iter().chain(lines)
        })
        .collect();
    render_sectioned_list(
        frame,
        main_area,
        &state.theme,
        vec![("Levelstat", items)],
        state.active_levelstat_idx,
    );
    let top_border = Rect {
        width: main_area.width.saturating_sub(1), // keeps the corner
        height: main_area.height.min(1),
        ..main_area
    };
    frame.render_widget(total_title(&state.theme, sessions.len()), top_border);
}

pub fn handle_levelstat_screen_event(event: &Event, state: &mut State) {
    let Event::Key(k) = event else { return };
    if k.kind != KeyEventKind::Press {
        return;
    }
    let sessions = &mut state.profiles[state.active_profile_idx].levelstats;
    let count = sessions.len();
    if let Some(confirmation) = state.pending_confirmation.take() {
        if confirmation == Confirmation::Delete
            && k.code == KeyCode::Char('x')
            && state.active_levelstat_idx < count
        {
            sessions.remove(state.active_levelstat_idx);
            state.active_levelstat_idx =
                (state.active_levelstat_idx).min(sessions.len().saturating_sub(1));
        }
        return;
    }
    match k.code {
        KeyCode::Esc | KeyCode::Char('q') => state.active_screen = Screen::Main,
        KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab /* Shift+Tab */ => {
            state.active_levelstat_idx = wrap_index_offset(state.active_levelstat_idx, -1, count);
        }
        KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
            state.active_levelstat_idx = wrap_index_offset(state.active_levelstat_idx, 1, count);
        }
        KeyCode::Char('x') if count > 0 => {
            state.pending_confirmation = Some(Confirmation::Delete);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Profile;
    use chrono::{Local, TimeDelta};
    use crossterm::event::KeyEvent;
    use ratatui::{Terminal, backend::TestBackend};

    fn press(state: &mut State, code: KeyCode) {
        handle_levelstat_screen_event(&Event::Key(KeyEvent::from(code)), state);
    }

    fn rendered(state: &State) -> String {
        let mut terminal = Terminal::new(TestBackend::new(60, 14)).unwrap();
        terminal
            .draw(|frame| render_levelstat_screen(state, frame))
            .unwrap();
        terminal.backend().to_string()
    }

    #[test]
    fn navigates_and_deletes() {
        let mut state = State::default();
        let session = |i: i64| LevelstatSession {
            started_at: Local::now() - TimeDelta::days(i),
            lines: vec![format!("MAP0{i}"); i as usize],
        };
        state.profiles = vec![Profile {
            levelstats: vec![session(0), session(1), session(2)],
            ..Default::default()
        }];
        open_levelstat_screen(&mut state);
        let screen = rendered(&state);
        assert!(screen.contains("Levelstat") && screen.contains(" 3 total ┐"));

        press(&mut state, KeyCode::Up);
        assert_eq!(state.active_levelstat_idx, 2);
        press(&mut state, KeyCode::Char('x'));
        press(&mut state, KeyCode::Esc);
        assert_eq!(state.profiles[0].levelstats.len(), 3);

        press(&mut state, KeyCode::Char('x'));
        press(&mut state, KeyCode::Char('x'));
        assert_eq!(state.active_levelstat_idx, 1);
        assert!(!rendered(&state).contains("MAP02"));

        for _ in 0..4 {
            press(&mut state, KeyCode::Char('x'));
        }
        assert!(rendered(&state).contains("No levels completed yet"));
        press(&mut state, KeyCode::Down);
        press(&mut state, KeyCode::Char('x'));
        assert!(state.pending_confirmation.is_none());
    }
}
