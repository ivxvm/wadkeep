use log::{info, warn};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

use crate::{State, profile::Profile};

/// Rereads the profile's files after it was edited. An automatic title follows them, made
/// unique with a number, and the profile's screenshot and demo folders follow the title.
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

/// Renames the profile along with its screenshot and demo folders; an empty title makes it
/// automatic. The error tells why the title can't be used.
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
        .map_err(|e| format!("Failed to rename the profile's folders: {e}"))?;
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
    for (kind, parent) in [
        ("Screenshot", &state.screenshot_folder),
        ("Demo", &state.demo_folder),
    ] {
        if is_folder_occupied(parent, old_title, title) {
            return Err(format!("{kind} folder `{title}` already exists"));
        }
    }
    Ok(())
}

/// Numbers repeated titles, as in configs from versions that allowed them. Folders stay as
/// they are, since the profiles shared them.
pub fn number_repeated_titles(profiles: &mut [Profile]) {
    for idx in 0..profiles.len() {
        let title = profiles[idx].display_title().to_string();
        if title.is_empty() || !is_title_taken(&profiles[..idx], None, &title) {
            continue;
        }
        let unique = unique_title(&title, |t| !is_title_taken(profiles, None, t));
        info!("Renamed repeated profile \"{title}\" to \"{unique}\"");
        match &mut profiles[idx].title {
            Some(title) => *title = unique,
            None => profiles[idx].computed_title = unique,
        }
    }
}

/// Expects `computed_title` just computed from the profile's files.
fn set_automatic_title(state: &mut State, idx: usize, old_title: &str) {
    let base = state.profiles[idx].computed_title.clone();
    let moves_folders = owns_title_folders(state, idx, old_title);
    let is_free = |title: &str| {
        let is_blocked = |parent| is_folder_occupied(parent, Some(old_title), title);
        !is_title_taken(&state.profiles, Some(idx), title)
            && (title == old_title
                || !moves_folders
                || ![&state.screenshot_folder, &state.demo_folder]
                    .into_iter()
                    .any(|parent| title_folder_exists(parent, old_title) && is_blocked(parent)))
    };
    // A number stays even when the title without it becomes free
    let title = match is_numbered(old_title, &base) && is_free(old_title) {
        true => old_title.to_string(),
        false => unique_title(&base, is_free),
    };
    if title != old_title
        && let Err(e) = move_title_folders(state, idx, old_title, &title)
    {
        warn!("Failed to rename folders of \"{old_title}\" to \"{title}\": {e}");
    }
    state.profiles[idx].computed_title = title;
}

/// "Doom", or "Doom (2)" and on until `is_free`.
fn unique_title(base: &str, is_free: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|n| match n {
            1 => base.to_string(),
            n => format!("{base} ({n})"),
        })
        .find(|title| is_free(title))
        .expect("some number is free")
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

/// Ignores case, as the folders may be on a case-insensitive filesystem.
fn is_title_taken(profiles: &[Profile], except: Option<usize>, title: &str) -> bool {
    let title = title.to_lowercase();
    (profiles.iter().enumerate())
        .any(|(i, p)| Some(i) != except && p.display_title().to_lowercase() == title)
}

/// Titles such as "a/b", ".." or "/home" would lead elsewhere.
fn is_folder_name(title: &str) -> bool {
    let mut components = Path::new(title).components();
    matches!(components.next(), Some(Component::Normal(_)))
        && components.next().is_none()
        && !title.contains('/')
}

fn title_folder_exists(parent: &str, title: &str) -> bool {
    !parent.is_empty() && Path::new(parent).join(title).exists()
}

/// Whether `parent` has something named `title` other than an empty folder or, when only the
/// case differs, the folder of `old_title` itself.
fn is_folder_occupied(parent: &str, old_title: Option<&str>, title: &str) -> bool {
    if !title_folder_exists(parent, title) {
        return false;
    }
    let path = Path::new(parent).join(title);
    // On a case-insensitive filesystem the old folder is found under the new title as well
    let is_old_folder = old_title.is_some_and(|t| t.to_lowercase() == title.to_lowercase())
        && !fs::read_dir(parent)
            .is_ok_and(|entries| entries.flatten().any(|e| e.file_name() == title));
    if is_old_folder {
        return false;
    }
    fs::read_dir(&path).map_or(true, |mut entries| entries.next().is_some())
}

/// Folders named after a profile never played are left by some other one, e.g. deleted since.
fn owns_title_folders(state: &State, idx: usize, title: &str) -> bool {
    let profile = &state.profiles[idx];
    (profile.last_played.is_some() || !profile.personal_demos.is_empty())
        && is_folder_name(title)
        && !is_title_taken(&state.profiles, Some(idx), title)
}

/// Renames the profile's folders, either all or none, and updates paths of demos in them.
fn move_title_folders(
    state: &mut State,
    idx: usize,
    old_title: &str,
    new_title: &str,
) -> io::Result<()> {
    if !owns_title_folders(state, idx, old_title) {
        return Ok(());
    }
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for parent in [&state.screenshot_folder, &state.demo_folder] {
        if !title_folder_exists(parent, old_title) {
            continue;
        }
        let parent = Path::new(parent);
        let (old, new) = (parent.join(old_title), parent.join(new_title));
        // Fails if `new` exists and isn't empty
        if let Err(e) = fs::rename(&old, &new) {
            for (old, new) in &moved {
                if let Err(e) = fs::rename(new, old) {
                    warn!("Failed to rename {new:?} back to {old:?}: {e}");
                }
            }
            return Err(e);
        }
        moved.push((old, new));
    }
    for (old, new) in &moved {
        info!("Renamed folder {old:?} to {new:?}");
        // Other profiles may list demos from it as well
        for profile in &mut state.profiles {
            let personal = profile.personal_demos.iter_mut().map(|d| &mut d.path);
            for path in personal.chain(&mut profile.external_demos) {
                if let Ok(rest) = Path::new(path.as_str()).strip_prefix(old) {
                    *path = new.join(rest).display().to_string();
                }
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

    /// State with folders in a new temporary one, which the caller removes
    fn state_with_folders(profiles: Vec<Profile>) -> (State, PathBuf) {
        let dir = std::env::temp_dir().join(format!("wadkeep-titles-{}", uuid::Uuid::new_v4()));
        let (shots, demos) = (dir.join("shots"), dir.join("demos"));
        fs::create_dir_all(&shots).unwrap();
        fs::create_dir_all(&demos).unwrap();
        let state = State {
            profiles,
            screenshot_folder: shots.display().to_string(),
            demo_folder: demos.display().to_string(),
            ..Default::default()
        };
        (state, dir)
    }

    fn write(path: PathBuf) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }

    #[test]
    fn rename_moves_folders_or_is_refused() {
        let (mut state, dir) = state_with_folders(vec![titled("Doom"), titled("Heretic")]);
        let demo = |folder: &str| {
            let path = dir.join("demos").join(folder).join("a.lmp");
            path.display().to_string()
        };
        write(dir.join("shots/Doom/a.png"));
        write(dir.join("shots/Shots/b.png"));
        write(dir.join("demos/Doom/a.lmp"));
        write(dir.join("demos/Taken/b.lmp"));
        state.profiles[0].personal_demos.push(Demo {
            path: demo("Doom"),
            recorded_at: Local::now(),
        });
        state.profiles[0].external_demos = vec!["/other/Doom/c.lmp".into()];
        state.profiles[1].external_demos = vec![demo("Doom")];

        for title in ["Taken", "Shots", "HERETIC", "..", "a/b", "/home"] {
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
        let (mut state, dir) = state_with_folders(vec![with_iwad("/g/doom2.wad")]);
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
        assert_eq!(titles(&state), ["Vanilla Heretic (2)"]);
        assert!(dir.join("shots/Vanilla Heretic (2)/a.png").exists());
        assert!(dir.join("shots/Vanilla Heretic/b.png").exists());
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
        number_repeated_titles(&mut state.profiles);
        assert_eq!(titles(&state), ["Doom", "doom (3)", "Doom (4)", "Doom (2)"]);
    }
}
