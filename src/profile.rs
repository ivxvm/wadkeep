use chrono::prelude::*;
use crustywad::Wad;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use crate::{levelstat::LevelstatSession, sourceport::Sourceport};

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

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub title: Option<String>,
    /// Persisted so the list can show titles without scanning every profile's WADs on startup.
    pub computed_title: String,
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
    /// Oldest first
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub levelstats: Vec<LevelstatSession>,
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
        self.is_initialized = true;
    }

    /// The port's cwd, named after `created_at`, which identifies the profile.
    pub fn work_dir(&self, profiles_dir: &Path) -> PathBuf {
        profiles_dir.join(self.created_at.format("%Y-%m-%d_%H-%M-%S_%3f").to_string())
    }

    pub fn build_cmd(&self, profiles_dir: &Path, include_extra: bool) -> Option<Command> {
        let sourceport = self.sourceport.as_ref()?;
        let iwad = self.iwad.as_ref()?;
        let mut argv: Vec<String> = Vec::new();
        if self.mangohud_mode == Some(WrapperMode::Bin) {
            argv.push("mangohud".into());
        }
        if self.primerun_mode == Some(WrapperMode::Bin) {
            argv.push("prime-run".into());
        }
        if self.umu_protonpath.is_some() {
            argv.push("umu-run".into());
        }
        let game_files = std::iter::once(iwad).chain(&self.files).map(String::as_str);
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
        if sourceport.supports_levelstat()
            && !self.extra_args_list().iter().any(|a| a == "-levelstat")
        {
            argv.push("-levelstat".into());
        }
        let mut cmd = Command::new(&argv[0]);
        cmd.current_dir(work_dir);
        cmd.args(&argv[1..]);
        if include_extra {
            cmd.args(self.extra_args_list());
        }
        if let Some(protonpath) = &self.umu_protonpath {
            cmd.env("PROTONPATH", protonpath);
            // umu defaults (5s timeout, 3 retries per request) stall launch for a long time when offline
            cmd.env("UMU_HTTP_TIMEOUT", "2");
            cmd.env("UMU_HTTP_RETRIES", "1");
        }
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

    /// Has saved levelstat sessions and a port that still writes them.
    pub fn has_levelstat(&self) -> bool {
        !self.levelstats.is_empty()
            && self
                .sourceport
                .as_ref()
                .is_some_and(Sourceport::supports_levelstat)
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
    let re = Regex::new(r"^(MAP\d\d|E\dM\d)$").unwrap();
    for path in paths {
        let p = Path::new(&path);
        if let (Some(ext), Some(name)) = (p.extension(), p.file_stem()) {
            if ext == "wad" {
                if let Ok(wad) = Wad::from_path_mapped(p)
                    && wad.lumps().iter().any(|l| re.is_match(l.name()))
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
