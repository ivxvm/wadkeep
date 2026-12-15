use chrono::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    fmt::Debug,
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

const SCREENSHOT_DATE_FORMAT: &str = "%Y_%m_%d__%H_%M_%S__%3f";

static ZDOOM_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)uzdoom").unwrap());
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

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ScreenshotBehaviour {
    Cwd,
    UZDoom,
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

pub fn get_screenshot_behaviour(sourceport: &str) -> ScreenshotBehaviour {
    if ZDOOM_REGEX.is_match(sourceport) {
        ScreenshotBehaviour::UZDoom
    } else {
        ScreenshotBehaviour::Cwd
    }
}

pub fn get_screenshots_folder(sourceport: &str) -> Option<PathBuf> {
    match get_screenshot_behaviour(sourceport) {
        ScreenshotBehaviour::UZDoom => {
            // TODO: make this work on Windows, Mac OS
            // TODO: make this work with Linux native version of UZDoom/GZDoom
            let wineprefix = std::env::var("WINEPREFIX")
                .map(PathBuf::from)
                .ok()
                .or_else(|| dirs::home_dir().map(|p| p.join("Games/umu/umu-default")));
            // TODO: fix hardcoded path username
            // TODO: make path work for GZDoom as well
            wineprefix.map(|p| p.join("drive_c/users/ivxvm/Pictures/Screenshots/UZDoom/"))
        }
        ScreenshotBehaviour::Cwd => PathBuf::from(sourceport).parent().map(PathBuf::from),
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
