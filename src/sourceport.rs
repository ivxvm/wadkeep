use log::warn;
use ratatui::{style::Styled, text::Line};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fmt,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    process::Command,
};

use crate::{
    helpers::{ellipsize_path, natural_cmp},
    screenshots::get_screenshots_folder,
    theme::Theme,
};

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

    /// Leading argv: the executable itself, or `flatpak run <id>` granting the sandbox
    /// access to the folders holding `game_files` and to its screenshots folder.
    pub fn argv<'a>(&self, game_files: impl IntoIterator<Item = &'a str>) -> Vec<String> {
        match self {
            Sourceport::Executable(path) => vec![path.clone()],
            Sourceport::Flatpak {
                flatpak, command, ..
            } => {
                let data_dir = self.flatpak_data_dir();
                let screenshots_dir = get_screenshots_folder(self)
                    .filter(|d| data_dir.as_ref().is_none_or(|data| !d.starts_with(data)));
                let mut dirs: Vec<PathBuf> = Vec::new();
                let game_dirs = game_files.into_iter().filter_map(|f| Path::new(f).parent());
                for dir in game_dirs.map(Path::to_path_buf).chain(screenshots_dir) {
                    if !dir.as_os_str().is_empty() && !dirs.contains(&dir) {
                        dirs.push(dir);
                    }
                }
                let cwd = data_dir.map(|d| format!("--cwd={}", d.display()));
                ["flatpak", "run"]
                    .into_iter()
                    .map(String::from)
                    .chain(cwd)
                    .chain(dirs.iter().map(|d| format!("--filesystem={}", d.display())))
                    .chain(command.iter().map(|c| format!("--command={c}")))
                    .chain([flatpak.clone()])
                    .collect()
            }
        }
    }

    /// The app's persistent folder, `~/.var/app/<id>`; also its cwd, so ports saving
    /// screenshots to the cwd keep them there.
    pub fn flatpak_data_dir(&self) -> Option<PathBuf> {
        match self {
            Sourceport::Executable(_) => None,
            Sourceport::Flatpak { flatpak, .. } => {
                dirs::home_dir().map(|h| h.join(".var/app").join(flatpak))
            }
        }
    }

    /// Executable's folder; flatpaks get theirs via `--cwd`.
    pub fn working_dir(&self) -> Option<&Path> {
        match self {
            Sourceport::Executable(path) => Path::new(path).parent(),
            Sourceport::Flatpak { .. } => None,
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
fn is_flatpak_installed(id: &str) -> bool {
    let user_dir = dirs::data_dir().map(|d| d.join("flatpak/app"));
    [
        Some(Path::new("/var/lib/flatpak/app").to_path_buf()),
        user_dir,
    ]
    .into_iter()
    .flatten()
    .any(|dir| dir.join(id).is_dir())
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
        let cwd = format!("--cwd={}", sp.flatpak_data_dir().unwrap().display());
        assert!(cwd.ends_with("/.var/app/org.zdoom.UZDoom"));
        let screenshots = format!(
            "--filesystem={}",
            get_screenshots_folder(&sp).unwrap().display()
        );
        assert!(screenshots.ends_with("/Screenshots/UZDoom"));
        let files = [
            "/iwads/doom2.wad",
            "/pwads/a.wad",
            "/pwads/b.deh",
            "rel.wad",
        ];
        assert_eq!(
            sp.argv(files),
            [
                "flatpak",
                "run",
                &cwd,
                "--filesystem=/iwads",
                "--filesystem=/pwads",
                &screenshots,
                "org.zdoom.UZDoom"
            ]
        );
        let sp = Sourceport::Flatpak {
            flatpak: "io.github.fabiangreffrath.Doom".into(),
            name: None,
            command: Some("crispy-heretic".into()),
        };
        let cwd = format!("--cwd={}", sp.flatpak_data_dir().unwrap().display());
        assert_eq!(
            sp.argv(["/iwads/heretic.wad"]),
            [
                "flatpak",
                "run",
                &cwd,
                "--filesystem=/iwads",
                "--command=crispy-heretic",
                "io.github.fabiangreffrath.Doom"
            ]
        );
    }

    #[test]
    fn config_roundtrip_and_legacy_string() {
        let dir = std::env::temp_dir().join(format!("idtome-test-{}", std::process::id()));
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
