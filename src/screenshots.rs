use chrono::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    fmt::Debug,
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use crate::sourceport::Sourceport;

const SCREENSHOT_DATE_FORMAT: &str = "%Y_%m_%d__%H_%M_%S__%3f";

static IMAGE_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\.(png|jpe?g)$").unwrap());

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ScreenshotAction {
    #[default]
    None,
    /// Move screenshots from sourceport folder to user-specified one
    Move,
    /// Copy screenshots from sourceport folder to user-specified one
    Copy,
}

impl ScreenshotAction {
    pub const ALL: [Self; 3] = [Self::None, Self::Move, Self::Copy];
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum ScreenshotMode {
    #[default]
    #[serde(alias = "FolderPerProfile")]
    PerProfile,
    SingleFolder,
}

impl ScreenshotMode {
    pub const ALL: [Self; 2] = [Self::PerProfile, Self::SingleFolder];
}

/// GAMENAME of a GZDoom-family port, which names its screenshots folder.
fn zdoom_game_name(name: &str) -> Option<&'static str> {
    let name = name.to_lowercase();
    if name.contains("uzdoom") {
        Some("UZDoom")
    } else if name.contains("gzdoom") {
        Some("GZDoom")
    } else {
        None
    }
}

fn linux_zdoom_screenshots_folder(game: &str) -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    Some(match game {
        "GZDoom" => home.join(".config/gzdoom/screenshots"),
        // not dirs::picture_dir(): UZDoom ignores user-dirs.dirs
        _ => std::env::var_os("XDG_PICTURES_DIR")
            .map_or_else(|| home.join("Pictures"), PathBuf::from)
            .join("Screenshots")
            .join(game),
    })
}

/// Windows build run through umu-run/wine.
fn windows_zdoom_screenshots_folder(exe_dir: &Path, game: &str) -> Option<PathBuf> {
    let portable_ini = format!("{}_portable.ini", game.to_lowercase());
    if exe_dir.join(portable_ini).exists() {
        return Some(exe_dir.join("Screenshots"));
    }
    let prefix = std::env::var_os("WINEPREFIX")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join("Games/umu/umu-default")))?;
    // umu/proton prefixes always run as steamuser
    Some(
        prefix
            .join("drive_c/users/steamuser/Pictures/Screenshots")
            .join(game),
    )
}

/// Non-GZDoom ports save to their cwd, `work_dir`.
pub fn get_screenshots_folder(sourceport: &Sourceport, work_dir: &Path) -> Option<PathBuf> {
    match sourceport {
        Sourceport::Flatpak { flatpak, .. } => match zdoom_game_name(flatpak) {
            // granted access to the host folder at launch
            Some(game) => linux_zdoom_screenshots_folder(game),
            None => Some(work_dir.to_path_buf()),
        },
        Sourceport::Executable(path) => {
            let path = Path::new(path);
            let exe_dir = path.parent()?;
            let file_name = path.file_name()?.to_string_lossy();
            let Some(game) = zdoom_game_name(&file_name) else {
                return Some(work_dir.to_path_buf());
            };
            if file_name.to_lowercase().ends_with(".exe") {
                windows_zdoom_screenshots_folder(exe_dir, game)
            } else {
                linux_zdoom_screenshots_folder(game)
            }
        }
    }
}

pub fn copy_screenshots(
    source_folder: impl AsRef<Path>,
    target_folder: impl AsRef<Path>,
    from_date: DateTime<Local>,
    remove_source: bool,
) -> std::io::Result<()> {
    let mut target_folder_initialized = false;
    for screenshot in fs::read_dir(source_folder)? {
        if let Ok(screenshot) = screenshot {
            let path = screenshot.path();
            if IMAGE_REGEX.is_match(path.to_str().unwrap_or_default()) {
                let modified = DateTime::<Local>::from(fs::metadata(&path)?.modified()?);
                if modified >= from_date {
                    let target_path = target_folder
                        .as_ref()
                        .join(modified.format(SCREENSHOT_DATE_FORMAT).to_string())
                        .with_extension(path.extension().unwrap_or_default());
                    if !fs::exists(&target_path).unwrap_or(false) {
                        if !target_folder_initialized {
                            fs::create_dir_all(&target_folder)?;
                            target_folder_initialized = true;
                        }
                        fs::copy(&path, &target_path)?;
                        fs::File::options()
                            .write(true)
                            .open(&target_path)?
                            .set_modified(modified.into())?;
                        if remove_source {
                            fs::remove_file(&path)?;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
