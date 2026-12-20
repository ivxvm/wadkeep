use chrono::prelude::*;
use regex::Regex;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

use crate::sourceport::Sourceport;

/// No `:` in the time: Win32 rejects it in file names.
const SCREENSHOT_DATE_FORMAT: &str = "%-d %b %Y, %H-%M-%S";

static IMAGE_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\.(png|jpe?g)$").unwrap());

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

/// Moves screenshots taken since `from_date`, renamed after their time, skipping taken names.
/// Screenshots taken within the same second are numbered in the order they were taken.
pub fn move_screenshots(
    source_folder: impl AsRef<Path>,
    target_folder: impl AsRef<Path>,
    from_date: DateTime<Local>,
) -> std::io::Result<()> {
    let mut screenshots: Vec<(DateTime<Local>, PathBuf)> = Vec::new();
    for entry in fs::read_dir(source_folder)?.flatten() {
        let path = entry.path();
        if IMAGE_REGEX.is_match(path.to_str().unwrap_or_default()) {
            let modified = DateTime::<Local>::from(fs::metadata(&path)?.modified()?);
            if modified >= from_date {
                screenshots.push((modified, path));
            }
        }
    }
    screenshots.sort();
    let names: Vec<String> = screenshots
        .iter()
        .map(|(modified, _)| modified.format(SCREENSHOT_DATE_FORMAT).to_string())
        .collect();
    let mut target_folder_initialized = false;
    let mut same_second_idx = 0;
    for (i, (modified, path)) in screenshots.iter().enumerate() {
        let name = &names[i];
        same_second_idx = match i > 0 && names[i - 1] == *name {
            true => same_second_idx + 1,
            false => 1,
        };
        let has_same_second = same_second_idx > 1 || names.get(i + 1) == Some(name);
        let stem = match has_same_second {
            true => format!("{name}, {same_second_idx}"),
            false => name.clone(),
        };
        let mut file_name = PathBuf::from(stem);
        if let Some(ext) = path.extension() {
            file_name.set_extension(ext);
        }
        let target_path = target_folder.as_ref().join(file_name);
        if fs::exists(&target_path).unwrap_or(false) {
            continue;
        }
        if !target_folder_initialized {
            fs::create_dir_all(&target_folder)?;
            target_folder_initialized = true;
        }
        fs::copy(path, &target_path)?;
        fs::File::options()
            .write(true)
            .open(&target_path)?
            .set_modified((*modified).into())?;
        fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn numbers_screenshots_within_a_second() {
        let dir = std::env::temp_dir().join(format!("wadkeep-screenshots-{}", std::process::id()));
        let source = dir.join("source");
        let target = dir.join("target");
        fs::create_dir_all(&source).unwrap();
        let base = Local.with_ymd_and_hms(2026, 12, 18, 14, 11, 26).unwrap();
        let shots = [
            ("doom00.png", 0),
            ("doom01.png", 1100),
            ("doom02.png", 1500),
            ("doom03.png", 1300),
            ("notes.txt", 1200),
        ];
        for (name, ms) in shots {
            let path = source.join(name);
            fs::write(&path, b"img").unwrap();
            let modified = base + Duration::from_millis(ms);
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(modified.into())
                .unwrap();
        }
        move_screenshots(&source, &target, base).unwrap();
        let mut moved: Vec<String> = fs::read_dir(&target)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        moved.sort();
        assert_eq!(
            moved,
            [
                "18 Dec 2026, 14-11-26.png",
                "18 Dec 2026, 14-11-27, 1.png",
                "18 Dec 2026, 14-11-27, 2.png",
                "18 Dec 2026, 14-11-27, 3.png",
            ]
        );
        let modified = |name: &str| fs::metadata(target.join(name)).unwrap().modified().unwrap();
        assert_eq!(
            modified("18 Dec 2026, 14-11-27, 2.png"),
            std::time::SystemTime::from(base + Duration::from_millis(1300))
        );
        assert!(source.join("notes.txt").exists());
        fs::remove_dir_all(dir).ok();
    }
}
