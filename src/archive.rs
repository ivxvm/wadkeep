use chrono::prelude::*;
use log::info;
use serde::{Deserialize, Serialize};

use crate::{
    State,
    profile::{Profile, work_dir_name},
    titles::{clean_title, is_same_folder_name, move_folder, unique_title},
};

/// Holds work dirs of deleted profiles, beside those of the others
pub const ARCHIVE_FOLDER: &str = "archive";

/// A deleted profile, kept along with its work dir so that it can be restored.
#[derive(Debug, Serialize, Deserialize)]
pub struct ArchivedProfile {
    /// Unique in the archive. Names the work dir there as a title would.
    pub name: String,
    pub archived_at: DateTime<Local>,
    /// Keeps its original title; paths of demos in the work dir lead to the archive
    pub profile: Profile,
}

/// Moves the profile and its work dir to the archive, or leaves both as is on an error. Its
/// screenshot and demo folders are the user's own, so they stay where they are.
pub fn archive_profile(state: &mut State, idx: usize) -> Result<(), String> {
    let Some(profile) = state.profiles.get(idx) else {
        return Ok(());
    };
    let title = profile.display_title().to_string();
    let work_dir = profile.work_dir(&state.profiles_dir);
    let name = unique_title(&clean_title(&title), |name| is_name_free(state, name));
    let archived_work_dir = work_dir
        .with_file_name(ARCHIVE_FOLDER)
        .join(work_dir_name(&name));
    move_folder(state, &work_dir, &archived_work_dir)
        .map_err(|e| format!("Failed to move the profile's folder to the archive: {e}"))?;
    let mut profile = state.profiles.remove(idx);
    profile.legacy_id = None;
    info!("Archived profile \"{title}\" as \"{name}\"");
    state.archived_profiles.push(ArchivedProfile {
        name,
        archived_at: Local::now(),
        profile,
    });
    Ok(())
}

fn is_name_free(state: &State, name: &str) -> bool {
    let archive = state.profiles_dir.join(ARCHIVE_FOLDER);
    !(state.archived_profiles.iter()).any(|a| is_same_folder_name(&a.name, name))
        && !archive.join(work_dir_name(name)).exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demos::Demo;
    use std::{fs, path::Path};

    #[test]
    fn archives_profiles_with_their_work_dirs_only() {
        let dir = std::env::temp_dir().join(format!("wadkeep-archive-{}", std::process::id()));
        let mut state = State {
            screenshot_folder: dir.join("shots").display().to_string(),
            demo_folder: dir.join("demos").display().to_string(),
            profiles_dir: dir.join("profiles"),
            ..Default::default()
        };
        let write = |path: &Path| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"x").unwrap();
        };
        let shot = dir.join("shots/Doom: 1/a.png");
        let demo = dir.join("demos/Doom: 1/a.lmp");
        // As recorded without a demo folder set
        let internal_demo = dir.join("profiles/Doom_ 1/b.lmp");
        let profile = || Profile {
            title: Some("Doom: 1".into()),
            last_played: Some(Local::now()),
            personal_demos: [&demo, &internal_demo]
                .map(|path| Demo {
                    path: path.display().to_string(),
                    recorded_at: Local::now(),
                    levelstat: None,
                })
                .into(),
            ..Default::default()
        };
        write(&shot);
        write(&demo);
        for name in ["Doom: 1", "Doom: 1 (2)"] {
            write(&internal_demo);
            state.profiles.push(profile());
            archive_profile(&mut state, 0).unwrap();
            assert!(state.profiles.is_empty());
            assert!(shot.exists() && demo.exists() && !internal_demo.exists());

            let archived = state.archived_profiles.last().unwrap();
            assert_eq!(archived.name, name);
            assert_eq!(archived.profile.display_title(), "Doom: 1");
            let moved = (dir.join("profiles/archive"))
                .join(work_dir_name(name))
                .join("b.lmp");
            assert!(moved.exists());
            let paths = (archived.profile.personal_demos.iter()).map(|d| Path::new(&d.path));
            assert_eq!(paths.collect::<Vec<_>>(), [&demo, &moved]);
        }

        // A file in place of the archive folder makes moving fail
        fs::remove_dir_all(dir.join("profiles/archive")).unwrap();
        write(&dir.join("profiles/archive"));
        write(&internal_demo);
        state.profiles.push(profile());
        assert!(archive_profile(&mut state, 0).is_err());
        assert_eq!(state.profiles.len(), 1);
        assert_eq!(state.archived_profiles.len(), 2);
        assert!(internal_demo.exists());

        let config = dir.join("config.toml");
        confy::store_path(&config, &state).unwrap();
        let loaded: State = confy::load_path(&config).unwrap();
        assert_eq!(loaded.archived_profiles[1].name, "Doom: 1 (2)");
        fs::remove_dir_all(dir).unwrap();
    }
}
