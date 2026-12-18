use chrono::prelude::*;
use serde::{Deserialize, Serialize};

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Ports add it to the `-record` name.
const DEMO_EXTENSION: &str = "lmp";
/// Fixed so that copied commandlines work as-is; the file is renamed after the session.
pub const RECORD_NAME: &str = "demo";
/// Seconds are enough: a demo is recorded once per session
const DEMO_DATE_FORMAT: &str = "%Y_%m_%d_%H_%M_%S";

/// A demo recorded by idtome.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Demo {
    pub path: String,
    /// Same as the `started_at` of the session's levelstat, which is how the two are linked
    pub recorded_at: DateTime<Local>,
}

impl Demo {
    pub fn stem(&self) -> &str {
        Path::new(&self.path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&self.path)
    }

    pub fn has_default_name(&self) -> bool {
        self.stem() == demo_name(self.recorded_at)
    }
}

/// File name stem of a demo recorded in a session started at `started_at`.
pub fn demo_name(started_at: DateTime<Local>) -> String {
    started_at.format(DEMO_DATE_FORMAT).to_string()
}

/// Where the port writes the demo recorded with `-record RECORD_NAME` from `work_dir`, its cwd.
pub fn recorded_demo_path(work_dir: &Path) -> PathBuf {
    work_dir.join(RECORD_NAME).with_extension(DEMO_EXTENSION)
}

/// Last modified time of a demo left in `work_dir`, e.g. by a copied commandline.
pub fn leftover_demo_time(work_dir: &Path) -> Option<DateTime<Local>> {
    let modified = fs::metadata(recorded_demo_path(work_dir))
        .ok()?
        .modified()
        .ok()?;
    Some(modified.into())
}

/// Renames the demo recorded in `work_dir` after `recorded_at`, moving it into `target_dir`
/// if given. `None` if no demo was recorded.
pub fn save_recorded_demo(
    work_dir: &Path,
    recorded_at: DateTime<Local>,
    target_dir: Option<&Path>,
) -> io::Result<Option<PathBuf>> {
    let recorded = recorded_demo_path(work_dir);
    if !recorded.exists() {
        return Ok(None);
    }
    let target = target_dir
        .unwrap_or(work_dir)
        .join(demo_name(recorded_at))
        .with_extension(DEMO_EXTENSION);
    move_file(&recorded, &target)?;
    Ok(Some(target))
}

/// The levelstat of the run `demo_path` recorded, saved beside it.
pub fn levelstat_path(demo_path: &Path) -> PathBuf {
    demo_path.with_extension("txt")
}

pub fn write_levelstat(demo_path: &Path, lines: &[String]) -> io::Result<()> {
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(levelstat_path(demo_path), text)
}

/// Deletes the demo with its levelstat; either one missing is fine.
pub fn delete_demo_files(demo_path: &Path) -> io::Result<()> {
    for path in [demo_path.to_path_buf(), levelstat_path(demo_path)] {
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// Refuses to overwrite `target`; creates its folder.
fn move_file(path: &Path, target: &Path) -> io::Result<()> {
    if target.exists() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir)?;
    }
    // rename fails across filesystems
    if fs::rename(path, target).is_err() {
        fs::copy(path, target)?;
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Renames the file at `path` to `stem` plus its current extension, in the same folder,
/// along with its levelstat.
pub fn rename_demo(path: &str, stem: &str) -> io::Result<String> {
    let stem = stem.trim();
    if stem.is_empty() || stem.contains(std::path::MAIN_SEPARATOR) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let path = Path::new(path);
    let mut target = path.with_file_name(stem);
    if let Some(ext) = path.extension() {
        target.set_extension(ext);
    }
    if target == path {
        return Ok(path.display().to_string());
    }
    let levelstat = Some(levelstat_path(path)).filter(|p| p.exists());
    let levelstat_target = levelstat_path(&target);
    if levelstat.is_some() && levelstat_target.exists() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    move_file(path, &target)?;
    if let Some(levelstat) = levelstat {
        move_file(&levelstat, &levelstat_target)?;
    }
    Ok(target.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_renames() {
        let dir = std::env::temp_dir().join(format!("idtome-demos-{}", std::process::id()));
        let work_dir = dir.join("work");
        fs::create_dir_all(&work_dir).unwrap();
        let recorded_at = Local.with_ymd_and_hms(2026, 12, 18, 14, 3, 22).unwrap();
        assert!(
            save_recorded_demo(&work_dir, recorded_at, None)
                .unwrap()
                .is_none()
        );

        let recorded = recorded_demo_path(&work_dir);
        assert_eq!(recorded, work_dir.join("demo.lmp"));
        fs::write(&recorded, b"demo").unwrap();
        assert!(leftover_demo_time(&work_dir).is_some());
        let kept = save_recorded_demo(&work_dir, recorded_at, None)
            .unwrap()
            .unwrap();
        assert_eq!(kept, work_dir.join("2026_12_18_14_03_22.lmp"));
        assert!(leftover_demo_time(&work_dir).is_none());

        fs::write(&recorded, b"demo").unwrap();
        let target_dir = dir.join("demos/Profile");
        let later = recorded_at + chrono::Duration::seconds(1);
        let moved = save_recorded_demo(&work_dir, later, Some(&target_dir))
            .unwrap()
            .unwrap();
        assert_eq!(moved, target_dir.join("2026_12_18_14_03_23.lmp"));
        assert!(!recorded.exists());

        let demo = Demo {
            path: moved.display().to_string(),
            recorded_at: later,
        };
        assert!(demo.has_default_name());
        write_levelstat(&moved, &["MAP01 -  0:32.11 ( 0:32)".into()]).unwrap();
        assert_eq!(
            fs::read_to_string(target_dir.join("2026_12_18_14_03_23.txt")).unwrap(),
            "MAP01 -  0:32.11 ( 0:32)\n"
        );
        let renamed = rename_demo(&demo.path, " MAP01 UV-Max ").unwrap();
        assert_eq!(
            Path::new(&renamed),
            target_dir.join("MAP01 UV-Max.lmp").as_path()
        );
        let demo = Demo {
            path: renamed,
            recorded_at: later,
        };
        assert_eq!(demo.stem(), "MAP01 UV-Max");
        assert!(!demo.has_default_name());
        assert!(target_dir.join("MAP01 UV-Max.txt").exists());
        assert!(rename_demo(&demo.path, "a/b").is_err());
        assert!(rename_demo(&demo.path, "  ").is_err());
        delete_demo_files(Path::new(&demo.path)).unwrap();
        delete_demo_files(Path::new(&demo.path)).unwrap();
        assert!(!target_dir.join("MAP01 UV-Max.lmp").exists());
        assert!(!target_dir.join("MAP01 UV-Max.txt").exists());
        fs::remove_dir_all(dir).ok();
    }
}
