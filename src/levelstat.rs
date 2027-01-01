use chrono::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path, sync::LazyLock};

/// Written by the port to its cwd, which is the profile's work dir.
const LEVELSTAT_FILE: &str = "levelstat.txt";

static LINE_MAP_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(MAP\d{2,3}|E\dM\d)").unwrap());

/// The port's levelstat output for one session, lines kept verbatim.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LevelstatSession {
    pub started_at: DateTime<Local>,
    pub lines: Vec<String>,
}

/// Woof and Crispy only truncate the file once a level is completed,
/// so a session finishing none would otherwise pick up the previous one's.
pub fn clear_levelstat(work_dir: &Path) -> io::Result<()> {
    match fs::remove_file(work_dir.join(LEVELSTAT_FILE)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// `None` when no level was completed. dsda-doom and PrBoom+ pad columns and end lines with CRLF.
pub fn read_levelstat(
    work_dir: &Path,
    started_at: DateTime<Local>,
) -> io::Result<Option<LevelstatSession>> {
    let text = match fs::read(work_dir.join(LEVELSTAT_FILE)) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let lines: Vec<String> = text
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    Ok((!lines.is_empty()).then_some(LevelstatSession { started_at, lines }))
}

/// Extends `finish_times` with when levels newly listed in the levelstat were finished. Ports
/// write it at each finish, so that's its modified time, if called often enough to see them all.
pub fn note_finish_times(work_dir: &Path, finish_times: &mut Vec<DateTime<Local>>) {
    let modified = || {
        let metadata = fs::metadata(work_dir.join(LEVELSTAT_FILE)).ok()?;
        metadata.modified().ok()
    };
    let Some(time) = modified() else {
        return;
    };
    let Ok(Some(session)) = read_levelstat(work_dir, time.into()) else {
        return;
    };
    // Otherwise written while being read, leaving it unclear which lines the time is of
    if modified() == Some(time) && session.lines.len() > finish_times.len() {
        finish_times.resize(session.lines.len(), time.into());
    }
}

/// The map a levelstat line is about. Ports add an "s" to its name after a secret exit.
pub fn levelstat_map(line: &str) -> Option<&str> {
    let captures = LINE_MAP_REGEX.captures(line)?;
    Some(captures.get(1)?.as_str())
}

/// How many sessions from the latest fit whole in `height` rows, each a date header over
/// its lines. A latest one too tall to fit counts too, as it is shown cut.
pub fn fitting_sessions(sessions: &[LevelstatSession], height: usize) -> usize {
    if height == 0 {
        return 0;
    }
    let mut rows = 0;
    let fitting = (sessions.iter())
        .take_while(|s| {
            rows += 1 + s.lines.len();
            rows <= height
        })
        .count();
    fitting.max(1).min(sessions.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_trimmed_lines_and_clears() {
        let dir = std::env::temp_dir().join(format!("wadkeep-levelstat-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let now = Local::now();
        assert!(read_levelstat(&dir, now).unwrap().is_none());
        fs::write(
            dir.join(LEVELSTAT_FILE),
            "MAP01 -  0:32.11 ( 0:32)  K: 20/20   I:  5/9   S: 1/2 \r\n\
             MAP02s - 12:05.97 (12:37)  K: 85/112  I: 30/31  S: 3/3 \r\n",
        )
        .unwrap();
        let session = read_levelstat(&dir, now).unwrap().unwrap();
        assert_eq!(
            session.lines,
            [
                "MAP01 -  0:32.11 ( 0:32)  K: 20/20   I:  5/9   S: 1/2",
                "MAP02s - 12:05.97 (12:37)  K: 85/112  I: 30/31  S: 3/3",
            ]
        );
        clear_levelstat(&dir).unwrap();
        clear_levelstat(&dir).unwrap();
        assert!(read_levelstat(&dir, now).unwrap().is_none());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn notes_finish_times() {
        let dir = std::env::temp_dir().join(format!("wadkeep-finishes-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let at = |minute| Local.with_ymd_and_hms(2026, 12, 18, 14, minute, 0).unwrap();
        let write = |text: &str, minute| {
            fs::write(dir.join(LEVELSTAT_FILE), text).unwrap();
            let mut options = fs::File::options();
            let file = options.append(true).open(dir.join(LEVELSTAT_FILE));
            file.unwrap().set_modified(at(minute).into()).unwrap();
        };
        let mut times = Vec::new();
        note_finish_times(&dir, &mut times);
        assert!(times.is_empty());
        write("MAP01\n", 1);
        note_finish_times(&dir, &mut times);
        note_finish_times(&dir, &mut times);
        assert_eq!(times, [at(1)]);
        // Rewritten whole by dsda-doom, so it can be seen empty
        write("", 5);
        note_finish_times(&dir, &mut times);
        write("MAP01\r\nMAP02\r\n", 5);
        note_finish_times(&dir, &mut times);
        assert_eq!(times, [at(1), at(5)]);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn fits_whole_sessions_from_the_latest() {
        let session = |lines: usize| LevelstatSession {
            started_at: Local::now(),
            lines: vec![String::new(); lines],
        };
        let sessions = [session(2), session(0), session(5)];
        assert_eq!(fitting_sessions(&sessions, 3), 1);
        assert_eq!(fitting_sessions(&sessions, 8), 2);
        assert_eq!(fitting_sessions(&sessions, 10), 3);
        assert_eq!(fitting_sessions(&sessions, 1), 1);
        assert_eq!(fitting_sessions(&sessions, 0), 0);
        assert_eq!(fitting_sessions(&[], 4), 0);
    }

    #[test]
    fn maps_of_lines() {
        assert_eq!(levelstat_map("MAP01 - 0:07.29 (0:07)"), Some("MAP01"));
        assert_eq!(levelstat_map("E1M3s - 0:07.29 (0:07)"), Some("E1M3"));
        assert_eq!(levelstat_map("garbage"), None);
    }
}
