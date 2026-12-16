use crossterm::event::{Event, KeyCode, KeyEventKind};
use ratatui::{
    Frame,
    layout::Rect,
    style::Styled,
    text::Line,
    widgets::{Block, Padding, Widget},
};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use crate::{
    State,
    helpers::{natural_cmp, wrap_index_offset},
    hints::{render_hints, split_off_hints},
    screens::Screen,
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProtonSource {
    Umu, // declared first so UMU runners sort above Steam ones
    Steam,
}

impl ProtonSource {
    fn label(self) -> &'static str {
        match self {
            ProtonSource::Umu => "UMU",
            ProtonSource::Steam => "Steam",
        }
    }
}

pub struct ProtonRunner {
    pub path: PathBuf,
    pub source: ProtonSource,
}

impl ProtonRunner {
    pub fn name(&self) -> &str {
        // file_name, not file_stem: "Proton 10.0" has no extension
        self.path
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or_default()
    }

    /// Aliases whose contents change with updates rather than a pinned version
    pub fn is_special(&self) -> bool {
        let name = self.name().to_lowercase();
        ["latest", "experimental", "hotfix"]
            .iter()
            .any(|w| name.contains(w))
    }
}

enum Row<'a> {
    Blank,
    Divider(&'a str),
    Item(usize, Line<'a>), // index into proton_runners; == len for "None"
}

pub fn render_proton_picker_screen(state: &State, frame: &mut Frame) {
    let hints: &[&[(&str, &str)]] = &[
        &[("Up/Down, J/K, Tab", "Navigate")],
        &[("Enter", "Select")],
        &[("Esc, Q", "Back")],
    ];
    let [main_area, hints_area] = split_off_hints(frame.area(), hints);
    render_hints(frame, hints_area, &state.theme, hints);
    let theme = &state.theme;

    let runner_line = |r: &ProtonRunner| {
        let uses = state
            .profiles
            .iter()
            .filter(|p| {
                p.umu_protonpath
                    .as_deref()
                    .is_some_and(|pp| r.path == Path::new(pp))
            })
            .count();
        let name_style = if r.is_special() {
            theme.proton_special
        } else if uses > 0 {
            theme.proton_used
        } else {
            theme.proton_unused
        };
        let mut line = Line::from(r.name().to_string().set_style(name_style));
        if uses > 0 {
            let suffix = if uses == 1 { "use" } else { "uses" };
            line.push_span(format!(" ({uses} {suffix})").set_style(theme.proton_annotation));
        }
        line
    };

    // Runners are sorted by source, so each section is a contiguous run
    let mut sections: Vec<(&str, Vec<Row>)> = Vec::new();
    for (i, r) in state.proton_runners.iter().enumerate() {
        let label = r.source.label();
        if sections.last().is_none_or(|(l, _)| *l != label) {
            sections.push((label, Vec::new()));
        }
        sections
            .last_mut()
            .unwrap()
            .1
            .push(Row::Item(i, runner_line(r)));
    }
    sections.push((
        "Other",
        vec![Row::Item(
            state.proton_runners.len(),
            Line::from("None".set_style(theme.wrapper_off)),
        )],
    ));

    let title = sections[0].0;
    let mut rows = Vec::new();
    for (i, (label, items)) in sections.into_iter().enumerate() {
        if i > 0 {
            rows.push(Row::Blank);
            rows.push(Row::Divider(label));
        }
        rows.push(Row::Blank);
        rows.extend(items);
    }
    rows.push(Row::Blank);

    let block = Block::bordered()
        .border_style(theme.block_border)
        .padding(Padding::horizontal(1))
        .title(format!(" {title} ").set_style(theme.block_header));
    let inner = block.inner(main_area);
    frame.render_widget(block, main_area);

    let selected_row = rows
        .iter()
        .position(|r| matches!(r, Row::Item(i, _) if *i == state.active_proton_idx))
        .unwrap_or(0);
    let height = inner.height as usize;
    // keep the row below the selection visible too, so the trailing padding shows at the end
    let offset = (selected_row + 2)
        .saturating_sub(height)
        .min(rows.len().saturating_sub(height));
    let buf = frame.buffer_mut();
    for (y, row) in (inner.y..inner.bottom()).zip(rows.iter().skip(offset)) {
        match row {
            Row::Blank => {}
            Row::Divider(label) => {
                let width = main_area.width as usize;
                let text = format!(" {label} ");
                let fill = width.saturating_sub(text.chars().count() + 2);
                let line = Line::from(vec![
                    "├".set_style(theme.block_border),
                    text.set_style(theme.block_header),
                    format!("{}┤", "─".repeat(fill)).set_style(theme.block_border),
                ]);
                line.render(Rect::new(main_area.x, y, main_area.width, 1), buf);
            }
            Row::Item(i, line) => {
                let area = Rect::new(inner.x, y, inner.width, 1);
                let selected = *i == state.active_proton_idx;
                let mut line = line.clone();
                line.spans
                    .insert(0, if selected { "> " } else { "  " }.into());
                line.render(area, buf);
                if selected {
                    buf.set_style(area, theme.profile_primary);
                }
            }
        }
    }
}

pub fn handle_proton_picker_event(event: &Event, mut state: &mut State) {
    match event {
        Event::Key(k) if k.kind == KeyEventKind::Press => match k.code {
            KeyCode::Char('q') | KeyCode::Esc => {
                state.active_screen = Screen::Main;
            }
            KeyCode::Enter => {
                if state.active_proton_idx == state.proton_runners.len() {
                    state.profiles[state.active_profile_idx].umu_protonpath = None;
                } else {
                    state.profiles[state.active_profile_idx].umu_protonpath = Some(
                        state.proton_runners[state.active_proton_idx]
                            .path
                            .to_str()
                            .unwrap_or_default()
                            .to_string(),
                    );
                }
                state.active_screen = Screen::Main;
            }
            KeyCode::Up | KeyCode::Char('k') | KeyCode::BackTab => {
                handle_proton_picker_nav(&mut state, -1)
            }
            KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
                handle_proton_picker_nav(&mut state, 1)
            }
            _ => {}
        },
        _ => {}
    }
}

fn handle_proton_picker_nav(state: &mut State, offset: i32) {
    state.active_proton_idx = wrap_index_offset(
        state.active_proton_idx,
        offset,
        state.proton_runners.len() + 1,
    );
}

const UMU_LATEST: &str = "UMU-Latest";

pub fn find_installed_proton_runners() -> Vec<ProtonRunner> {
    let home = dirs::home_dir().unwrap_or_default();
    let data_dir = dirs::data_dir().unwrap_or_else(|| home.join(".local/share"));
    let flatpak_steam = home.join(".var/app/com.valvesoftware.Steam/data/Steam");
    let compat_tool_dirs = [
        data_dir.join("umu/compatibilitytools"),
        data_dir.join("Steam/compatibilitytools.d"),
        home.join(".steam/steam/compatibilitytools.d"),
        flatpak_steam.join("compatibilitytools.d"),
    ];
    let common_dirs = [
        home.join(".steam/steam/steamapps/common"),
        flatpak_steam.join("steamapps/common"),
    ];
    let candidates = compat_tool_dirs
        .iter()
        .flat_map(|dir| list_subdirs(dir))
        .chain(common_dirs.iter().flat_map(|dir| {
            list_subdirs(dir).filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().contains("Proton"))
            })
        }));
    let mut seen = HashSet::new();
    let mut runners: Vec<ProtonRunner> = candidates
        // skips non-proton compat tools such as umu-host
        .filter(|path| path.join("proton").is_file())
        // ~/.steam/steam is usually a symlink to ~/.local/share/Steam
        .filter(|path| seen.insert(fs::canonicalize(path).unwrap_or_else(|_| path.clone())))
        .map(|path| {
            let is_umu = path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().to_lowercase().contains("umu"));
            let source = if is_umu {
                ProtonSource::Umu
            } else {
                ProtonSource::Steam
            };
            ProtonRunner { path, source }
        })
        .collect();
    // PROTONPATH=UMU-Latest makes umu-run download/update it on launch; the installed
    // folder is only umu's cache of it, so offer the keyword instead of a frozen path
    runners.retain(|r| r.name() != UMU_LATEST);
    runners.push(ProtonRunner {
        path: PathBuf::from(UMU_LATEST),
        source: ProtonSource::Umu,
    });
    runners.sort_by(|a, b| {
        a.source
            .cmp(&b.source)
            .then_with(|| natural_cmp(b.name(), a.name()))
    });
    runners
}

fn list_subdirs(dir: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
}
