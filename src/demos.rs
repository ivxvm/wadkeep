use chrono::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::LazyLock,
};

use crate::levelstat::levelstat_map;

/// Ports add it to the `-record` name.
const DEMO_EXTENSION: &str = "lmp";
/// Fixed so that copied commandlines work as-is; the file is renamed after the session.
pub const RECORD_NAME: &str = "demo";
/// No `:` in the time: Win32 rejects it in file names, so ports under Proton couldn't open the demo.
const DEMO_DATE_FORMAT: &str = "%-d %b %Y, %H-%M-%S";
/// In the name of a demo recorded with `-tas`, before `UNFINISHED_SUFFIX`.
pub const TAS_SUFFIX: &str = " TAS";
/// Ends the name of a demo in which no level was finished.
pub const UNFINISHED_SUFFIX: &str = " X";

/// `demo.lmp`, or `demo-00000.lmp` and on from Woof-family ports, which start a new demo
/// whenever the level is reloaded rather than overwrite the last one.
static RECORDED_DEMO_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^demo(-\d+)?\.lmp$").unwrap());

/// A demo recorded by wadkeep.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Demo {
    pub path: String,
    /// Same as the `started_at` of the session's levelstat, which is how the two are linked;
    /// shared by all demos recorded in one session
    pub recorded_at: DateTime<Local>,
    /// Levelstat lines of the levels finished in this demo; `None` if only those of its whole
    /// session are known
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub levelstat: Option<Vec<String>>,
}

impl Demo {
    pub fn stem(&self) -> &str {
        Path::new(&self.path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&self.path)
    }

    /// Named after `recorded_at`, with or without an attempt number, `TAS_SUFFIX`,
    /// `UNFINISHED_SUFFIX` and a ` (n)` dedup suffix.
    pub fn has_default_name(&self) -> bool {
        let is_number = |n: &str| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit());
        let Some(rest) = self.stem().strip_prefix(&demo_name(self.recorded_at)) else {
            return false;
        };
        let rest = match rest.strip_prefix(", attempt ") {
            Some(attempt) => {
                let (n, rest) = attempt.split_at(attempt.find(' ').unwrap_or(attempt.len()));
                if !is_number(n) {
                    return false;
                }
                rest
            }
            None => rest,
        };
        let rest = rest.strip_prefix(TAS_SUFFIX).unwrap_or(rest);
        let rest = rest.strip_prefix(UNFINISHED_SUFFIX).unwrap_or(rest);
        rest.is_empty()
            || (rest.strip_prefix(" (").and_then(|r| r.strip_suffix(')'))).is_some_and(is_number)
    }
}

/// File name stem of a demo recorded in a session started at `started_at`.
pub fn demo_name(started_at: DateTime<Local>) -> String {
    started_at.format(DEMO_DATE_FORMAT).to_string()
}

/// Demos the port recorded in `work_dir`, its cwd, with their last modified times, oldest first.
pub fn recorded_demos(work_dir: &Path) -> Vec<(PathBuf, DateTime<Local>)> {
    let Ok(entries) = fs::read_dir(work_dir) else {
        return Vec::new();
    };
    let mut demos: Vec<(PathBuf, DateTime<Local>)> = entries
        .flatten()
        .filter(|e| RECORDED_DEMO_REGEX.is_match(&e.file_name().to_string_lossy()))
        .filter_map(|e| {
            let modified = e.metadata().ok()?.modified().ok()?;
            Some((e.path(), modified.into()))
        })
        .collect();
    demos.sort_by(|(a_path, a_time), (b_path, b_time)| (a_time, a_path).cmp(&(b_time, b_path)));
    demos
}

/// Levelstat `lines` of the levels finished in each of a session's demos. Ports write a demo
/// when its recording ends, so a level belongs to the first demo modified since its finish.
pub fn split_levelstat(
    lines: &[String],
    finish_times: &[DateTime<Local>],
    demos: &[(PathBuf, DateTime<Local>)],
) -> Vec<Vec<String>> {
    let mut split = vec![Vec::new(); demos.len()];
    for (line, finished) in lines.iter().zip(finish_times) {
        if let Some(i) = demos.iter().position(|(_, modified)| modified >= finished) {
            split[i].push(line.clone());
        }
    }
    split
}

/// Moves `path` into `dir` as `stem.lmp`, or `stem (2).lmp` and on if that's taken.
pub fn save_demo_file(path: &Path, dir: &Path, stem: &str) -> io::Result<PathBuf> {
    let target = (1..)
        .map(|n| match n {
            1 => dir.join(format!("{stem}.{DEMO_EXTENSION}")),
            n => dir.join(format!("{stem} ({n}).{DEMO_EXTENSION}")),
        })
        .find(|t| !t.exists())
        .expect("some attempt number is free");
    move_file(path, &target)?;
    Ok(target)
}

/// The levelstat of the run `demo_path` recorded, saved beside it.
pub fn levelstat_path(demo_path: &Path) -> PathBuf {
    demo_path.with_extension("txt")
}

pub fn write_levelstat(demo_path: &Path, lines: &[String]) -> io::Result<()> {
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    fs::write(levelstat_path(demo_path), text)
}

/// Episode and map a demo starts on, from the `header` it begins with; `None` if its format
/// is unknown. The episode means nothing in games without them.
fn demo_start(header: &[u8]) -> Option<(u8, u8)> {
    const SIGNATURE: usize = 6;
    let version = *header.first()?;
    let rest = &header[1..];
    let episode_offset = match version {
        // Doom 1.2 and older, Heretic: starts with the skill instead of a version
        0..=4 => 1,
        // Vanilla; 111 has long tics
        104..=111 => 2,
        // LxDoom, without the compatibility flag of other Boom and MBF formats
        203 if rest.get(1) == Some(&b'B') => 1 + SIGNATURE + 1,
        200..=203 | 210..=214 => 1 + SIGNATURE + 2,
        // MBF21
        221 => 1 + SIGNATURE + 1,
        // Eternity: version, subversion, compatibility flag, skill
        255 if rest.starts_with(b"ETERN") => 1 + SIGNATURE + 4 + 1 + 1 + 1,
        // Extended headers, put before one of the above
        255 if rest.starts_with(b"\x1dDSDA\xe6") => {
            let data_size = match rest.get(SIGNATURE)? {
                0 => 0,
                1 => 8,
                2 => 9,
                3 => 10,
                _ => return None,
            };
            return demo_start(rest.get(SIGNATURE + 1 + data_size..)?);
        }
        255 if rest.starts_with(b"PR+UM") => {
            const EXTENSION: usize = 1 + 2 + 1 + 8 + 8; // Version, count, name length, name, map
            return demo_start(rest.get(SIGNATURE + EXTENSION..)?);
        }
        _ => return None,
    };
    Some((
        *header.get(episode_offset)?,
        *header.get(episode_offset + 1)?,
    ))
}

/// Maps the demo at `path` is known to contain: the one it starts on and those in the
/// levelstat beside it. `has_episodes` tells how the game names its maps.
pub fn demo_maps(path: &Path, has_episodes: bool) -> HashSet<String> {
    const MAX_HEADER: u64 = 128;
    let mut header = Vec::new();
    if let Ok(file) = fs::File::open(path) {
        file.take(MAX_HEADER).read_to_end(&mut header).ok();
    }
    let start = demo_start(&header).map(|(episode, map)| match has_episodes {
        true => format!("E{episode}M{map}"),
        false => format!("MAP{map:02}"),
    });
    let text = fs::read(levelstat_path(path)).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    // Downloaded demos come with a text file about them there instead
    let completed = (text.lines().filter(|l| l.contains("K:")))
        .filter_map(levelstat_map)
        .map(String::from);
    start.into_iter().chain(completed).collect()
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
    if stem.is_empty() || stem.contains(std::path::is_separator) {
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
        let dir = std::env::temp_dir().join(format!("wadkeep-demos-{}", std::process::id()));
        let work_dir = dir.join("work");
        fs::create_dir_all(&work_dir).unwrap();
        assert!(recorded_demos(&work_dir).is_empty());
        for name in [
            "demo.lmp",
            "DEMO-00000.lmp",
            "demo-00001.lmp",
            "demo.txt",
            "other.lmp",
        ] {
            fs::write(work_dir.join(name), b"demo").unwrap();
        }
        let recorded: Vec<String> = recorded_demos(&work_dir)
            .into_iter()
            .map(|(p, _)| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(recorded.len(), 3);
        assert!(recorded.contains(&"DEMO-00000.lmp".to_string()));

        let recorded_at = Local.with_ymd_and_hms(2026, 12, 18, 14, 3, 22).unwrap();
        let stem = format!("{}, attempt 1", demo_name(recorded_at));
        assert_eq!(stem, "18 Dec 2026, 14-03-22, attempt 1");
        let target_dir = dir.join("demos/Profile");
        let first = save_demo_file(&work_dir.join("demo.lmp"), &target_dir, &stem).unwrap();
        let taken = save_demo_file(&work_dir.join("demo-00001.lmp"), &target_dir, &stem).unwrap();
        assert_eq!(
            first,
            target_dir.join("18 Dec 2026, 14-03-22, attempt 1.lmp")
        );
        assert_eq!(
            taken,
            target_dir.join("18 Dec 2026, 14-03-22, attempt 1 (2).lmp")
        );
        assert!(!work_dir.join("demo.lmp").exists());

        let demo = |path: &Path| Demo {
            path: path.display().to_string(),
            recorded_at,
            levelstat: None,
        };
        assert!(demo(&first).has_default_name());
        assert!(demo(&taken).has_default_name());
        for default in [
            "18 Dec 2026, 14-03-22",
            "18 Dec 2026, 14-03-22 (3)",
            "18 Dec 2026, 14-03-22 X",
            "18 Dec 2026, 14-03-22, attempt 12 X",
            "18 Dec 2026, 14-03-22, attempt 1 X (2)",
            "18 Dec 2026, 14-03-22 TAS",
            "18 Dec 2026, 14-03-22, attempt 1 TAS X (2)",
        ] {
            assert!(demo(&target_dir.join(format!("{default}.lmp"))).has_default_name());
        }
        for custom in [
            "18 Dec 2026, 14-03-22, attempt x",
            "18 Dec 2026, 14-03-22, attempt 1 (x)",
            "18 Dec 2026, 14-03-22 best",
            "18 Dec 2026, 14-03-22 X best",
            "18 Dec 2026, 14-03-22 TAS best",
        ] {
            assert!(!demo(&target_dir.join(format!("{custom}.lmp"))).has_default_name());
        }

        write_levelstat(&first, &["MAP01 -  0:32.11 ( 0:32)".into()]).unwrap();
        assert_eq!(
            fs::read_to_string(target_dir.join("18 Dec 2026, 14-03-22, attempt 1.txt")).unwrap(),
            "MAP01 -  0:32.11 ( 0:32)\n"
        );
        let renamed = rename_demo(&first.display().to_string(), " MAP01 UV-Max ").unwrap();
        assert_eq!(
            Path::new(&renamed),
            target_dir.join("MAP01 UV-Max.lmp").as_path()
        );
        assert!(target_dir.join("MAP01 UV-Max.txt").exists());
        assert_eq!(demo(Path::new(&renamed)).stem(), "MAP01 UV-Max");
        assert!(!demo(Path::new(&renamed)).has_default_name());
        assert!(rename_demo(&renamed, "a/b").is_err());
        assert!(rename_demo(&renamed, "  ").is_err());
        delete_demo_files(Path::new(&renamed)).unwrap();
        delete_demo_files(Path::new(&renamed)).unwrap();
        assert!(!target_dir.join("MAP01 UV-Max.lmp").exists());
        assert!(!target_dir.join("MAP01 UV-Max.txt").exists());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn splits_levelstat_between_demos() {
        let at = |minute| Local.with_ymd_and_hms(2026, 12, 18, 14, minute, 0).unwrap();
        let demos = [5, 10, 15, 20].map(|minute| (PathBuf::new(), at(minute)));
        let split = |finishes: &[(&str, u32)]| {
            let lines: Vec<String> = finishes.iter().map(|(l, _)| l.to_string()).collect();
            let times: Vec<_> = finishes.iter().map(|(_, minute)| at(*minute)).collect();
            split_levelstat(&lines, &times, &demos)
        };
        assert_eq!(
            split(&[("MAP01", 7), ("MAP02", 9), ("MAP03", 20), ("MAP04", 21)]),
            [vec![], vec!["MAP01", "MAP02"], vec![], vec!["MAP03"]]
        );
        assert_eq!(split(&[]), vec![Vec::<String>::new(); 4]);
    }

    #[test]
    fn starts_of_demo_formats() {
        let mbf21 = b"\xdd\x1dMBF\xe6\0\x03\x01\x07\0";
        let extended = |prefix: &[u8]| [prefix, mbf21].concat();
        for (header, start) in [
            (&b"\x03\x01\x05\x01"[..], Some((1, 5))),
            (b"\x6d\x03\x02\x04\0", Some((2, 4))),
            (b"\x6f\x03\x01\x0f\0", Some((1, 15))),
            (b"\xca\x1dBoom\xe6\0\x03\x01\x09\0", Some((1, 9))),
            (b"\xcb\x1dMBF\xe6\0\0\x03\x01\x09\0", Some((1, 9))),
            (b"\xcb\x1dBoom\xe6\x03\x01\x09\0", Some((1, 9))),
            (mbf21, Some((1, 7))),
            (
                &extended(b"\xff\x1dDSDA\xe6\x01\0\0\0\0\0\0\0\0"),
                Some((1, 7)),
            ),
            (
                &extended(b"\xffPR+UM\0\x01\x01\0\x08UMAPINFOMAP07\0\0\0"),
                Some((1, 7)),
            ),
            (
                b"\xffETERN\0\x90\x01\0\0\x07\0\x03\x01\x0c\0",
                Some((1, 12)),
            ),
            (b"\xffOTHER\0\x03\x01\x0c\0", None),
            (&mbf21[..8], None),
            (b"PK\x03\x04", None),
            (b"", None),
        ] {
            assert_eq!(demo_start(header), start, "{header:?}");
        }
    }

    #[test]
    fn maps_from_header_and_levelstat() {
        let dir = std::env::temp_dir().join(format!("wadkeep-demo-maps-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let demo = dir.join("run.lmp");
        let maps = |has_episodes| {
            let mut maps: Vec<String> = demo_maps(&demo, has_episodes).into_iter().collect();
            maps.sort();
            maps
        };
        assert!(maps(false).is_empty());
        fs::write(&demo, b"\x6d\x03\x01\x02\0").unwrap();
        assert_eq!(maps(false), ["MAP02"]);
        assert_eq!(maps(true), ["E1M2"]);
        fs::write(
            levelstat_path(&demo),
            "MAP03 - 0:32.11 (0:32)  K: 20/20  I: 5/9  S: 1/2\nMAP04 was too hard\n",
        )
        .unwrap();
        assert_eq!(maps(false), ["MAP02", "MAP03"]);
        fs::remove_dir_all(dir).ok();
    }
}
