use log::{info, warn};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

use crate::{
    State,
    archive::ARCHIVE_FOLDER,
    profile::{Profile, work_dir_name},
};

/// Leaves room for a number within the usual limit of 255
const MAX_AUTOMATIC_TITLE_BYTES: usize = 240;
const MAX_TITLE_BYTES: usize = 255;

/// Rereads the profile's files after it was edited. An automatic title follows them, made
/// unique with a number, and the profile's folders follow the title.
pub fn refresh_profile(state: &mut State, idx: usize) {
    let Some(profile) = state.profiles.get_mut(idx) else {
        return;
    };
    let old_title = profile.display_title().to_string();
    profile.invalidate();
    if profile.title.is_none() {
        set_automatic_title(state, idx, &old_title);
    }
}

/// Rereads the profile's files without changing its title, which could otherwise change just
/// because a file is temporarily missing.
pub fn load_profile_files(state: &mut State, idx: usize) {
    let Some(profile) = state.profiles.get_mut(idx) else {
        return;
    };
    if profile.computed_title.is_empty() {
        refresh_profile(state, idx);
        return;
    }
    let title = profile.computed_title.clone();
    profile.invalidate();
    profile.computed_title = title;
}

/// Renames the profile along with its folders; an empty title makes it automatic. The
/// error tells why the title can't be used.
pub fn rename_profile(state: &mut State, idx: usize, title: &str) -> Result<(), String> {
    let title = title.trim();
    let Some(profile) = state.profiles.get_mut(idx) else {
        return Ok(());
    };
    let old_title = profile.display_title().to_string();
    if title == old_title {
        return Ok(());
    }
    if title.is_empty() {
        profile.title = None;
        profile.invalidate();
        set_automatic_title(state, idx, &old_title);
        return Ok(());
    }
    check_title(state, Some(idx), title)?;
    move_title_folders(state, idx, &old_title, title)
        .map_err(|e| format!("Failed to rename the profile's folder: {e}"))?;
    state.profiles[idx].set_title(title);
    Ok(())
}

/// Whether `title` can be given to the profile at `idx`, or to a new one if `None`.
pub fn check_title(state: &State, idx: Option<usize>, title: &str) -> Result<(), String> {
    if !is_folder_name(title) {
        return Err(format!("`{title}` can't be used as a folder name"));
    }
    if is_title_taken(&state.profiles, idx, title) {
        return Err(format!("Profile `{title}` already exists"));
    }
    let old_title = idx.map(|i| state.profiles[i].display_title());
    if is_work_dir_occupied(state, old_title, title) {
        let dir = state.profiles_dir.join(work_dir_name(title));
        return Err(format!("Folder `{}` already exists", dir.display()));
    }
    Ok(())
}

/// Brings profiles saved by earlier versions to unique titles usable as folder names, and names
/// their work dirs after them. Returns whether there's something to save.
pub fn upgrade_profiles(state: &mut State) -> bool {
    let mut is_changed = fix_titles(&mut state.profiles);
    for idx in 0..state.profiles.len() {
        if state.profiles[idx].display_title().is_empty() {
            state.profiles[idx].title = None;
            refresh_profile(state, idx);
            is_changed = true;
        }
    }
    for idx in 0..state.profiles.len() {
        let profile = &state.profiles[idx];
        if profile.legacy_id.is_none() {
            continue;
        }
        let old = profile.work_dir(&state.profiles_dir);
        let new = (state.profiles_dir).join(work_dir_name(profile.display_title()));
        match move_folder(state, &old, &new) {
            Ok(()) => {
                state.profiles[idx].legacy_id = None;
                is_changed = true;
            }
            Err(e) => warn!("Failed to rename {old:?} after its profile, leaving it as is: {e}"),
        }
    }
    is_changed
}

/// Numbers repeated titles and replaces ones unusable as folder names. Screenshot and demo
/// folders stay as they are, since the profiles shared them.
fn fix_titles(profiles: &mut [Profile]) -> bool {
    let mut is_changed = false;
    for idx in 0..profiles.len() {
        let title = profiles[idx].display_title().to_string();
        if title.is_empty()
            || (is_folder_name(&title) && !is_title_taken(&profiles[..idx], None, &title))
        {
            continue;
        }
        let unique = unique_title(&clean_title(&title), |t| {
            is_folder_name(t) && !is_title_taken(profiles, Some(idx), t)
        });
        info!("Renamed profile \"{title}\" to \"{unique}\"");
        match &mut profiles[idx].title {
            Some(title) => *title = unique,
            None => profiles[idx].computed_title = unique,
        }
        is_changed = true;
    }
    is_changed
}

/// Expects `computed_title` just computed from the profile's files.
fn set_automatic_title(state: &mut State, idx: usize, old_title: &str) {
    let base = clean_title(&state.profiles[idx].computed_title);
    let is_free = |title: &str| {
        is_folder_name(title)
            && !is_title_taken(&state.profiles, Some(idx), title)
            && !is_work_dir_occupied(state, Some(old_title), title)
    };
    // A number stays even when the title without it becomes free
    let title = match is_numbered(old_title, &base) && is_free(old_title) {
        true => old_title.to_string(),
        false => unique_title(&base, is_free),
    };
    if title != old_title
        && let Err(e) = move_title_folders(state, idx, old_title, &title)
    {
        // Keeping the title keeps the profile's saves
        warn!("Failed to rename folder of \"{old_title}\" to \"{title}\": {e}");
        state.profiles[idx].computed_title = old_title.to_string();
        return;
    }
    state.profiles[idx].computed_title = title;
}

/// "Doom", or "Doom (2)" and on until `is_free`.
pub fn unique_title(base: &str, is_free: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|n| match n {
            1 => base.to_string(),
            n => format!("{base} ({n})"),
        })
        .find(|title| is_free(title))
        .expect("some number is free")
}

/// Makes `title` usable as a folder name, other than the reserved one, even with a number added.
pub fn clean_title(title: &str) -> String {
    let mut title = title.replace('/', "_");
    title.truncate(title.floor_char_boundary(MAX_AUTOMATIC_TITLE_BYTES));
    match title.as_str() {
        "" | "." | ".." => "_".into(),
        _ => title,
    }
}

/// Whether `title` is one of those `unique_title` gives for `base`.
fn is_numbered(title: &str, base: &str) -> bool {
    match title.strip_prefix(base) {
        Some("") => true,
        Some(rest) => (rest.strip_prefix(" (").and_then(|r| r.strip_suffix(')')))
            .is_some_and(|n| n.parse::<usize>().is_ok()),
        None => false,
    }
}

/// Compares names of work dirs, which can be the same for different titles, ignoring case, as
/// the folders may be on a case-insensitive filesystem.
fn is_title_taken(profiles: &[Profile], except: Option<usize>, title: &str) -> bool {
    (profiles.iter().enumerate())
        .any(|(i, p)| Some(i) != except && is_same_folder_name(p.display_title(), title))
}

pub fn is_same_folder_name(a: &str, b: &str) -> bool {
    work_dir_name(a).to_lowercase() == work_dir_name(b).to_lowercase()
}

/// Titles such as "a/b", ".." or "/home" would lead elsewhere, and the archive's is reserved.
fn is_folder_name(title: &str) -> bool {
    let mut components = Path::new(title).components();
    matches!(components.next(), Some(Component::Normal(_)))
        && components.next().is_none()
        && !title.contains('/')
        && title.len() <= MAX_TITLE_BYTES
        && !is_same_folder_name(title, ARCHIVE_FOLDER)
}

/// Whether the work dir `title` would have holds something, which is left by some other profile,
/// whose saves this one would get.
fn is_work_dir_occupied(state: &State, old_title: Option<&str>, title: &str) -> bool {
    let name = work_dir_name(title);
    let path = state.profiles_dir.join(&name);
    let old_name = old_title.map(work_dir_name);
    if state.profiles_dir.as_os_str().is_empty()
        || old_name.as_ref() == Some(&name)
        || !path.exists()
    {
        return false;
    }
    // On a case-insensitive filesystem the old dir is found under the new name as well
    let is_old_dir = old_name.is_some_and(|n| n.to_lowercase() == name.to_lowercase())
        && !fs::read_dir(&state.profiles_dir)
            .is_ok_and(|entries| entries.flatten().any(|e| e.file_name() == *name));
    !is_old_dir && fs::read_dir(&path).map_or(true, |mut entries| entries.next().is_some())
}

/// Screenshot and demo folders of the profile, whether they exist or not.
fn title_folders(state: &State, idx: usize, title: &str) -> Vec<PathBuf> {
    if !owns_title_folders(state, idx, title) {
        return Vec::new();
    }
    [&state.screenshot_folder, &state.demo_folder]
        .into_iter()
        .filter(|parent| !parent.is_empty())
        .map(|parent| Path::new(parent).join(title))
        .collect()
}

/// Folders named after a profile never played are left by some other one, e.g. deleted since.
fn owns_title_folders(state: &State, idx: usize, title: &str) -> bool {
    let profile = &state.profiles[idx];
    (profile.last_played.is_some() || !profile.personal_demos.is_empty())
        && is_folder_name(title)
        && !is_title_taken(&state.profiles, Some(idx), title)
}

/// Renames the profile's work dir, then its screenshot and demo folders. Those stay as they are if
/// the new name is occupied or renaming fails. `old_title` is given apart, as the profile may have
/// lost it already.
fn move_title_folders(
    state: &mut State,
    idx: usize,
    old_title: &str,
    new_title: &str,
) -> io::Result<()> {
    // A new profile has no title, and one with a legacy id has its work dir named after that
    if !old_title.is_empty() && state.profiles[idx].legacy_id.is_none() {
        let work_dir = |title| state.profiles_dir.join(work_dir_name(title));
        move_folder(state, &work_dir(old_title), &work_dir(new_title))?;
    }
    for old in title_folders(state, idx, old_title) {
        let new = old.with_file_name(new_title);
        if let Err(e) = move_folder(state, &old, &new) {
            warn!("Failed to rename {old:?} to {new:?}, leaving it as is: {e}");
        }
    }
    Ok(())
}

/// Renames the folder, if it exists, and updates paths of demos in it. Fails if `new` exists and
/// isn't empty.
pub fn move_folder(state: &mut State, old: &Path, new: &Path) -> io::Result<()> {
    if old == new || !old.exists() {
        return Ok(());
    }
    fs::create_dir_all(new.parent().unwrap_or(Path::new("")))?;
    fs::rename(old, new)?;
    info!("Renamed folder {old:?} to {new:?}");
    // Other profiles may list demos from it as well
    let archived = state.archived_profiles.iter_mut().map(|a| &mut a.profile);
    for profile in state.profiles.iter_mut().chain(archived) {
        let personal = profile.personal_demos.iter_mut().map(|d| &mut d.path);
        for path in personal.chain(&mut profile.external_demos) {
            if let Ok(rest) = Path::new(path.as_str()).strip_prefix(old) {
                *path = new.join(rest).display().to_string();
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demos::Demo;
    use chrono::Local;

    fn titled(title: &str) -> Profile {
        Profile {
            title: Some(title.into()),
            ..Default::default()
        }
    }

    fn with_iwad(iwad: &str) -> Profile {
        Profile {
            iwad: Some(iwad.into()),
            ..Default::default()
        }
    }

    fn titles(state: &State) -> Vec<&str> {
        state.profiles.iter().map(Profile::display_title).collect()
    }

    /// State with folders in a new temporary one, which the caller removes. Tests run in parallel,
    /// so each needs its own `name`.
    fn state_with_folders(name: &str, profiles: Vec<Profile>) -> (State, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("wadkeep-titles-{name}-{}", std::process::id()));
        let (shots, demos) = (dir.join("shots"), dir.join("demos"));
        fs::create_dir_all(&shots).unwrap();
        fs::create_dir_all(&demos).unwrap();
        let state = State {
            profiles,
            screenshot_folder: shots.display().to_string(),
            demo_folder: demos.display().to_string(),
            profiles_dir: dir.join("profiles"),
            ..Default::default()
        };
        (state, dir)
    }

    fn write(path: PathBuf) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }

    #[test]
    fn rename_moves_folders() {
        let (mut state, dir) =
            state_with_folders("rename", vec![titled("Doom"), titled("Heretic")]);
        let demo = |folder: &str| {
            let path = dir.join("demos").join(folder).join("a.lmp");
            path.display().to_string()
        };
        write(dir.join("shots/Doom/a.png"));
        write(dir.join("demos/Doom/a.lmp"));
        write(dir.join("demos/Taken/b.lmp"));
        state.profiles[0].personal_demos.push(Demo {
            path: demo("Doom"),
            recorded_at: Local::now(),
            levelstat: None,
        });
        state.profiles[0].external_demos = vec!["/other/Doom/c.lmp".into()];
        state.profiles[1].external_demos = vec![demo("Doom")];

        for title in ["HERETIC", "..", "a/b", "/home"] {
            assert!(rename_profile(&mut state, 0, title).is_err(), "{title}");
            assert_eq!(titles(&state), ["Doom", "Heretic"]);
            assert!(dir.join("shots/Doom/a.png").exists(), "{title}");
            assert!(dir.join("demos/Doom/a.lmp").exists(), "{title}");
        }

        rename_profile(&mut state, 0, " Doom 2 ").unwrap();
        assert_eq!(titles(&state), ["Doom 2", "Heretic"]);
        assert!(dir.join("shots/Doom 2/a.png").exists() && !dir.join("shots/Doom").exists());
        assert!(dir.join("demos/Doom 2/a.lmp").exists() && !dir.join("demos/Doom").exists());
        assert_eq!(state.profiles[0].personal_demos[0].path, demo("Doom 2"));
        assert_eq!(state.profiles[0].external_demos[0], "/other/Doom/c.lmp");
        assert_eq!(state.profiles[1].external_demos[0], demo("Doom 2"));

        rename_profile(&mut state, 0, "DOOM 2").unwrap();
        assert!(dir.join("demos/DOOM 2/a.lmp").exists());

        // An occupied demo folder doesn't prevent renaming, and both are left as they are
        rename_profile(&mut state, 0, "Taken").unwrap();
        assert_eq!(titles(&state), ["Taken", "Heretic"]);
        assert!(dir.join("shots/Taken/a.png").exists());
        assert!(dir.join("demos/DOOM 2/a.lmp").exists() && dir.join("demos/Taken/b.lmp").exists());
        assert_eq!(state.profiles[0].personal_demos[0].path, demo("DOOM 2"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn automatic_titles_are_unique_and_stable() {
        let iwad = "/g/doom2.wad";
        let mut state = State {
            profiles: vec![with_iwad(iwad), with_iwad(iwad), with_iwad(iwad)],
            ..Default::default()
        };
        for idx in 0..3 {
            refresh_profile(&mut state, idx);
        }
        let numbered = ["Vanilla Doom 2", "Vanilla Doom 2 (2)", "Vanilla Doom 2 (3)"];
        assert_eq!(titles(&state), numbered);
        state.profiles.remove(0);
        refresh_profile(&mut state, 0);
        load_profile_files(&mut state, 1);
        assert_eq!(titles(&state), numbered[1..]);

        assert!(rename_profile(&mut state, 0, numbered[2]).is_err());
        rename_profile(&mut state, 0, "Custom").unwrap();
        rename_profile(&mut state, 0, "").unwrap();
        assert_eq!(titles(&state), [numbered[0], numbered[2]]);
    }

    #[test]
    fn folders_follow_automatic_titles() {
        let (mut state, dir) = state_with_folders("automatic", vec![with_iwad("/g/doom2.wad")]);
        refresh_profile(&mut state, 0);
        write(dir.join("shots/Vanilla Doom 2/a.png"));
        write(dir.join("shots/Vanilla Heretic/b.png"));

        // Never played, so the folder is another profile's
        state.profiles[0].iwad = Some("/g/tnt.wad".into());
        refresh_profile(&mut state, 0);
        assert_eq!(titles(&state), ["Vanilla TNT: Evilution"]);
        assert!(dir.join("shots/Vanilla Doom 2/a.png").exists());

        state.profiles[0].iwad = Some("/g/doom2.wad".into());
        refresh_profile(&mut state, 0);
        state.profiles[0].last_played = Some(Local::now());
        state.profiles[0].iwad = Some("/g/heretic.wad".into());
        refresh_profile(&mut state, 0);
        assert_eq!(titles(&state), ["Vanilla Heretic"]);
        assert!(dir.join("shots/Vanilla Doom 2/a.png").exists());
        assert!(dir.join("shots/Vanilla Heretic/b.png").exists());

        state.profiles[0].iwad = Some("/g/hexen.wad".into());
        refresh_profile(&mut state, 0);
        assert!(dir.join("shots/Vanilla Hexen/b.png").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn repeated_titles_get_numbers() {
        let mut automatic = Profile::default();
        automatic.computed_title = "Doom".into();
        let mut state = State {
            profiles: vec![
                titled("Doom"),
                titled("doom"),
                automatic,
                titled("Doom (2)"),
            ],
            ..Default::default()
        };
        assert!(fix_titles(&mut state.profiles));
        assert_eq!(titles(&state), ["Doom", "doom (3)", "Doom (4)", "Doom (2)"]);
        assert!(!fix_titles(&mut state.profiles));
    }

    #[test]
    fn unusable_titles_are_replaced() {
        let long = "é".repeat(200);
        let mut profiles = ["a/b", "a_b", "..", "Archive", &long].map(titled);
        assert!(fix_titles(&mut profiles));
        let long = "é".repeat(120);
        let expected = ["a_b (2)", "a_b", "_", "Archive (2)", &long];
        assert_eq!(profiles.each_ref().map(Profile::display_title), expected);
        assert!(!fix_titles(&mut profiles));
    }

    #[test]
    fn work_dirs_follow_titles() {
        let (mut state, dir) = state_with_folders("work-dirs", vec![with_iwad("/g/tnt.wad")]);
        let save = |name: &str| dir.join("profiles").join(name).join("a.dsg");
        refresh_profile(&mut state, 0);
        write(save("Vanilla TNT_ Evilution"));
        write(save("Vanilla Doom 2"));

        // Another's saves are neither taken over nor replaced
        state.profiles[0].iwad = Some("/g/doom2.wad".into());
        refresh_profile(&mut state, 0);
        assert_eq!(titles(&state), ["Vanilla Doom 2 (2)"]);
        assert!(save("Vanilla Doom 2 (2)").exists() && save("Vanilla Doom 2").exists());
        assert!(rename_profile(&mut state, 0, "Vanilla Doom 2").is_err());
        assert!(rename_profile(&mut state, 0, "archive").is_err());

        rename_profile(&mut state, 0, "Why?").unwrap();
        rename_profile(&mut state, 0, "Why:").unwrap();
        assert_eq!(titles(&state), ["Why:"]);
        assert!(save("Why_").exists());
        assert!(state.profiles[0].work_dir(&state.profiles_dir).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn legacy_work_dirs_are_renamed() {
        let mut profiles = ["Doom", "Heretic", "Hexen"].map(titled);
        for (profile, id) in profiles.iter_mut().zip(["id0", "id1", "id2"]) {
            profile.legacy_id = Some(id.into());
        }
        let (mut state, dir) = state_with_folders("legacy", profiles.into());
        let save = |name: &str| dir.join("profiles").join(name).join("a.lmp");
        write(save("id0"));
        write(save("id1"));
        write(save("Heretic"));
        state.profiles[0].external_demos = vec![save("id0").display().to_string()];

        assert!(upgrade_profiles(&mut state));
        assert!(save("Doom").exists() && !save("id0").exists());
        assert_eq!(
            state.profiles[0].external_demos[0],
            save("Doom").display().to_string()
        );
        // The name is occupied, so the old one stays in use
        assert!(save("id1").exists());
        let ids = (state.profiles.iter()).map(|p| p.legacy_id.as_deref());
        assert_eq!(ids.collect::<Vec<_>>(), [None, Some("id1"), None]);
        assert!(!upgrade_profiles(&mut state));
        fs::remove_dir_all(dir).unwrap();
    }
}
