//! Runs profiles and their sourceports' setup tools, and records the sessions.

use chrono::prelude::*;
use log::{error, info, warn};
use ratatui::DefaultTerminal;
use std::{
    fs, io,
    ops::Add,
    path::Path,
    process::{Child, ExitStatus},
    thread,
    time::{Duration, Instant},
};

use crate::{
    State,
    demos::{
        Demo, TAS_SUFFIX, UNFINISHED_SUFFIX, demo_name, recorded_demos, save_demo_file,
        split_levelstat, write_levelstat,
    },
    helpers::{format_playtime, init_terminal, restore_terminal},
    levelstat::{LevelstatSession, clear_levelstat, note_finish_times, read_levelstat},
    profile::{Launch, Profile, sort_profiles},
    screenshots::*,
    sourceport::Sourceport,
};

/// Shorter sessions (e.g. crashes, quick config checks) leave stats and levelstat untouched,
/// unless they recorded a demo or completed a level.
const MIN_COUNTED_SESSION: Duration = Duration::from_secs(60);
const LEVELSTAT_POLL_INTERVAL: Duration = Duration::from_millis(250);

pub enum Run<'a> {
    Play,
    /// To a map
    Warp(&'a str),
    /// Leaves stats, levelstat and demos untouched
    Playback(&'a str),
}

pub fn run_active_profile(state: &mut State, terminal: &mut DefaultTerminal, run: Run) {
    restore_terminal();
    if let Err(e) = play_profile(state, state.active_profile_idx, run) {
        error!("{e}");
    }
    *terminal = init_terminal();
}

pub fn run_active_profile_setup(state: &mut State, terminal: &mut DefaultTerminal) {
    restore_terminal();
    if let Err(e) = run_profile_setup(state, state.active_profile_idx) {
        error!("{e}");
    }
    *terminal = init_terminal();
}

/// Runs the profile's sourceport setup tool. Expects the terminal free for it.
fn run_profile_setup(state: &State, idx: usize) -> Result<(), String> {
    let Some(profile) = state.profiles.get(idx) else {
        return Err("no profile selected".into());
    };
    let Some(mut cmd) = profile.build_setup_cmd(&state.profiles_dir) else {
        return Err(format!(
            "sourceport of profile `{}` has no setup tool",
            profile.display_title()
        ));
    };
    if profile.ignores_protonpath() {
        warn!("{IGNORED_PROTON_WARNING}");
    }
    info!(
        "Running setup of profile \"{}\": {:?}",
        profile.display_title(),
        cmd
    );
    let work_dir = profile.work_dir(&state.profiles_dir);
    if let Err(e) = fs::create_dir_all(&work_dir) {
        warn!("Failed to create {work_dir:?}: {e}");
    }
    if let Some(setup) = profile.sourceport.as_ref().and_then(Sourceport::setup) {
        setup.ensure_executable();
    }
    let status = cmd
        .spawn()
        .and_then(|mut child| child.wait())
        .map_err(|e| format!("failed to run {:?}: {e}", cmd.get_program()))?;
    if !status.success() {
        warn!("Setup exited with {status}");
    }
    Ok(())
}

pub const IGNORED_PROTON_WARNING: &str =
    "umu-run is set for a flatpak sourceport, launching without it";

pub fn needs_sourceport_and_iwad(title: &str) -> String {
    format!("profile `{title}` needs a sourceport and an IWAD to run")
}

/// Plays the profile, recording a demo on a warp if recording is on, or plays a demo back,
/// then records the session. Expects the terminal free for the port.
pub fn play_profile(state: &mut State, idx: usize, run: Run) -> Result<(), String> {
    let playback_demo = match run {
        Run::Playback(demo) => Some(demo),
        Run::Play | Run::Warp(_) => None,
    };
    let Some(profile) = state.profiles.get_mut(idx) else {
        return Err("no profile selected".into());
    };
    if profile.ignores_protonpath() {
        warn!("{IGNORED_PROTON_WARNING}");
    }
    let started_at = Instant::now();
    let started_at_local = Local::now();
    let record = matches!(run, Run::Warp(_)) && profile.recording && profile.supports_demos();
    let launch = match run {
        Run::Playback(demo) => Launch::Playback { demo },
        Run::Play => Launch::Play,
        Run::Warp(map) => Launch::Warp { map, record },
    };
    let Some(mut cmd) = profile.build_cmd(&state.profiles_dir, true, launch) else {
        return Err(needs_sourceport_and_iwad(profile.display_title()));
    };
    info!(
        "Launching profile \"{}\": {:?}",
        profile.display_title(),
        cmd
    );
    let work_dir = profile.work_dir(&state.profiles_dir);
    // A flatpak's screenshots folder too, as granting a missing one would leave
    // the port unable to save there
    let flatpak_screenshots_dir = match &profile.sourceport {
        Some(sourceport @ Sourceport::Flatpak { .. }) => {
            get_screenshots_folder(sourceport, &work_dir)
        }
        _ => None,
    };
    for dir in std::iter::once(work_dir.clone()).chain(flatpak_screenshots_dir) {
        if let Err(e) = fs::create_dir_all(&dir) {
            warn!("Failed to create {dir:?}: {e}");
        }
    }
    if let Err(e) = clear_levelstat(&work_dir) {
        warn!("Failed to remove previous levelstat in {work_dir:?}: {e}");
    }
    // Left e.g. by a copied commandline; out of the way, they can't be mistaken for this
    // session's, and ports that won't overwrite a demo don't record under another name
    if profile.supports_demos() {
        for (path, modified) in recorded_demos(&work_dir) {
            info!("Found demo {path:?} left from an earlier session, saving it");
            let stem = demo_name(modified);
            save_demo(
                profile,
                &path,
                &stem,
                modified,
                None,
                &work_dir,
                &state.demo_folder,
            );
        }
    }
    if let Some(sourceport) = &profile.sourceport {
        sourceport.ensure_executable();
    }
    let (status, finish_times) = cmd
        .spawn()
        .and_then(|child| wait_noting_finishes(child, &work_dir))
        .map_err(|e| format!("failed to run {:?}: {e}", cmd.get_program()))?;
    let session_playtime = started_at.elapsed();
    let playtime = format_playtime(session_playtime);
    if status.success() {
        info!(
            "Profile \"{}\" exited after {}",
            profile.display_title(),
            playtime
        );
    } else {
        warn!(
            "Profile \"{}\" exited after {} with {}",
            profile.display_title(),
            playtime,
            status
        );
    }
    // `None` if unknown
    let mut finished_lines: Option<Vec<String>> = None;
    if playback_demo.is_none() {
        let levelstat = match read_levelstat(&work_dir, started_at_local) {
            Ok(levelstat) => {
                if profile.supports_levelstat() {
                    let lines = levelstat.as_ref().map(|s| s.lines.clone());
                    finished_lines = Some(lines.unwrap_or_default());
                }
                levelstat
            }
            Err(e) => {
                error!("Failed to read levelstat in {work_dir:?}: {e}");
                None
            }
        };
        let completed_levels = levelstat.is_some();
        if record || completed_levels || session_playtime >= MIN_COUNTED_SESSION {
            profile.last_played = Some(started_at_local);
            profile.last_session_playtime = session_playtime;
            profile.total_playtime = profile.total_playtime.add(session_playtime);
            if profile.supports_levelstat() {
                let session = levelstat.unwrap_or_else(|| LevelstatSession {
                    started_at: started_at_local,
                    lines: Vec::new(),
                });
                info!("Saved levelstat of {} levels", session.lines.len());
                profile.levelstats.insert(0, session);
            }
        } else {
            info!(
                "Session shorter than {} with no levels completed, not counted",
                format_playtime(MIN_COUNTED_SESSION)
            );
        }
    }
    if record {
        // More than one if the level was reloaded, in ports that start a new demo then
        let recorded = recorded_demos(&work_dir);
        if recorded.is_empty() {
            warn!("No demo recorded in {work_dir:?}");
        }
        let session_stem = demo_name(started_at_local);
        let split = finished_lines.map(|lines| split_levelstat(&lines, &finish_times, &recorded));
        for (attempt, (path, _)) in recorded.iter().enumerate() {
            let levelstat = split.as_ref().map(|s| s[attempt].clone());
            let mut stem = match recorded.len() {
                1 => session_stem.clone(),
                _ => format!("{session_stem}, attempt {}", attempt + 1),
            };
            if profile.records_tas() {
                stem.push_str(TAS_SUFFIX);
            }
            if levelstat.as_ref().is_some_and(Vec::is_empty) {
                stem.push_str(UNFINISHED_SUFFIX);
            }
            save_demo(
                profile,
                path,
                &stem,
                started_at_local,
                levelstat,
                &work_dir,
                &state.demo_folder,
            );
        }
    }
    if !state.screenshot_folder.is_empty() {
        let target_folder = Path::new(&state.screenshot_folder).join(profile.display_title());
        match (profile.sourceport.as_ref()).and_then(|sp| get_screenshots_folder(sp, &work_dir)) {
            Some(screenshots_folder) => {
                if let Err(e) =
                    move_screenshots(&screenshots_folder, &target_folder, started_at_local)
                {
                    error!(
                        "Failed to move screenshots from {:?} to {:?}: {}",
                        screenshots_folder, target_folder, e
                    );
                }
            }
            None => warn!(
                "Screenshots folder unknown for profile \"{}\", skipping screenshot transfer",
                profile.display_title()
            ),
        }
    }
    sort_profiles(state);
    Ok(())
}

/// Waits for the port to exit, returning also when each level in its levelstat was finished.
fn wait_noting_finishes(
    mut child: Child,
    work_dir: &Path,
) -> io::Result<(ExitStatus, Vec<DateTime<Local>>)> {
    let mut finish_times = Vec::new();
    loop {
        // Checked first, so that the last look at the levelstat is after the exit
        let status = child.try_wait()?;
        note_finish_times(work_dir, &mut finish_times);
        if let Some(status) = status {
            return Ok((status, finish_times));
        }
        thread::sleep(LEVELSTAT_POLL_INTERVAL);
    }
}

/// Saves the demo at `path` as a personal demo of `profile` named `stem`, in `demo_folder`
/// if set, else in `work_dir`. Its `levelstat`, if any, is saved beside it.
fn save_demo(
    profile: &mut Profile,
    path: &Path,
    stem: &str,
    recorded_at: DateTime<Local>,
    levelstat: Option<Vec<String>>,
    work_dir: &Path,
    demo_folder: &str,
) {
    let target_dir = match demo_folder {
        "" => work_dir.to_path_buf(),
        folder => Path::new(folder).join(profile.display_title()),
    };
    let saved = match save_demo_file(path, &target_dir, stem) {
        Ok(saved) => saved,
        Err(e) => {
            error!("Failed to save demo {path:?} to {target_dir:?}: {e}");
            return;
        }
    };
    info!("Saved demo {saved:?}");
    if let Some(lines) = levelstat.as_ref().filter(|l| !l.is_empty())
        && let Err(e) = write_levelstat(&saved, lines)
    {
        error!("Failed to save levelstat beside demo {saved:?}: {e}");
    }
    profile.personal_demos.push(Demo {
        path: saved.display().to_string(),
        recorded_at,
        levelstat,
    });
}
