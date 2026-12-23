use crossterm::event::{Event, KeyCode, KeyEventKind};
use ratatui::{Frame, style::Styled, text::Line};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use crate::{
    State,
    components::hints::{render_hints, split_off_hints},
    components::sectioned_list::{Item, render_sectioned_list, uses_annotation},
    helpers::{natural_cmp, wrap_index_offset},
    screens::Screen,
};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProtonSource {
    Umu, // declared first so UMU runners sort above Steam ones
    Steam,
}

impl ProtonSource {
    pub fn label(self) -> &'static str {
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

/// Goes back to the current screen when closed.
pub fn open_proton_picker(state: &mut State) {
    let Some(profile) = state.profiles.get(state.active_profile_idx) else {
        return;
    };
    state.proton_runners = find_installed_proton_runners();
    let protonpath = profile.umu_protonpath.as_deref().map(Path::new);
    state.active_proton_idx = (state.proton_runners.iter())
        .position(|r| Some(r.path.as_path()) == protonpath)
        .unwrap_or(0);
    state.proton_picker_back_screen = state.active_screen;
    state.active_screen = Screen::ProtonPicker;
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
        if let Some(annotation) = uses_annotation(uses) {
            line.push_span(annotation.set_style(theme.proton_annotation));
        }
        line
    };

    // Runners are sorted by source, so each section is a contiguous run
    let mut sections: Vec<(&str, Vec<Item>)> = Vec::new();
    for (i, r) in state.proton_runners.iter().enumerate() {
        let label = r.source.label();
        if sections.last().is_none_or(|(l, _)| *l != label) {
            sections.push((label, Vec::new()));
        }
        sections.last_mut().unwrap().1.push((i, runner_line(r)));
    }
    sections.push((
        "Other",
        vec![(
            state.proton_runners.len(), // "None"
            Line::from("None".set_style(theme.wrapper_off)),
        )],
    ));

    render_sectioned_list(frame, main_area, theme, sections, state.active_proton_idx);
}

pub fn handle_proton_picker_event(event: &Event, mut state: &mut State) {
    match event {
        Event::Key(k) if k.kind == KeyEventKind::Press => match k.code {
            KeyCode::Char('q') | KeyCode::Esc => {
                state.active_screen = state.proton_picker_back_screen;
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
                state.active_screen = state.proton_picker_back_screen;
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
