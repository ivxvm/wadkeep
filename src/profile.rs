use chrono::prelude::*;
use crustywad::Wad;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{path::Path, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum WrapperMode {
    Env,
    Bin,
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
    /// Persisted so the list can show it before `invalidate` scans the files,
    /// which only happens once a profile is selected. Otherwise every profile's WADs
    /// would need scanning on startup.
    pub computed_title: String,
    pub sourceport: Option<String>,
    pub iwad: Option<String>,
    pub files: Vec<String>,
    /// Confirmed to run without any files; cleared once files are added.
    pub is_vanilla: bool,
    pub created_at: DateTime<Local>,
    pub last_played: Option<DateTime<Local>>,
    pub total_playtime: Duration,
    pub last_session_playtime: Duration,
    pub mangohud_mode: Option<WrapperMode>,
    pub primerun_mode: Option<WrapperMode>,
    pub umu_protonpath: Option<String>,
    pub extra_args: Option<String>,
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
        if !self.files.is_empty() {
            self.is_vanilla = false;
        }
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

/// Splits shell-style, falling back to whitespace splitting on unbalanced quotes.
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

fn file_stem(path: &str) -> &str {
    Path::new(path)
        .file_stem()
        .and_then(|f| f.to_str())
        .unwrap_or(path)
}

/// Falls back to the file stem for unrecognized IWADs.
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
