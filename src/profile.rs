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

use crate::{
    State,
    complevel::{
        Complevel, complevel_arg, complevel_from_arg, has_fixed_complevel, read_wad_complevel,
    },
    demos::{Demo, RECORD_NAME},
    levelstat::{LevelstatSession, levelstat_map},
    maptexts::is_wad,
    sourceport::{Longtics, Sourceport},
    warp::{DEFAULT_SKILL, WarpOptions, is_map_lump, read_wad_maps, wad_maps, warp_args},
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

/// Options a warp has its own set of. Methods that take `is_warp` use the set it selects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayOptions {
    pub complevel: Option<Complevel>,
    pub skill: Option<u8>,
    pub longtics: Option<bool>,
}

/// What a run of the profile does besides playing it.
#[derive(Clone, Copy)]
pub enum Launch<'a> {
    /// Recording a demo too if `record` and the port supports it, starting on `warp` if given
    Play {
        record: bool,
        /// One of the names `Profile::warp_maps` gives
        warp: Option<&'a str>,
    },
    Playback {
        demo: &'a str,
    },
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Names the work dir in configs from version 1.2.0 and older, until it's renamed after the title
    #[serde(rename = "id", skip_serializing_if = "Option::is_none")]
    pub legacy_id: Option<String>,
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
    /// `None` leaves it to the port, or to `wad_complevel` when recording
    pub complevel: Option<Complevel>,
    /// `None` leaves it to the port, or is `DEFAULT_SKILL` when recording needs one
    pub skill: Option<u8>,
    /// Turning precision: `true` is long tics, `false` is short ones, also when not recording.
    /// `None` records with long ones if that doesn't change the demo format.
    pub longtics: Option<bool>,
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
    /// The one the WADs declare to be made for
    #[serde(skip)]
    pub wad_complevel: Option<Complevel>,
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
        self.wad_complevel =
            read_wad_complevel(self.iwad.iter().chain(&self.files).map(String::as_str));
        self.is_initialized = true;
    }

    /// The port's cwd.
    pub fn work_dir(&self, profiles_dir: &Path) -> PathBuf {
        match &self.legacy_id {
            Some(id) => profiles_dir.join(id),
            None => profiles_dir.join(work_dir_name(self.display_title())),
        }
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
                let records = record && sourceport.supports_demos();
                if let Some(complevel) = self.launch_complevel(record, warp.is_some())
                    && extra_complevel(&extra_args).is_none()
                {
                    argv.extend(["-complevel".into(), complevel_arg(complevel, iwad).into()]);
                }
                if let Some(map) = warp {
                    argv.extend(warp_args(map));
                }
                if let Some(skill) = self.launch_skill(record, warp.is_some())
                    && extra_skill(&extra_args).is_none()
                {
                    argv.extend(["-skill".into(), skill.to_string()]);
                }
                if sourceport.supports_levelstat() && !has_extra_arg("-levelstat") {
                    argv.push("-levelstat".into());
                }
                if let Some(arg) = self.tics_arg(records, warp.is_some())
                    && extra_tics(&extra_args).is_none()
                {
                    argv.push(arg.into());
                }
                if records && !has_extra_arg("-record") {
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

    fn recording_needs_complevel_and_skill(&self) -> bool {
        (self.sourceport.as_ref()).is_some_and(Sourceport::records_only_with_complevel_and_skill)
    }

    pub fn play_options(&self, is_warp: bool) -> PlayOptions {
        match is_warp {
            true => PlayOptions {
                complevel: self.warp.complevel,
                skill: self.warp.skill,
                longtics: self.warp.longtics,
            },
            false => PlayOptions {
                complevel: self.complevel,
                skill: self.skill,
                longtics: self.longtics,
            },
        }
    }

    pub fn set_play_options(&mut self, is_warp: bool, options: PlayOptions) {
        let PlayOptions {
            complevel,
            skill,
            longtics,
        } = options;
        match is_warp {
            true => {
                self.warp.complevel = complevel;
                self.warp.skill = skill;
                self.warp.longtics = longtics;
            }
            false => {
                self.complevel = complevel;
                self.skill = skill;
                self.longtics = longtics;
            }
        }
    }

    /// The complevel to launch with, `None` if it's left to the port. Extra args may override it.
    pub fn launch_complevel(&self, record: bool, is_warp: bool) -> Option<Complevel> {
        if !self.supports_complevel() {
            return None;
        }
        self.usable_complevel(is_warp).or_else(|| {
            // MBF21 is these ports' own default outside recording
            (record && self.recording_needs_complevel_and_skill())
                .then(|| self.wad_complevel.unwrap_or(Complevel::Mbf21))
        })
    }

    /// Choices for `complevel` that the sourceport knows.
    pub fn complevel_choices(&self) -> Vec<Option<Complevel>> {
        let has_mbf21 = (self.sourceport.as_ref()).is_some_and(Sourceport::supports_mbf21);
        (Complevel::ALL.into_iter())
            .filter(|&c| has_mbf21 || c != Some(Complevel::Mbf21))
            .collect()
    }

    /// The chosen `complevel`, unless it was chosen for a sourceport that knows more of them.
    pub fn usable_complevel(&self, is_warp: bool) -> Option<Complevel> {
        (self.play_options(is_warp).complevel)
            .filter(|&c| self.complevel_choices().contains(&Some(c)))
    }

    /// What `-longtics` would do in a recording of the profile.
    pub fn longtics_support(&self, is_warp: bool) -> Longtics {
        let Some(sourceport) = self.sourceport.as_ref().filter(|s| s.supports_demos()) else {
            return Longtics::Unsupported;
        };
        let extra_args = self.extra_args_list();
        let complevel = match extra_complevel(&extra_args) {
            Some(arg) if self.supports_complevel() => {
                arg.split_whitespace().nth(1).and_then(complevel_from_arg)
            }
            _ => self.launch_complevel(true, is_warp),
        };
        sourceport.longtics(complevel, extra_args.iter().any(|a| a == "-vanilla"))
    }

    /// Choices for `longtics` that the sourceport and complevel allow, only `None` if it's fixed.
    pub fn longtics_choices(&self, is_warp: bool) -> Vec<Option<bool>> {
        let support = self.longtics_support(is_warp);
        let has_short = self.supports_shorttics() || matches!(support, Longtics::Optional { .. });
        // Long ones can't be told from `None` if short ones aren't available
        let has_long = has_short && support != Longtics::Unsupported;
        std::iter::once(None)
            .chain(has_long.then_some(Some(true)))
            .chain(has_short.then_some(Some(false)))
            .collect()
    }

    /// The chosen `longtics`, unless the sourceport or complevel doesn't allow it.
    pub fn usable_longtics(&self, is_warp: bool) -> Option<bool> {
        (self.play_options(is_warp).longtics)
            .filter(|&l| self.longtics_choices(is_warp).contains(&Some(l)))
    }

    fn supports_shorttics(&self) -> bool {
        (self.sourceport.as_ref()).is_some_and(Sourceport::supports_shorttics)
    }

    /// Whether a recording has long tics. Extra args may override it.
    pub fn records_longtics(&self, is_warp: bool) -> bool {
        match self.longtics_support(is_warp) {
            Longtics::Optional { extends_format } => {
                self.usable_longtics(is_warp).unwrap_or(!extends_format)
            }
            Longtics::Always => self.usable_longtics(is_warp).unwrap_or(true),
            Longtics::Unsupported => false,
        }
    }

    /// At most one of the arguments, as ports disagree on which wins if given both.
    fn tics_arg(&self, records: bool, is_warp: bool) -> Option<&'static str> {
        let is_optional = matches!(self.longtics_support(is_warp), Longtics::Optional { .. });
        if self.usable_longtics(is_warp) == Some(false) {
            self.supports_shorttics().then_some("-shorttics")
        } else {
            // Turning is already precise when not recording
            (records && is_optional && self.records_longtics(is_warp)).then_some("-longtics")
        }
    }

    /// Like `launch_complevel`, for the skill. A warp skips the menu it's chosen in, so
    /// it always gets one.
    pub fn launch_skill(&self, record: bool, is_warp: bool) -> Option<u8> {
        let needs_skill = is_warp || (record && self.recording_needs_complevel_and_skill());
        (self.play_options(is_warp).skill).or(needs_skill.then_some(DEFAULT_SKILL))
    }

    /// The skill a warp plays on, from extra args if they set it.
    pub fn warp_skill(&self) -> u8 {
        let extra = extra_skill(&self.extra_args_list());
        let extra_skill = extra.and_then(|arg| match arg.as_str() {
            "-uv" => Some(4),
            "-nm" => Some(5),
            _ => arg.split_whitespace().nth(1)?.parse().ok(),
        });
        extra_skill
            .or(self.launch_skill(self.recording, true))
            .unwrap_or(DEFAULT_SKILL)
    }

    pub fn supports_complevel(&self) -> bool {
        (self.sourceport.as_ref()).is_some_and(Sourceport::supports_complevel)
            && !self.iwad.as_deref().is_some_and(has_fixed_complevel)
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

/// `-complevel` in the extra args, as text: "-complevel 9".
pub fn extra_complevel(extra_args: &[String]) -> Option<String> {
    let idx = (extra_args.iter()).position(|a| ["-complevel", "-cl"].contains(&a.as_str()))?;
    Some(
        extra_args[idx..]
            .iter()
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// "-longtics" or "-shorttics", if in the extra args.
pub fn extra_tics(extra_args: &[String]) -> Option<String> {
    (extra_args.iter())
        .find(|a| ["-longtics", "-shorttics"].contains(&a.as_str()))
        .cloned()
}

/// Skill argument in the extra args, as text: "-skill 4" or "-uv".
pub fn extra_skill(extra_args: &[String]) -> Option<String> {
    let idx = (extra_args.iter()).position(|a| ["-skill", "-uv", "-nm"].contains(&a.as_str()))?;
    let len = if extra_args[idx] == "-skill" { 2 } else { 1 };
    Some(
        extra_args[idx..]
            .iter()
            .take(len)
            .cloned()
            .collect::<Vec<_>>()
            .join(" "),
    )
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

/// Characters Windows doesn't allow in file names are replaced, as its sourceports can't use such
/// a cwd, and flatpak options give `:` a meaning.
pub fn work_dir_name(title: &str) -> String {
    let name = title.replace(|c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c), "_");
    match name.trim_end_matches(['.', ' ']) {
        "" => "_".into(),
        name => name.into(),
    }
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
        "bfgdoom" => "Doom BFG Edition",
        "doom2" => "Doom 2",
        "doom2f" => "Doom 2 French",
        "bfgdoom2" => "Doom 2 BFG Edition",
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
            if is_wad(path) {
                if let Ok(wad) = Wad::from_path_mapped(p)
                    && wad.lumps().iter().any(|l| is_map_lump(l.name()))
                {
                    return (Some(path.clone()), Some(wad));
                }
            } else if ext.eq_ignore_ascii_case("pk3") && name != "brightmaps" && name != "lights" {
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

/// Keeps the same profile selected.
pub fn sort_profiles(state: &mut State) {
    let active_title =
        (state.profiles.get(state.active_profile_idx)).map(|p| p.display_title().to_string());
    match state.profile_ordering {
        ProfileSorting::Recency => {
            state
                .profiles
                .sort_by_key(|p| std::cmp::Reverse(p.last_played));
        }
        ProfileSorting::Playtime => {
            state
                .profiles
                .sort_by_key(|p| std::cmp::Reverse(p.total_playtime));
        }
        ProfileSorting::Manual => {}
    }
    if let Some(title) = active_title {
        state.active_profile_idx = state
            .profiles
            .iter()
            .enumerate()
            .find(|(_, p)| p.display_title() == title)
            .map_or(0, |(idx, _)| idx);
    }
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
    fn complevel_and_skill_args() {
        let args = |profile: &Profile, record, warp| {
            let launch = Launch::Play { record, warp };
            let cmd = profile.build_cmd(Path::new("/p"), true, launch).unwrap();
            let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy()).collect();
            let kept = args.iter().skip_while(|a| !a.ends_with(".wad")).skip(1);
            kept.filter(|a| *a != "-levelstat")
                .map(|a| a.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let mut profile = Profile {
            sourceport: Some(Sourceport::Executable("/usr/bin/dsda-doom".into())),
            iwad: Some("/g/doom2.wad".into()),
            ..Default::default()
        };
        assert_eq!(args(&profile, false, None), "");
        assert_eq!(
            args(&profile, true, None),
            "-complevel 21 -skill 4 -longtics -record demo"
        );
        profile.wad_complevel = Some(Complevel::Boom);
        let warp = Some("MAP07");
        assert_eq!(
            args(&profile, true, warp),
            "-complevel 9 -warp 7 -skill 4 -record demo"
        );
        assert_eq!(args(&profile, false, warp), "-warp 7 -skill 4");
        profile.warp.skill = Some(3);
        assert_eq!(args(&profile, false, warp), "-warp 7 -skill 3");
        assert_eq!(args(&profile, false, None), "");
        profile.complevel = Some(Complevel::Vanilla);
        profile.longtics = Some(false);
        assert_eq!(args(&profile, false, warp), "-warp 7 -skill 3");
        (profile.complevel, profile.longtics) = (None, None);
        profile.set_extra_args("-skill 5");
        assert_eq!(args(&profile, false, warp), "-warp 7 -skill 5");
        assert_eq!(profile.warp_skill(), 5);
        profile.set_extra_args("-uv");
        assert_eq!(profile.warp_skill(), 4);
        profile.extra_args = None;
        profile.complevel = Some(Complevel::Vanilla);
        profile.skill = Some(5);
        assert_eq!(args(&profile, false, None), "-complevel 2 -skill 5");
        profile.longtics = Some(false);
        assert_eq!(
            args(&profile, false, None),
            "-complevel 2 -skill 5 -shorttics"
        );
        profile.set_extra_args("-longtics");
        assert_eq!(
            args(&profile, false, None),
            "-complevel 2 -skill 5 -longtics"
        );
        profile.longtics = None;
        profile.set_extra_args("-cl 11 -uv");
        assert_eq!(args(&profile, true, None), "-record demo -cl 11 -uv");

        profile.extra_args = None;
        profile.iwad = Some("/g/heretic.wad".into());
        assert_eq!(args(&profile, true, None), "-skill 5 -record demo");
        profile.sourceport = Some(Sourceport::Executable("/usr/bin/crispy-doom".into()));
        profile.iwad = Some("/g/doom2.wad".into());
        profile.skill = None;
        assert_eq!(args(&profile, true, None), "-record demo");
    }

    #[test]
    fn longtics() {
        let mut profile = Profile {
            iwad: Some("/g/doom2.wad".into()),
            ..Default::default()
        };
        let mut support = |port: &str, complevel, extra_args: &str| {
            profile.sourceport = Some(Sourceport::Executable(format!("/usr/bin/{port}")));
            profile.complevel = complevel;
            profile.set_extra_args(extra_args);
            (
                profile.longtics_support(false),
                profile.records_longtics(false),
            )
        };
        let same_format = Longtics::Optional {
            extends_format: false,
        };
        let extends_format = Longtics::Optional {
            extends_format: true,
        };
        let (vanilla, boom, mbf21) = (
            Some(Complevel::Vanilla),
            Some(Complevel::Boom),
            Some(Complevel::Mbf21),
        );
        for (port, complevel, extra_args, expected) in [
            ("dsda-doom", None, "", (same_format, true)),
            ("dsda-doom", vanilla, "", (extends_format, false)),
            ("dsda-doom", boom, "", (Longtics::Unsupported, false)),
            ("dsda-doom", None, "-cl 9", (Longtics::Unsupported, false)),
            ("woof", mbf21, "", (Longtics::Always, true)),
            ("nugget-doom", vanilla, "", (extends_format, false)),
            ("prboom-plus", None, "", (Longtics::Always, true)),
            ("prboom-plus", mbf21, "", (Longtics::Always, true)),
            ("crispy-heretic", None, "", (extends_format, false)),
            ("eternity", None, "", (Longtics::Always, true)),
            ("eternity", None, "-vanilla", (extends_format, false)),
            ("uzdoom", None, "", (Longtics::Unsupported, false)),
        ] {
            assert_eq!(
                support(port, complevel, extra_args),
                expected,
                "{port} {complevel:?} {extra_args}"
            );
        }

        profile.longtics = Some(true);
        profile.sourceport = Some(Sourceport::Executable("/usr/bin/crispy-doom".into()));
        assert!(profile.records_longtics(false));
        profile.sourceport = Some(Sourceport::Executable("/usr/bin/dsda-doom".into()));
        profile.iwad = Some("/g/heretic.wad".into());
        assert_eq!(profile.longtics_support(false), Longtics::Unsupported);
        assert!(!profile.records_longtics(false));
    }

    #[test]
    fn tics_args() {
        const ALL: &[Option<bool>] = &[None, Some(true), Some(false)];
        const NOT_LONG: &[Option<bool>] = &[None, Some(false)];
        const FIXED: &[Option<bool>] = &[None];
        let (long, short) = (Some("-longtics"), Some("-shorttics"));
        let (vanilla, boom) = (Some(Complevel::Vanilla), Some(Complevel::Boom));
        // Expected: choices, then the args of recording with auto, long and short tics
        for (port, complevel, choices, recording) in [
            ("dsda-doom", None, ALL, [long, long, short]),
            ("dsda-doom", vanilla, ALL, [None, long, short]),
            ("dsda-doom", boom, NOT_LONG, [None, None, short]),
            ("woof", None, ALL, [None, None, short]),
            ("prboom-plus", None, ALL, [None, None, short]),
            ("crispy-doom", None, ALL, [None, long, short]),
            ("chocolate-heretic", None, ALL, [None, long, None]),
            ("eternity", None, FIXED, [None, None, None]),
            ("uzdoom", None, FIXED, [None, None, None]),
        ] {
            let mut profile = Profile {
                iwad: Some("/g/doom2.wad".into()),
                sourceport: Some(Sourceport::Executable(format!("/usr/bin/{port}"))),
                complevel,
                ..Default::default()
            };
            assert_eq!(
                profile.longtics_choices(false),
                choices,
                "{port} {complevel:?}"
            );
            let playing = [None, None, recording[2]];
            for (i, longtics) in ALL.iter().enumerate() {
                profile.longtics = *longtics;
                let args = [
                    profile.tics_arg(true, false),
                    profile.tics_arg(false, false),
                ];
                let expected = [recording[i], playing[i]];
                assert_eq!(args, expected, "{port} {complevel:?} {longtics:?}");
            }
        }
    }

    #[test]
    fn primary_file_extension_ignores_case() {
        let dir = std::env::temp_dir().join(format!("wadkeep-primary-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wad = dir.join("MOD.WAD").display().to_string();
        let mut bytes = b"PWAD".to_vec();
        bytes.extend(1u32.to_le_bytes()); // Lump count
        bytes.extend(12u32.to_le_bytes()); // Directory offset
        bytes.extend([0; 8]); // Empty lump
        bytes.extend(b"MAP07\0\0\0");
        std::fs::write(&wad, bytes).unwrap();

        let mut profile = Profile {
            files: vec!["/g/patch.deh".into(), wad.clone()],
            ..Default::default()
        };
        profile.invalidate();
        assert_eq!(profile.primary_file, Some(wad));
        assert_eq!(profile.maps, ["MAP07"]);
        let pk3 = "/g/MOD.PK3".to_string();
        assert_eq!(
            find_primary_game_file(std::slice::from_ref(&pk3)).0,
            Some(pk3)
        );
        std::fs::remove_dir_all(dir).unwrap();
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
