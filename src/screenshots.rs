use chrono::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    fmt::Debug,
    fs,
    path::{Path, PathBuf},
};

use crate::Context;

const SCREENSHOT_DATE_FORMAT: &str = "%Y_%m_%d__%H_%M_%S__%3f";

// TODO: copy works as currently, move removes original files after copy, none does nothing
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ScreenshotAction {
    None,
    Copy,
    Move,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ScreenshotBehaviour {
    Cwd,
    UZDoom,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum ScreenshotMode {
    // TODO: remove nonsensical "Default" mode
    #[default]
    Default,
    SingleFolder,
    FolderPerProfile,
}

pub fn get_screenshot_behaviour(context: &Context, sourceport: &str) -> ScreenshotBehaviour {
    if context.zdoom_regex.is_match(sourceport) {
        ScreenshotBehaviour::UZDoom
    } else {
        ScreenshotBehaviour::Cwd
    }
}

pub fn get_screenshots_folder(context: &Context, sourceport: &str) -> Option<PathBuf> {
    match get_screenshot_behaviour(context, sourceport) {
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
    context: &Context,
    source_folder: impl AsRef<Path>,
    target_folder: impl AsRef<Path>,
    from_date: DateTime<Local>,
) -> std::io::Result<()> {
    fs::create_dir_all(&target_folder)?;
    for screenshot in fs::read_dir(source_folder)? {
        if let Ok(screenshot) = screenshot {
            let path = screenshot.path();
            if context
                .image_regex
                .is_match(path.to_str().unwrap_or_default())
            {
                let modified = DateTime::<Local>::from(fs::metadata(&path)?.modified()?);
                if modified >= from_date {
                    let target_path = target_folder
                        .as_ref()
                        .join(modified.format(SCREENSHOT_DATE_FORMAT).to_string())
                        .with_extension(path.extension().unwrap_or_default());
                    if !fs::exists(&target_path).unwrap_or(false) {
                        fs::copy(path, &target_path)?;
                        fs::File::options()
                            .write(true)
                            .open(&target_path)?
                            .set_modified(modified.into())?;
                    }
                }
            }
        }
    }
    Ok(())
}
