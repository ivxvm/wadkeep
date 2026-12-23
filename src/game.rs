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
