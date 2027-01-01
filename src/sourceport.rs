use log::{info, warn};
use ratatui::{style::Styled, text::Line};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fmt, fs,
    hash::{Hash, Hasher},
    io,
    path::{Path, PathBuf},
    process::Command,
    sync::LazyLock,
};

use crate::{
    complevel::Complevel,
    helpers::{ellipsize_path, natural_cmp},
    screenshots::get_screenshots_folder,
    theme::Theme,
};

/// Major version in a file or folder name: 5 in "nugget-doom-5.0.0-win64"
static STRICT_PORT_VERSION_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:woof|nugget-doom)[^/]*?(\d+)\.\d").unwrap());

/// What `-longtics`, turning at full precision, does when recording a demo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Longtics {
    /// Turning is always rounded to about 1.4 degrees
    Unsupported,
    /// Turning is precise without the argument
    Always,
    /// `extends_format` if it gives a demo that not every port plays
    Optional { extends_format: bool },
}

/// Untagged so configs storing a plain path string still load as `Executable`.
/// Equality and hashing ignore a flatpak's `name`, which is only for display.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Sourceport {
    Executable(String),
    /// Stored as `sourceport = { flatpak = "<app id>", name = "...", command = "..." }`
    Flatpak {
        flatpak: String,
        /// Kept so displaying it needn't query flatpak on every render
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// Binary to run instead of the app's default, e.g. crispy-heretic
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
    },
}

impl Sourceport {
    fn identity(&self) -> (&str, Option<&str>) {
        match self {
            Sourceport::Executable(path) => (path, None),
            Sourceport::Flatpak {
                flatpak, command, ..
            } => (flatpak, Some(command.as_deref().unwrap_or_default())),
        }
    }
}

impl PartialEq for Sourceport {
    fn eq(&self, other: &Self) -> bool {
        self.identity() == other.identity()
    }
}

impl Eq for Sourceport {}

impl Hash for Sourceport {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.identity().hash(state);
    }
}

/// Display name and ` (app id)` annotation; `app id: command` when the name is unknown.
pub fn flatpak_label(id: &str, name: Option<&str>, command: Option<&str>) -> (String, String) {
    let known_name = command.and_then(|c| known_command_name(id, c));
    match known_name.or(name.filter(|n| !n.is_empty())) {
        Some(name) => (name.to_string(), format!(" ({id})")),
        None => match command {
            Some(command) => (format!("{id}: {command}"), String::new()),
            None => (id.to_string(), String::new()),
        },
    }
}

fn known_commands(id: &str) -> &'static [(&'static str, &'static str)] {
    KNOWN_FLATPAK_SOURCEPORTS
        .iter()
        .find(|(known, _)| *known == id)
        .map_or(&[], |(_, commands)| commands)
}

fn known_command_name(id: &str, command: &str) -> Option<&'static str> {
    known_commands(id)
        .iter()
        .find(|(c, _)| *c == command)
        .map(|(_, name)| *name)
}

impl Sourceport {
    pub fn exists(&self) -> bool {
        match self {
            Sourceport::Executable(path) => Path::new(path).exists(),
            Sourceport::Flatpak { flatpak, .. } => is_flatpak_installed(flatpak),
        }
    }

    /// Whether it's a Windows build, which needs Proton.
    pub fn is_windows_executable(&self) -> bool {
        let extension = (self.executable_path())
            .and_then(|path| Path::new(path).extension())
            .map(|ext| ext.to_string_lossy().to_lowercase());
        matches!(extension.as_deref(), Some("exe" | "com" | "bat"))
    }

    /// Makes a native executable runnable, as downloaded AppImages usually aren't.
    pub fn ensure_executable(&self) {
        let Some(path) = self.executable_path() else {
            return;
        };
        if self.is_windows_executable() {
            return;
        }
        match add_exec_permission(Path::new(path)) {
            Ok(true) => info!("Made {path:?} executable"),
            Ok(false) => {}
            Err(e) => warn!("Failed to make {path:?} executable: {e}"),
        }
    }

    /// Leading argv: the executable itself, or `flatpak run <id>` in `work_dir`, granting
    /// the sandbox access to it, to the folders holding `game_files` and to its screenshots folder.
    pub fn argv<'a>(
        &self,
        work_dir: &Path,
        game_files: impl IntoIterator<Item = &'a str>,
    ) -> Vec<String> {
        match self {
            Sourceport::Executable(path) => vec![path.clone()],
            Sourceport::Flatpak {
                flatpak, command, ..
            } => {
                let screenshots_dir = get_screenshots_folder(self, work_dir);
                let mut dirs: Vec<PathBuf> = Vec::new();
                let game_dirs = game_files.into_iter().filter_map(|f| Path::new(f).parent());
                let all_dirs = game_dirs
                    .map(Path::to_path_buf)
                    .chain([work_dir.to_path_buf()])
                    .chain(screenshots_dir);
                for dir in all_dirs {
                    if !dir.as_os_str().is_empty() && !dirs.contains(&dir) {
                        dirs.push(dir);
                    }
                }
                ["flatpak", "run"]
                    .into_iter()
                    .map(String::from)
                    .chain([format!("--cwd={}", work_dir.display())])
                    .chain(dirs.iter().map(|d| format!("--filesystem={}", d.display())))
                    .chain(command.iter().map(|c| format!("--command={c}")))
                    .chain([flatpak.clone()])
                    .collect()
            }
        }
    }

    /// Ports known to write levelstat.txt to their cwd when run with `-levelstat`.
    pub fn supports_levelstat(&self) -> bool {
        const PORTS: [&str; 6] = [
            "dsda-doom",
            "prboom-plus",
            "woof",
            "nugget-doom",
            "crispy-doom",
            "crispy-heretic",
        ];
        let name = self.port_name();
        PORTS.iter().any(|port| name.contains(port))
    }

    /// Ports known to record `-record <name>` to `<name>.lmp` in their cwd and play it back
    /// with `-playdemo`. GZDoom-family ports are left out: their demos aren't kept compatible.
    pub fn supports_demos(&self) -> bool {
        const PORTS: [&str; 7] = [
            "dsda-doom",
            "prboom",
            "woof",
            "nugget-doom",
            "crispy",
            "chocolate",
            "eternity",
        ];
        let name = self.port_name();
        PORTS.iter().any(|port| name.contains(port))
    }

    /// Lowercase executable file name, or a flatpak's command or app id, for matching ports by name.
    /// Whether the port takes `-complevel`.
    pub fn supports_complevel(&self) -> bool {
        const PORTS: [&str; 4] = ["dsda-doom", "prboom", "woof", "nugget-doom"];
        let name = self.port_name();
        PORTS.iter().any(|port| name.contains(port))
    }

    /// Whether the port, in some versions, refuses to record without `-complevel` and `-skill`.
    pub fn records_only_with_complevel_and_skill(&self) -> bool {
        const PORTS: [&str; 3] = ["dsda-doom", "woof", "nugget-doom"];
        let name = self.port_name();
        PORTS.iter().any(|port| name.contains(port))
    }

    /// `complevel` is the one to record with, `None` if it's left to the port or fixed.
    pub fn longtics(&self, complevel: Option<Complevel>, vanilla_arg: bool) -> Longtics {
        const EXTENDS_FORMAT: Longtics = Longtics::Optional {
            extends_format: true,
        };
        let name = self.port_name();
        let is = |port: &str| name.contains(port);
        let is_vanilla = complevel == Some(Complevel::Vanilla);
        let is_mbf21 = complevel == Some(Complevel::Mbf21);
        if is("crispy") || is("chocolate") {
            EXTENDS_FORMAT
        } else if is("eternity") {
            match vanilla_arg {
                true => EXTENDS_FORMAT,
                false => Longtics::Always,
            }
        } else if self.supports_complevel() && is_vanilla {
            EXTENDS_FORMAT
        } else if is("dsda-doom") && is_mbf21 {
            Longtics::Optional {
                extends_format: false,
            }
        } else if (is("woof") || is("nugget-doom")) && is_mbf21 {
            Longtics::Always
        } else if is("prboom") && complevel.is_none() {
            Longtics::Always // By default it records in its own format
        } else {
            Longtics::Unsupported
        }
    }

    /// Whether the port takes `-shorttics`, which rounds turning even when not recording.
    pub fn supports_shorttics(&self) -> bool {
        const DOOM_ONLY: [&str; 2] = ["crispy", "chocolate"];
        const OTHER_GAMES: [&str; 3] = ["heretic", "hexen", "strife"];
        let name = self.port_name();
        let has_any = |parts: &[&str]| parts.iter().any(|part| name.contains(part));
        self.supports_complevel() || (has_any(&DOOM_ONLY) && !has_any(&OTHER_GAMES))
    }

    /// Whether the port takes `-tas`. Woof before 16 and Nugget Doom before 6 quit on it, but
    /// their version is only known if the executable or its folder is named with it.
    pub fn supports_tas(&self) -> bool {
        let name = self.port_name();
        let min_version = match () {
            _ if name.contains("dsda-doom") => return true,
            _ if name.contains("woof") => 16,
            _ if name.contains("nugget-doom") => 6,
            _ => return false,
        };
        let folder = match self {
            Sourceport::Executable(path) => Path::new(path).parent().and_then(Path::file_name),
            Sourceport::Flatpak { .. } => None,
        };
        let folder = folder.map_or_else(String::new, |f| f.to_string_lossy().to_lowercase());
        let version = [name, folder].iter().find_map(|name| {
            let captures = STRICT_PORT_VERSION_REGEX.captures(name)?;
            captures[1].parse::<u32>().ok()
        });
        version.is_none_or(|v| v >= min_version)
    }

    pub fn supports_mbf21(&self) -> bool {
        self.supports_complevel() && !self.port_name().contains("prboom")
    }

    fn port_name(&self) -> String {
        match self {
            Sourceport::Executable(path) => Path::new(path)
                .file_name()
                .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned()),
            Sourceport::Flatpak {
                flatpak, command, ..
            } => match command.as_deref() {
                Some(command) => command.to_string(),
                None if flatpak == "io.github.fabiangreffrath.Doom" => "crispy-doom".to_string(),
                None => flatpak.clone(),
            },
        }
        .to_lowercase()
    }

    pub fn is_zdoom_based(&self) -> bool {
        const PORTS: [&str; 3] = ["zdoom", "zandronum", "vkdoom"];
        let name = self.port_name();
        PORTS.iter().any(|port| name.contains(port))
    }

    /// "nugget" for nugget-doom.exe; of an unknown port, the first word of its name.
    pub fn short_name(&self) -> String {
        // "q-zandronum" comes before "zandronum", which it contains
        const PORTS: [&str; 13] = [
            "nugget",
            "dsda",
            "woof",
            "crispy",
            "chocolate",
            "prboom",
            "eternity",
            "uzdoom",
            "gzdoom",
            "lzdoom",
            "q-zandronum",
            "zandronum",
            "odamex",
        ];
        let name = self.port_name();
        if let Some(port) = PORTS.iter().find(|port| name.contains(*port)) {
            return port.to_string();
        }
        let name = match self {
            Sourceport::Flatpak { command: None, .. } => name.rsplit('.').next().unwrap_or(&name),
            _ => &name,
        };
        (name
            .split(['-', '_', '.', ' '])
            .find(|word| !word.is_empty()))
        .unwrap_or(name)
        .to_string()
    }

    /// The port's setup tool, `<binary>-setup` beside its binary, as Chocolate and Crispy
    /// ports ship for each game. Checked on every render, so it only looks at files.
    pub fn setup(&self) -> Option<Sourceport> {
        // Their setup tools only start or join netgames, all settings are in-game
        const NETGAME_ONLY_SETUP_PORTS: [&str; 2] = ["woof", "nugget-doom"];
        let name = self.port_name();
        if NETGAME_ONLY_SETUP_PORTS
            .iter()
            .any(|port| name.contains(port))
        {
            return None;
        }
        match self {
            Sourceport::Executable(path) => {
                let path = Path::new(path);
                let stem = path.file_stem()?.to_string_lossy();
                let setup_name = match path.extension() {
                    Some(ext) => format!("{stem}-setup.{}", ext.to_string_lossy()),
                    None => format!("{stem}-setup"),
                };
                let setup = path.with_file_name(setup_name);
                setup
                    .is_file()
                    .then(|| Sourceport::Executable(setup.display().to_string()))
            }
            Sourceport::Flatpak {
                flatpak,
                name,
                command,
            } => {
                let app_dir = flatpak_app_dir(flatpak)?.join("current/active");
                let command = match command {
                    Some(command) => command.clone(),
                    None => flatpak_default_command(&app_dir)?,
                };
                let setup = format!("{command}-setup");
                app_dir
                    .join("files/bin")
                    .join(&setup)
                    .is_file()
                    .then(|| Sourceport::Flatpak {
                        flatpak: flatpak.clone(),
                        name: name.clone(),
                        command: Some(setup),
                    })
            }
        }
    }

    pub fn executable_path(&self) -> Option<&str> {
        match self {
            Sourceport::Executable(path) => Some(path),
            Sourceport::Flatpak { .. } => None,
        }
    }

    /// Styled for display within `max_width`, plus an optional trailing annotation.
    pub fn line<'a>(
        &self,
        theme: &Theme,
        max_width: usize,
        annotation: Option<String>,
    ) -> Line<'a> {
        let style = if self.exists() {
            theme.sourceport
        } else {
            theme.file_error
        };
        let annotation = annotation.unwrap_or_default();
        let (text, annotation) = match self {
            Sourceport::Executable(path) => {
                let width = max_width.saturating_sub(annotation.chars().count());
                (ellipsize_path(path, width), annotation)
            }
            Sourceport::Flatpak {
                flatpak,
                name,
                command,
            } => {
                let (text, id) = flatpak_label(flatpak, name.as_deref(), command.as_deref());
                (text, id + &annotation)
            }
        };
        Line::from(vec![
            text.set_style(style),
            annotation.set_style(theme.proton_annotation),
        ])
    }
}

impl fmt::Display for Sourceport {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Sourceport::Executable(path) => f.write_str(path),
            Sourceport::Flatpak {
                flatpak, command, ..
            } => match command {
                Some(command) => write!(f, "{flatpak} {command}"),
                None => f.write_str(flatpak),
            },
        }
    }
}

/// Doom-engine sourceports published on Flathub, as of 2026-12. None target Heretic/Hexen alone,
/// but some bundle per-game binaries that only `flatpak run --command=...` reaches.
/// org.zdoom.GZDoom is left out: it's now a stub pointing users to UZDoom.
/// Each entry: app id and its extra (command, display name) pairs.
const KNOWN_FLATPAK_SOURCEPORTS: &[(&str, &[(&str, &str)])] = &[
    ("org.zdoom.UZDoom", &[]),
    (
        "io.github.fabiangreffrath.Doom", // Crispy Doom
        &[
            ("crispy-heretic", "Crispy Heretic"),
            ("crispy-hexen", "Crispy Hexen"),
            ("crispy-strife", "Crispy Strife"),
        ],
    ),
    (
        "org.chocolate_doom.ChocolateDoom",
        &[
            ("chocolate-heretic", "Chocolate Heretic"),
            ("chocolate-hexen", "Chocolate Hexen"),
            ("chocolate-strife", "Chocolate Strife"),
        ],
    ),
    ("net.odamex.Odamex", &[]),
    ("com.zandronum.Zandronum", &[]),
    ("com.qzandronum.Q-Zandronum", &[]),
    ("net.dengine.Doomsday", &[]),
];

/// An installed app, or one of its known alternative commands.
pub struct FlatpakApp {
    pub id: String,
    pub name: String,
    pub command: Option<String>,
}

impl FlatpakApp {
    pub fn is_known_sourceport(&self) -> bool {
        KNOWN_FLATPAK_SOURCEPORTS
            .iter()
            .any(|(id, _)| *id == self.id)
    }

    pub fn to_sourceport(&self) -> Sourceport {
        Sourceport::Flatpak {
            flatpak: self.id.clone(),
            name: Some(self.name.clone()),
            command: self.command.clone(),
        }
    }
}

/// Checks install dirs directly rather than spawning `flatpak`, as this runs on every render.
/// Lets everyone who can read the file run it, unless its owner already can. Returns
/// whether it was changed.
#[cfg(unix)]
fn add_exec_permission(path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = fs::metadata(path)?;
    let mut permissions = metadata.permissions();
    let mode = permissions.mode();
    if !metadata.is_file() || mode & 0o100 != 0 {
        return Ok(false);
    }
    permissions.set_mode(mode | 0o100 | (mode & 0o444) >> 2);
    fs::set_permissions(path, permissions)?;
    Ok(true)
}

#[cfg(not(unix))]
fn add_exec_permission(_path: &Path) -> io::Result<bool> {
    Ok(false)
}

fn is_flatpak_installed(id: &str) -> bool {
    flatpak_app_dir(id).is_some()
}

/// The app's install dir, per-user first, as `flatpak run` prefers it.
fn flatpak_app_dir(id: &str) -> Option<PathBuf> {
    let user_dir = dirs::data_dir().map(|d| d.join("flatpak/app"));
    [user_dir, Some(PathBuf::from("/var/lib/flatpak/app"))]
        .into_iter()
        .flatten()
        .map(|dir| dir.join(id))
        .find(|dir| dir.is_dir())
}

/// `command=` of the deployed app's metadata, what `flatpak run` starts by default.
fn flatpak_default_command(deploy_dir: &Path) -> Option<String> {
    let metadata = std::fs::read_to_string(deploy_dir.join("metadata")).ok()?;
    metadata
        .lines()
        .skip_while(|line| line.trim() != "[Application]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| line.strip_prefix("command="))
        .map(|command| command.trim().to_string())
}

pub fn find_installed_flatpak_apps() -> Vec<FlatpakApp> {
    let output = match Command::new("flatpak")
        .args(["list", "--app", "--columns=application,name"])
        .output()
    {
        Ok(output) => output,
        Err(e) => {
            warn!("Failed to list flatpak apps: {e}");
            return Vec::new();
        }
    };
    let mut seen = HashSet::new();
    let mut apps: Vec<FlatpakApp> = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let (id, name) = line.split_once('\t').unwrap_or((line, line));
        let id = id.trim();
        // the same app can be installed both system-wide and per-user
        if id.is_empty() || !seen.insert(id.to_string()) {
            continue;
        }
        apps.push(FlatpakApp {
            id: id.to_string(),
            name: name.trim().to_string(),
            command: None,
        });
        for (command, name) in known_commands(id) {
            apps.push(FlatpakApp {
                id: id.to_string(),
                name: name.to_string(),
                command: Some(command.to_string()),
            });
        }
    }
    // known sourceports first, so they form a contiguous section
    apps.sort_by(|a, b| {
        b.is_known_sourceport()
            .cmp(&a.is_known_sourceport())
            .then_with(|| natural_cmp(&a.name, &b.name))
            .then_with(|| a.id.cmp(&b.id))
            .then_with(|| a.command.cmp(&b.command)) // default command first
    });
    apps
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, Deserialize, PartialEq, Debug, Default)]
    struct Profile {
        title: String,
        sourceport: Option<Sourceport>,
        files: Vec<String>,
    }

    #[derive(Serialize, Deserialize, PartialEq, Debug, Default)]
    struct Config {
        profiles: Vec<Profile>,
    }

    #[test]
    fn flatpak_argv_grants_game_folders() {
        let sp = Sourceport::Flatpak {
            flatpak: "org.zdoom.UZDoom".into(),
            name: None,
            command: None,
        };
        let work_dir = Path::new("/cfg/profiles/p");
        let screenshots_dir = get_screenshots_folder(&sp, work_dir).unwrap();
        // by components, as Windows joins with `\`
        assert!(screenshots_dir.ends_with("Screenshots/UZDoom"));
        let screenshots = format!("--filesystem={}", screenshots_dir.display());
        let files = [
            "/iwads/doom2.wad",
            "/pwads/a.wad",
            "/pwads/b.deh",
            "rel.wad",
        ];
        assert_eq!(
            sp.argv(work_dir, files),
            [
                "flatpak",
                "run",
                "--cwd=/cfg/profiles/p",
                "--filesystem=/iwads",
                "--filesystem=/pwads",
                "--filesystem=/cfg/profiles/p",
                &screenshots,
                "org.zdoom.UZDoom"
            ]
        );
        // screenshots go to the cwd, granted once
        let sp = Sourceport::Flatpak {
            flatpak: "io.github.fabiangreffrath.Doom".into(),
            name: None,
            command: Some("crispy-heretic".into()),
        };
        assert_eq!(
            sp.argv(work_dir, ["/iwads/heretic.wad"]),
            [
                "flatpak",
                "run",
                "--cwd=/cfg/profiles/p",
                "--filesystem=/iwads",
                "--filesystem=/cfg/profiles/p",
                "--command=crispy-heretic",
                "io.github.fabiangreffrath.Doom"
            ]
        );
    }

    #[test]
    fn levelstat_support() {
        let exe = |p: &str| Sourceport::Executable(p.into());
        let flatpak = |id: &str, command: Option<&str>| Sourceport::Flatpak {
            flatpak: id.into(),
            name: None,
            command: command.map(String::from),
        };
        assert!(exe("/usr/bin/dsda-doom").supports_levelstat());
        assert!(exe("/opt/Woof-15.0.0-x86_64.AppImage").supports_levelstat());
        assert!(exe("/games/nugget-doom.exe").supports_levelstat());
        assert!(!exe("/usr/bin/crispy-hexen").supports_levelstat());
        assert!(!exe("/usr/bin/uzdoom").supports_levelstat());
        assert!(flatpak("io.github.fabiangreffrath.Doom", None).supports_levelstat());
        assert!(
            flatpak("io.github.fabiangreffrath.Doom", Some("crispy-heretic")).supports_levelstat()
        );
        assert!(
            !flatpak("io.github.fabiangreffrath.Doom", Some("crispy-hexen")).supports_levelstat()
        );
        assert!(!flatpak("org.zdoom.UZDoom", None).supports_levelstat());
    }

    #[test]
    fn tas_support() {
        for (path, expected) in [
            ("/usr/bin/dsda-doom", true),
            ("/games/dsda-doom-0.30.2-linux-x86_64.appimage", true),
            ("/usr/bin/woof", true),
            ("/games/Woof-15.3.0-Linux.AppImage", false),
            ("/games/Woof-16.0.0-Linux.AppImage", true),
            ("/games/woof-win64-15.0.0/woof.exe", false),
            ("/games/Nugget-Doom-5.0.0-win64/nugget-doom.exe", false),
            ("/games/Nugget-Doom-6.1.0-Linux.AppImage", true),
            ("/games/nugget-doom.exe", true),
            ("/usr/bin/crispy-doom", false),
            ("/usr/bin/prboom-plus", false),
            ("/usr/bin/uzdoom", false),
        ] {
            let sourceport = Sourceport::Executable(path.into());
            assert_eq!(sourceport.supports_tas(), expected, "{path}");
        }
    }

    #[test]
    fn short_names() {
        let exe = |p: &str| Sourceport::Executable(p.into()).short_name();
        let flatpak = |id: &str, command: Option<&str>| {
            Sourceport::Flatpak {
                flatpak: id.into(),
                name: None,
                command: command.map(String::from),
            }
            .short_name()
        };
        assert_eq!(exe("/games/nugget-doom.exe"), "nugget");
        assert_eq!(exe("/usr/bin/dsda-doom"), "dsda");
        assert_eq!(exe("/opt/Woof-15.0.0-x86_64.AppImage"), "woof");
        assert_eq!(exe("/usr/bin/edge-classic"), "edge");
        assert_eq!(flatpak("org.zdoom.UZDoom", None), "uzdoom");
        assert_eq!(flatpak("com.qzandronum.Q-Zandronum", None), "q-zandronum");
        assert_eq!(flatpak("net.dengine.Doomsday", None), "doomsday");
        assert_eq!(flatpak("io.github.fabiangreffrath.Doom", None), "crispy");
        assert_eq!(
            flatpak("org.chocolate_doom.ChocolateDoom", Some("chocolate-hexen")),
            "chocolate"
        );
    }

    #[test]
    fn demo_support() {
        let exe = |p: &str| Sourceport::Executable(p.into());
        let flatpak = |id: &str, command: Option<&str>| Sourceport::Flatpak {
            flatpak: id.into(),
            name: None,
            command: command.map(String::from),
        };
        assert!(exe("/usr/bin/dsda-doom").supports_demos());
        assert!(exe("/usr/bin/prboom-plus").supports_demos());
        assert!(exe("/usr/bin/crispy-hexen").supports_demos());
        assert!(exe("/games/chocolate-doom.exe").supports_demos());
        assert!(!exe("/usr/bin/uzdoom").supports_demos());
        assert!(!exe("/opt/gzdoom/gzdoom").supports_demos());
        assert!(exe("/opt/gzdoom/gzdoom").is_zdoom_based());
        assert!(!exe("/usr/bin/dsda-doom").is_zdoom_based());
        assert!(flatpak("io.github.fabiangreffrath.Doom", None).supports_demos());
        assert!(
            flatpak(
                "org.chocolate_doom.ChocolateDoom",
                Some("chocolate-heretic")
            )
            .supports_demos()
        );
        assert!(!flatpak("org.zdoom.UZDoom", None).supports_demos());
        assert!(!flatpak("net.odamex.Odamex", None).supports_demos());
    }

    #[cfg(unix)]
    #[test]
    fn native_executables_become_runnable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("wadkeep-exec-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for (name, mode, expected) in [
            ("woof.AppImage", 0o644, 0o755),
            ("private", 0o600, 0o700),
            ("runnable", 0o744, 0o744),
            ("nugget-doom.exe", 0o644, 0o644),
        ] {
            let path = dir.join(name);
            fs::write(&path, b"").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            Sourceport::Executable(path.display().to_string()).ensure_executable();
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, expected, "{name}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn setup_beside_executable() {
        let dir = std::env::temp_dir().join(format!("wadkeep-setup-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = [
            "crispy-heretic",
            "crispy-heretic-setup",
            "crispy-hexen.exe",
            "crispy-hexen-setup.exe",
            "woof",
            "woof-setup",
            "nugget-doom.exe",
            "nugget-doom-setup.exe",
        ];
        for file in files {
            std::fs::write(dir.join(file), "").unwrap();
        }
        let exe = |name: &str| Sourceport::Executable(dir.join(name).display().to_string());
        assert_eq!(
            exe("crispy-heretic").setup(),
            Some(exe("crispy-heretic-setup"))
        );
        assert_eq!(
            exe("crispy-hexen.exe").setup(),
            Some(exe("crispy-hexen-setup.exe"))
        );
        assert_eq!(exe("woof").setup(), None);
        assert_eq!(exe("nugget-doom.exe").setup(), None);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn flatpak_metadata_command() {
        let dir = std::env::temp_dir().join(format!("wadkeep-meta-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("metadata"),
            "[Application]\nname=a.b\ncommand=crispy-doom\n\n[Context]\ncommand=no\n",
        )
        .unwrap();
        assert_eq!(
            flatpak_default_command(&dir).as_deref(),
            Some("crispy-doom")
        );
        std::fs::write(dir.join("metadata"), "[Context]\ncommand=no\n").unwrap();
        assert_eq!(flatpak_default_command(&dir), None);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn config_roundtrip_and_legacy_string() {
        let dir = std::env::temp_dir().join(format!("wadkeep-test-{}", std::process::id()));
        let path = dir.join("config.toml");
        let config = Config {
            profiles: vec![
                Profile {
                    title: "a".into(),
                    sourceport: Some(Sourceport::Executable("/usr/bin/dsda-doom".into())),
                    files: vec!["x.wad".into()],
                },
                Profile {
                    title: "b".into(),
                    sourceport: Some(Sourceport::Flatpak {
                        flatpak: "org.zdoom.UZDoom".into(),
                        name: None,
                        command: None,
                    }),
                    files: vec!["y.wad".into()],
                },
                Profile {
                    title: "c".into(),
                    sourceport: Some(Sourceport::Flatpak {
                        flatpak: "io.github.fabiangreffrath.Doom".into(),
                        name: Some("Crispy Doom".into()),
                        command: Some("crispy-heretic".into()),
                    }),
                    files: vec![],
                },
            ],
        };
        confy::store_path(&path, &config).unwrap();
        let loaded: Config = confy::load_path(&path).unwrap();
        assert_eq!(loaded, config);
        assert!(matches!(
            &loaded.profiles[2].sourceport,
            Some(Sourceport::Flatpak { name: Some(n), .. }) if n == "Crispy Doom"
        ));

        std::fs::write(
            &path,
            "[[profiles]]\ntitle = \"c\"\nsourceport = \"/opt/doom\"\nfiles = []\n",
        )
        .unwrap();
        let loaded: Config = confy::load_path(&path).unwrap();
        assert_eq!(
            loaded.profiles[0].sourceport,
            Some(Sourceport::Executable("/opt/doom".into()))
        );
        std::fs::remove_dir_all(dir).ok();
    }
}
