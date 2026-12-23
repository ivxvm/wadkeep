//! What an IWAD's file name says about the game.

use std::path::Path;

/// The game an IWAD is for, or the one it's based on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Game {
    Doom,
    Doom2,
    Plutonia,
    Tnt,
    Chex,
    Heretic,
    Hexen,
    Strife,
    Other,
}

pub fn iwad_game(iwad: &str) -> Game {
    match iwad_stem(iwad).as_str() {
        "doom" | "doomu" | "doom1" | "bfgdoom" | "freedoom1" => Game::Doom,
        "doom2" | "doom2f" | "bfgdoom2" | "freedoom2" | "freedm" => Game::Doom2,
        "plutonia" => Game::Plutonia,
        "tnt" => Game::Tnt,
        "chex" => Game::Chex,
        // Also named like "heretic1", "strife1" or with a version
        stem if stem.starts_with("heretic") => Game::Heretic,
        stem if stem.starts_with("hexen") => Game::Hexen,
        stem if stem.starts_with("strife") => Game::Strife,
        _ => Game::Other,
    }
}

/// Whether the ports have the IWAD's level names and par times built in.
pub fn has_builtin_names(iwad: &str) -> bool {
    match iwad_game(iwad) {
        Game::Doom | Game::Doom2 => {
            !["freedoom1", "freedoom2", "freedm"].contains(&iwad_stem(iwad).as_str())
        }
        Game::Plutonia | Game::Tnt => true,
        Game::Heretic => ["heretic", "heretic1"].contains(&iwad_stem(iwad).as_str()),
        Game::Chex | Game::Hexen | Game::Strife | Game::Other => false,
    }
}

/// More specific than `iwad_game`, `None` for an unknown one.
pub fn iwad_title(iwad: &str) -> Option<&'static str> {
    Some(match iwad_stem(iwad).as_str() {
        "doom" | "doomu" => "Doom",
        "doom1" => "Doom Shareware",
        "bfgdoom" => "Doom BFG Edition",
        "doom2" => "Doom 2",
        "doom2f" => "Doom 2 French",
        "bfgdoom2" => "Doom 2 BFG Edition",
        "tnt" => "TNT: Evilution",
        "plutonia" => "Plutonia",
        "heretic" => "Heretic",
        "heretic1" => "Heretic Shareware",
        "hexen" => "Hexen",
        "strife1" => "Strife",
        "chex" => "Chex Quest",
        "freedoom1" => "Freedoom Phase 1",
        "freedoom2" => "Freedoom Phase 2",
        "freedm" => "FreeDM",
        "hacx" => "Hacx",
        _ => return None,
    })
}

fn iwad_stem(iwad: &str) -> String {
    (Path::new(iwad).file_stem())
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use crate::{
        complevel::{Complevel, complevel_arg, has_fixed_complevel},
        maptexts::read_map_texts,
        profile::Profile,
        warp::skill_name,
    };

    #[test]
    fn what_iwad_names_decide() {
        let doom_skill = Some("I'm too young to die");
        let heretic_skill = Some("Thou needeth a wet-nurse");
        for (iwad, title, complevel, is_complevel_fixed, skill, first_map) in [
            ("doom", "Doom", "3", false, doom_skill, Some("Hangar")),
            ("DOOMU", "Doom", "3", false, doom_skill, Some("Hangar")),
            (
                "doom1",
                "Doom Shareware",
                "3",
                false,
                doom_skill,
                Some("Hangar"),
            ),
            (
                "bfgdoom",
                "Doom BFG Edition",
                "3",
                false,
                doom_skill,
                Some("Hangar"),
            ),
            ("Doom2", "Doom 2", "2", false, doom_skill, Some("Entryway")),
            (
                "doom2f",
                "Doom 2 French",
                "2",
                false,
                doom_skill,
                Some("Entryway"),
            ),
            (
                "bfgdoom2",
                "Doom 2 BFG Edition",
                "2",
                false,
                doom_skill,
                Some("Entryway"),
            ),
            (
                "tnt",
                "TNT: Evilution",
                "4",
                false,
                doom_skill,
                Some("System Control"),
            ),
            (
                "plutonia",
                "Plutonia",
                "4",
                false,
                doom_skill,
                Some("Congo"),
            ),
            (
                "freedoom1",
                "Freedoom Phase 1",
                "3",
                false,
                doom_skill,
                None,
            ),
            (
                "freedoom2",
                "Freedoom Phase 2",
                "2",
                false,
                doom_skill,
                None,
            ),
            ("freedm", "FreeDM", "2", false, doom_skill, None),
            ("chex", "Chex Quest", "3", false, doom_skill, None),
            ("hacx", "Hacx", "2", false, doom_skill, None),
            (
                "HERETIC",
                "Heretic",
                "2",
                true,
                heretic_skill,
                Some("The Docks"),
            ),
            (
                "heretic1",
                "Heretic Shareware",
                "2",
                true,
                heretic_skill,
                Some("The Docks"),
            ),
            ("heretic-v13", "heretic-v13", "2", true, heretic_skill, None),
            ("hexen", "Hexen", "2", true, None, None),
            ("Hexen-1.1", "Hexen-1.1", "2", true, None, None),
            ("strife1", "Strife", "2", false, None, None),
            ("strife0", "strife0", "2", false, None, None),
            ("My Game", "My Game", "2", false, doom_skill, None),
        ] {
            let path = format!("/missing/{iwad}.wad");
            let mut profile = Profile {
                iwad: Some(path.clone()),
                ..Default::default()
            };
            profile.invalidate();
            assert_eq!(profile.computed_title, format!("Vanilla {title}"));
            assert_eq!(
                complevel_arg(Complevel::Vanilla, &path),
                complevel,
                "{iwad}"
            );
            assert_eq!(has_fixed_complevel(&path), is_complevel_fixed, "{iwad}");
            assert_eq!(skill_name(1, Some(&path)), skill, "{iwad}");
            let names = read_map_texts(Some(&path), &[]).names;
            let name = names.get("MAP01").or(names.get("E1M1"));
            assert_eq!(name.map(String::as_str), first_map, "{iwad}");
        }
    }
}
