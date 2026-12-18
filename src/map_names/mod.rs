//! Level names for the warp screen, from the IWAD and the profile's files in load order.
//! A pk3's are not read.

mod builtin;
mod parsers;

use crustywad::Wad;
use regex::Regex;
use std::{collections::HashMap, fs, path::Path, sync::LazyLock};

use parsers::{Dehacked, parse_dehacked, parse_mapinfo, parse_umapinfo};

/// "level 1: ", "E1M1:  ", "MAP01: ", repeating what the list already shows
static NAME_PREFIX_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*(level\s*\d+|E\d+M\d+|MAP\d+)\s*:\s*").unwrap());
static HUSTR_EPISODE_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^HUSTR_(E\dM\d)$").unwrap());
static HUSTR_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([PT]?)HUSTR_(\d+)$").unwrap());

/// Decides which DEHACKED strings name the maps and which names are built in.
#[derive(Clone, Copy, PartialEq)]
enum Game {
    Doom,
    Doom2,
    Plutonia,
    Tnt,
    Heretic,
    Other,
}

impl Game {
    /// Also whether the IWAD is an original one, whose names are built in rather than in it.
    fn of_iwad(iwad: &str) -> (Self, bool) {
        let stem = Path::new(iwad)
            .file_stem()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        match stem.as_str() {
            "doom" | "doomu" | "doom1" | "bfgdoom" => (Self::Doom, true),
            "doom2" | "doom2f" | "bfgdoom2" => (Self::Doom2, true),
            "plutonia" => (Self::Plutonia, true),
            "tnt" => (Self::Tnt, true),
            "heretic" | "heretic1" => (Self::Heretic, true),
            "freedoom1" => (Self::Doom, false),
            "freedoom2" | "freedm" => (Self::Doom2, false),
            _ => (Self::Other, false),
        }
    }

    /// Prefix of the DEHACKED keys naming MAPxx maps: HUSTR_, PHUSTR_ or THUSTR_.
    fn hustr_prefix(self) -> &'static str {
        match self {
            Self::Plutonia => "P",
            Self::Tnt => "T",
            _ => "",
        }
    }

    /// A built-in name as the ports have it, e.g. "level 7: dead simple" for "Dead Simple".
    fn original_name(self, map: &str, name: &str) -> String {
        match self {
            Self::Doom2 | Self::Plutonia | Self::Tnt => {
                let number = map.trim_start_matches("MAP").trim_start_matches('0');
                format!("level {number}: {}", name.to_lowercase())
            }
            Self::Heretic => format!("{map}:  {}", name.to_uppercase()),
            Self::Doom | Self::Other => format!("{map}: {name}"),
        }
    }

    /// `(map, name)` as the ports have them built in, capitalized for display.
    fn builtin_names(self) -> Vec<(String, &'static str)> {
        let numbered = |names: &'static [&'static str]| {
            (names.iter().enumerate())
                .map(|(i, name)| (format!("MAP{:02}", i + 1), *name))
                .collect()
        };
        let episodic = |episodes: &'static [[&'static str; 9]]| {
            (episodes.iter().enumerate())
                .flat_map(|(e, maps)| {
                    (maps.iter().enumerate())
                        .map(move |(m, name)| (format!("E{}M{}", e + 1, m + 1), *name))
                })
                .collect()
        };
        match self {
            Self::Doom => episodic(&builtin::DOOM),
            Self::Doom2 => numbered(&builtin::DOOM2),
            Self::Plutonia => numbered(&builtin::PLUTONIA),
            Self::Tnt => numbered(&builtin::TNT),
            Self::Heretic => episodic(&builtin::HERETIC),
            Self::Other => Vec::new(),
        }
    }
}

/// Names found in one kind of source, later files overriding earlier ones.
#[derive(Default)]
struct Found {
    umapinfo: HashMap<String, String>,
    zmapinfo: HashMap<String, String>,
    mapinfo: HashMap<String, String>,
    dehacked: HashMap<String, String>,
}

impl Found {
    fn add_dehacked(&mut self, patch: &Dehacked, game: Game) {
        for (key, value) in &patch.strings {
            if let Some(map) = dehacked_key_map(key, game) {
                self.dehacked.insert(map, value.clone());
            }
        }
        // A Text block renames a map by replacing its original name
        let originals: Vec<(String, String)> = (game.builtin_names().into_iter())
            .map(|(map, name)| {
                let original = game.original_name(&map, name);
                (map, original)
            })
            .collect();
        for (old, new) in &patch.texts {
            if let Some((map, _)) = originals.iter().find(|(_, original)| original == old) {
                self.dehacked.insert(map.clone(), new.clone());
            }
        }
    }

    fn add_wad(&mut self, wad: &Wad, game: Game) {
        for lump in wad.lumps() {
            let text = || String::from_utf8_lossy(wad.lump_data(lump)).into_owned();
            match lump.name().to_ascii_uppercase().as_str() {
                "UMAPINFO" => self.umapinfo.extend(parse_umapinfo(&text())),
                "ZMAPINFO" => self.zmapinfo.extend(parse_mapinfo(&text(), false)),
                "MAPINFO" => self.mapinfo.extend(parse_mapinfo(&text(), true)),
                "DEHACKED" => self.add_dehacked(&parse_dehacked(&text()), game),
                _ => {}
            }
        }
    }
}

/// The map a DEHACKED string names, if any.
fn dehacked_key_map(key: &str, game: Game) -> Option<String> {
    if let Some(caps) = HUSTR_EPISODE_REGEX.captures(key) {
        return Some(caps[1].to_string());
    }
    let caps = HUSTR_REGEX.captures(key)?;
    let number: u32 = caps[2].parse().ok()?;
    (&caps[1] == game.hustr_prefix()).then(|| format!("MAP{number:02}"))
}

fn strip_name_prefix(name: &str) -> String {
    let stripped = NAME_PREFIX_REGEX.replace(name, "");
    match stripped.trim() {
        "" => name.trim().to_string(),
        stripped => stripped.to_string(),
    }
}

/// Map lump name to its level name. Taken from UMAPINFO, then ZMAPINFO, MAPINFO, DEHACKED
/// (lumps and .deh/.bex files), and last the names built into the ports for original IWADs,
/// which they also show for maps replaced without a name.
pub fn read_map_names(iwad: Option<&str>, files: &[String]) -> HashMap<String, String> {
    let (game, is_original_iwad) = iwad.map_or((Game::Other, false), Game::of_iwad);
    let mut found = Found::default();
    for path in iwad.into_iter().chain(files.iter().map(String::as_str)) {
        let extension = Path::new(path)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase());
        match extension.as_deref() {
            Some("wad") => {
                if let Ok(wad) = Wad::from_path_mapped(path) {
                    found.add_wad(&wad, game);
                }
            }
            Some("deh" | "bex") => {
                if let Ok(bytes) = fs::read(path) {
                    found.add_dehacked(&parse_dehacked(&String::from_utf8_lossy(&bytes)), game);
                }
            }
            _ => {}
        }
    }
    let builtin = match is_original_iwad {
        true => game.builtin_names(),
        false => Vec::new(),
    };
    let mut names: HashMap<String, String> = builtin
        .into_iter()
        .map(|(map, name)| (map, name.to_string()))
        .collect();
    for source in [
        found.dehacked,
        found.mapinfo,
        found.zmapinfo,
        found.umapinfo,
    ] {
        names.extend(source);
    }
    names
        .into_iter()
        .map(|(map, name)| (map, strip_name_prefix(&name)))
        .filter(|(_, name)| !name.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes() {
        assert_eq!(
            strip_name_prefix("level 15: industrial zone"),
            "industrial zone"
        );
        assert_eq!(strip_name_prefix("E1M1:  THE DOCKS"), "THE DOCKS");
        assert_eq!(strip_name_prefix("MAP01: Foo"), "Foo");
        assert_eq!(strip_name_prefix("Entryway"), "Entryway");
        assert_eq!(strip_name_prefix("level 1: "), "level 1:");
    }

    #[test]
    fn dehacked_keys() {
        assert_eq!(
            dehacked_key_map("HUSTR_7", Game::Doom2).as_deref(),
            Some("MAP07")
        );
        assert_eq!(dehacked_key_map("HUSTR_7", Game::Plutonia), None);
        assert_eq!(
            dehacked_key_map("PHUSTR_7", Game::Plutonia).as_deref(),
            Some("MAP07")
        );
        assert_eq!(
            dehacked_key_map("THUSTR_32", Game::Tnt).as_deref(),
            Some("MAP32")
        );
        assert_eq!(
            dehacked_key_map("HUSTR_E2M3", Game::Doom).as_deref(),
            Some("E2M3")
        );
        assert_eq!(
            dehacked_key_map("HUSTR_E2M3", Game::Other).as_deref(),
            Some("E2M3")
        );
        assert_eq!(dehacked_key_map("QUITMSG", Game::Doom2), None);
    }

    #[test]
    fn priority_and_text_blocks() {
        let dir = std::env::temp_dir().join(format!("idtome-mapnames-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let first = dir.join("first.bex");
        let second = dir.join("second.deh");
        fs::write(
            &first,
            "[STRINGS]\nHUSTR_1 = level 1: Overridden\nHUSTR_2 = level 2: Kept\n",
        )
        .unwrap();
        fs::write(&second, "Text 17 16\nlevel 1: entrywaylevel 1: Lobby\n").unwrap();
        let files = [first, second].map(|p| p.display().to_string());
        let names = read_map_names(Some("/missing/DOOM2.WAD"), &files);
        assert_eq!(names["MAP01"], "Lobby");
        assert_eq!(names["MAP02"], "Kept");
        assert_eq!(names["MAP15"], "Industrial Zone");
        assert_eq!(names["MAP33"], "Betray");

        let freedoom = read_map_names(Some("/missing/freedoom2.wad"), &[]);
        assert!(freedoom.is_empty());
        let heretic = read_map_names(Some("/missing/heretic.wad"), &[]);
        assert_eq!(heretic["E3M8"], "D'Sparil's Keep");
        fs::remove_dir_all(dir).ok();
    }
}
