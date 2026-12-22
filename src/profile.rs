use chrono::prelude::*;
use crustywad::Wad;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use uuid::Uuid;

use crate::{
    demos::{Demo, RECORD_NAME},
    levelstat::{LevelstatSession, levelstat_map},
    sourceport::Sourceport,
    warp::{WarpOptions, is_map_lump, read_wad_maps, wad_maps, warp_args},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum WrapperMode {
    Env,
    Bin,
}

impl WrapperMode {
    /// Includes `None` (wrapper disabled), as profiles store `Option<WrapperMode>`.
    pub const ALL: [Option<Self>; 3] = [None, Some(Self::Env), Some(Self::Bin)];
}

impl ToString for WrapperMode {
    fn to_string(&self) -> String {
        match self {
            WrapperMode::Env => "Env".to_string(),
            WrapperMode::Bin => "Bin".to_string(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct WarpTo<'a> {
    /// One of the names `Profile::warp_maps` gives
    pub map: &'a str,
    pub skill: u8,
}

/// What a run of the profile does besides playing it.
#[derive(Clone, Copy)]
pub enum Launch<'a> {
    /// Recording a demo too if `record` and the port supports it, starting on `warp` if given
    Play {
        record: bool,
        warp: Option<WarpTo<'a>>,
    },
    Playback {
        demo: &'a str,
    },
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Names the profile's work dir
    pub id: Uuid,
    pub title: Option<String>,
    /// Persisted so the list can show titles without scanning every profile's WADs on startup.
    pub computed_title: String,
    /// Map lump names of the primary WAD, else the IWAD; persisted for the same reason.
    /// Empty if unknown, e.g. with a pk3, whose maps aren't read.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub maps: Vec<String>,
    pub sourceport: Option<Sourceport>,
    pub iwad: Option<String>,
    pub files: Vec<String>,
    pub created_at: DateTime<Local>,
    pub last_played: Option<DateTime<Local>>,
    pub total_playtime: Duration,
    pub last_session_playtime: Duration,
    pub mangohud_mode: Option<WrapperMode>,
    pub primerun_mode: Option<WrapperMode>,
    pub umu_protonpath: Option<String>,
    pub extra_args: Option<String>,
    /// Record a demo each time the profile is played
    pub recording: bool,
    pub warp: WarpOptions,
    /// Latest first
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub levelstats: Vec<LevelstatSession>,
    /// Recorded by wadkeep, oldest first
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub personal_demos: Vec<Demo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub external_demos: Vec<String>,
    #[serde(skip)]
    pub primary_file: Option<String>,
    #[serde(skip)]
    pub primary_wad: Option<Wad>,
    #[serde(skip)]
    pub is_initialized: bool,
}

impl Profile {
    pub fn invalidate(&mut self) {
        let (file, wad) = find_primary_game_file(&self.files);
        self.computed_title = if let Some(file) = &file {
            file_stem(file).to_string()
        } else if self.files.is_empty() {
            match &self.iwad {
                Some(iwad) => format!("Vanilla {}", iwad_game_name(iwad)),
                None => "New profile".to_string(),
            }
        } else {
            // Mods without maps: name them after the base game they modify
            self.iwad
                .as_deref()
                .map(iwad_game_name)
                .into_iter()
                .chain(self.files.iter().map(|f| file_stem(f).to_string()))
                .collect::<Vec<_>>()
                .join(" + ")
        };
        self.primary_file = file.clone();
        self.primary_wad = wad;
        self.maps = match (&self.primary_file, &self.primary_wad) {
            (Some(_), None) => Vec::new(),
            _ => self.warp_maps().1,
        };
        self.is_initialized = true;
    }

    /// The port's cwd.
    pub fn work_dir(&self, profiles_dir: &Path) -> PathBuf {
        profiles_dir.join(self.id.to_string())
    }

    pub fn build_cmd(
        &self,
        profiles_dir: &Path,
        include_extra: bool,
        launch: Launch,
    ) -> Option<Command> {
        let sourceport = self.sourceport.as_ref()?;
        let iwad = self.iwad.as_ref()?;
        let mut argv: Vec<String> = Vec::new();
        if self.mangohud_mode == Some(WrapperMode::Bin) {
            argv.push("mangohud".into());
        }
        if self.primerun_mode == Some(WrapperMode::Bin) {
            argv.push("prime-run".into());
        }
        if self.launch_protonpath().is_some() {
            argv.push("umu-run".into());
        }
        let playback_demo = match launch {
            Launch::Playback { demo } => Some(demo),
            Launch::Play { .. } => None,
        };
        // A flatpak gets access to the demo's folder along with the game files'
        let game_files = (std::iter::once(iwad).chain(&self.files))
            .map(String::as_str)
            .chain(playback_demo);
        let work_dir = self.work_dir(profiles_dir);
        argv.extend(sourceport.argv(&work_dir, game_files));
        argv.push("-iwad".into());
        argv.push(iwad.clone());
        let (patches, pwads): (Vec<&str>, Vec<&str>) = self
            .files
            .iter()
            .map(String::as_str)
            .partition(|f| is_dehacked_patch(f));
        if !pwads.is_empty() {
            argv.push("-file".into());
            argv.extend(pwads.into_iter().map(String::from));
        }
        if !patches.is_empty() {
            argv.push("-deh".into());
            argv.extend(patches.into_iter().map(String::from));
        }
        let extra_args = self.extra_args_list();
        let has_extra_arg = |arg: &str| extra_args.iter().any(|a| a == arg);
        match launch {
            Launch::Play { record, warp } => {
                if let Some(WarpTo { map, skill }) = warp {
                    argv.extend(warp_args(map, skill));
                }
                if sourceport.supports_levelstat() && !has_extra_arg("-levelstat") {
                    argv.push("-levelstat".into());
                }
                if record && sourceport.supports_demos() && !has_extra_arg("-record") {
                    argv.extend(["-record".into(), RECORD_NAME.into()]);
                }
            }
            Launch::Playback { demo } => argv.extend(["-playdemo".into(), demo.into()]),
        }
        let mut cmd = Command::new(&argv[0]);
        cmd.current_dir(work_dir);
        cmd.args(&argv[1..]);
        if include_extra {
            cmd.args(extra_args);
        }
        self.set_proton_env(&mut cmd);
        if self.mangohud_mode == Some(WrapperMode::Env) {
            cmd.env("MANGOHUD", "1");
        }
        if self.primerun_mode == Some(WrapperMode::Env) {
            cmd.env("__NV_PRIME_RENDER_OFFLOAD", "1")
                .env("__GLX_VENDOR_LIBRARY_NAME", "nvidia")
                .env("__VK_LAYER_NV_optimus", "NVIDIA_only");
        }
        Some(cmd)
    }

    /// Runs the port's setup tool, if it has one, in the same cwd and Proton prefix as the game,
    /// so that ports keeping their config there pick up what it saves.
    pub fn build_setup_cmd(&self, profiles_dir: &Path) -> Option<Command> {
        let setup = self.sourceport.as_ref()?.setup()?;
        let work_dir = self.work_dir(profiles_dir);
        let mut argv: Vec<String> = Vec::new();
        if self.launch_protonpath().is_some() {
            argv.push("umu-run".into());
        }
        argv.extend(setup.argv(&work_dir, []));
        let mut cmd = Command::new(&argv[0]);
        cmd.current_dir(work_dir);
        cmd.args(&argv[1..]);
        self.set_proton_env(&mut cmd);
        Some(cmd)
    }

    pub fn has_setup(&self) -> bool {
        (self.sourceport.as_ref()).is_some_and(|sp| sp.setup().is_some())
    }

    fn set_proton_env(&self, cmd: &mut Command) {
        if let Some(protonpath) = self.launch_protonpath() {
            cmd.env("PROTONPATH", protonpath);
            // umu defaults (5s timeout, 3 retries per request) stall launch for a long time when offline
            cmd.env("UMU_HTTP_TIMEOUT", "2");
            cmd.env("UMU_HTTP_RETRIES", "1");
        }
    }

    /// Proton is never used for a flatpak, which umu-run can't start.
    fn launch_protonpath(&self) -> Option<&str> {
        match self.sourceport {
            Some(Sourceport::Flatpak { .. }) => None,
            _ => self.umu_protonpath.as_deref(),
        }
    }

    pub fn ignores_protonpath(&self) -> bool {
        self.umu_protonpath.is_some() && self.launch_protonpath().is_none()
    }

    /// The port and how it's run: "nugget", "umu-nugget" or "flatpak-nugget".
    pub fn short_sourceport_name(&self) -> Option<String> {
        let sourceport = self.sourceport.as_ref()?;
        let prefix = match sourceport {
            Sourceport::Flatpak { .. } => "flatpak-",
            Sourceport::Executable(_) if self.launch_protonpath().is_some() => "umu-",
            Sourceport::Executable(_) => "",
        };
        Some(format!("{prefix}{}", sourceport.short_name()))
    }

    pub fn supports_levelstat(&self) -> bool {
        (self.sourceport.as_ref()).is_some_and(Sourceport::supports_levelstat)
    }

    pub fn supports_demos(&self) -> bool {
        (self.sourceport.as_ref()).is_some_and(Sourceport::supports_demos)
    }

    /// Whether `demo` was recorded in one of the levelstat `sessions`.
    pub fn is_levelstat_demo(&self, sessions: Range<usize>, demo: &Demo) -> bool {
        (self.levelstats.get(sessions).unwrap_or_default())
            .iter()
            .any(|s| s.started_at == demo.recorded_at)
    }

    /// Completed and total levels, `None` if either can't be known.
    pub fn level_progress(&self) -> Option<(usize, usize)> {
        if self.maps.is_empty() || (!self.supports_levelstat() && self.levelstats.is_empty()) {
            return None;
        }
        let completed: HashSet<&str> = (self.levelstats.iter())
            .flat_map(|s| &s.lines)
            .filter_map(|l| levelstat_map(l))
            .collect();
        // Sessions may be from before the profile's files were changed
        let completed_count = (self.maps.iter())
            .filter(|m| completed.contains(m.as_str()))
            .count();
        Some((completed_count, self.maps.len()))
    }

    /// Maps to warp to and the file they were read from: the primary WAD, else the IWAD.
    /// A pk3's maps aren't read.
    pub fn warp_maps(&self) -> (Option<&str>, Vec<String>) {
        match (&self.primary_file, &self.primary_wad) {
            (Some(file), Some(wad)) => (Some(file), wad_maps(wad)),
            _ => match &self.iwad {
                Some(iwad) => (Some(iwad), read_wad_maps(iwad)),
                None => (None, Vec::new()),
            },
        }
    }

    pub fn display_title(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.computed_title)
    }

    /// Empty or computed-equal input clears the custom title.
    pub fn set_title(&mut self, input: &str) {
        let input = input.trim();
        self.title = (!input.is_empty() && input != self.computed_title).then(|| input.to_string());
    }

    pub fn extra_args_list(&self) -> Vec<String> {
        self.extra_args
            .as_deref()
            .map(split_args)
            .unwrap_or_default()
    }

    pub fn set_extra_args(&mut self, input: &str) {
        let input = match shlex::split(input) {
            Some(_) => input.to_string(),
            // Close an unbalanced quote rather than falling back to whitespace splitting
            None => format!("{input}\""),
        };
        let args = split_args(&input);
        self.extra_args = (!args.is_empty()).then(|| {
            args.iter()
                .map(|a| format!("{:?}", a))
                .collect::<Vec<_>>()
                .join(" ")
        });
    }
}

fn split_args(input: &str) -> Vec<String> {
    shlex::split(input).unwrap_or_else(|| input.split_whitespace().map(String::from).collect())
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum ProfileSorting {
    #[default]
    Recency,
    Playtime,
    Manual,
}

impl ProfileSorting {
    pub const ALL: [Self; 3] = [Self::Recency, Self::Playtime, Self::Manual];
}

fn file_stem(path: &str) -> &str {
    Path::new(path)
        .file_stem()
        .and_then(|f| f.to_str())
        .unwrap_or(path)
}

fn iwad_game_name(iwad: &str) -> String {
    let stem = file_stem(iwad);
    match stem.to_ascii_lowercase().as_str() {
        "doom" | "doomu" => "Doom",
        "doom1" => "Doom Shareware",
        "doom2" => "Doom 2",
        "tnt" => "TNT: Evilution",
        "plutonia" => "Plutonia",
        "heretic" => "Heretic",
        "heretic1" => "Heretic Shareware",
        "hexen" => "Hexen",
        "strife1" => "Strife",
        "chex" => "Chex Quest",
        "freedoom1" => "Freedoom Phase 1",
        "freedoom2" => "Freedoom Phase 2",
        "freedm" => "FreeDM",
        "hacx" => "Hacx",
        _ => stem,
    }
    .to_string()
}

fn find_primary_game_file(paths: &[String]) -> (Option<String>, Option<Wad>) {
    for path in paths {
        let p = Path::new(&path);
        if let (Some(ext), Some(name)) = (p.extension(), p.file_stem()) {
            if ext == "wad" {
                if let Ok(wad) = Wad::from_path_mapped(p)
                    && wad.lumps().iter().any(|l| is_map_lump(l.name()))
                {
                    return (Some(path.clone()), Some(wad));
                }
            } else if ext == "pk3" && name != "brightmaps" && name != "lights" {
                return (Some(path.clone()), None);
            }
        }
    }
    (None, None)
}

/// DeHackEd (.deh, .bex) and Heretic HHE (.hhe) patches load via `-deh`;
/// ports treat everything passed to `-file` as a PWAD.
fn is_dehacked_patch(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["deh", "bex", "hhe"].contains(&e.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_progress() {
        let session = |lines: &[&str]| LevelstatSession {
            started_at: Local::now(),
            lines: lines.iter().map(|l| l.to_string()).collect(),
        };
        let mut profile = Profile {
            maps: ["MAP01", "MAP02", "MAP03"].map(String::from).into(),
            ..Default::default()
        };
        assert_eq!(profile.level_progress(), None);
        profile.sourceport = Some(Sourceport::Executable("/usr/bin/dsda-doom".into()));
        assert_eq!(profile.level_progress(), Some((0, 3)));
        profile.levelstats = vec![
            session(&["MAP01 - 0:07.29 (0:07)", "MAP02 - 0:09.00 (0:16)"]),
            session(&[]),
            session(&["MAP01 - 0:08.63 (0:08)", "MAP30 - 0:08.63 (0:16)"]),
        ];
        assert_eq!(profile.level_progress(), Some((2, 3)));
        profile.maps.clear();
        assert_eq!(profile.level_progress(), None);
    }

    #[test]
    fn short_sourceport_names() {
        let mut profile = Profile::default();
        assert_eq!(profile.short_sourceport_name(), None);
        profile.sourceport = Some(Sourceport::Executable("/games/nugget-doom.exe".into()));
        assert_eq!(profile.short_sourceport_name().unwrap(), "nugget");
        profile.umu_protonpath = Some("UMU-Latest".into());
        assert_eq!(profile.short_sourceport_name().unwrap(), "umu-nugget");
        // umu-run isn't used for a flatpak
        profile.sourceport = Some(Sourceport::Flatpak {
            flatpak: "org.zdoom.UZDoom".into(),
            name: None,
            command: None,
        });
        assert_eq!(profile.short_sourceport_name().unwrap(), "flatpak-uzdoom");
    }
}
