//! Level names for the warp screen, from the IWAD and the profile's files in load order.
//! A pk3's are not read.

use crustywad::Wad;
use regex::Regex;
use std::{collections::HashMap, fs, path::Path, sync::LazyLock};

/// "level 1: ", "E1M1:  ", "MAP01: ", repeating what the list already shows
static NAME_PREFIX_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*(level\s*\d+|E\d+M\d+|MAP\d+)\s*:\s*").unwrap());
static HUSTR_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:HUSTR_(E\dM\d)|([PT]?)HUSTR_(\d+))$").unwrap());
static UMAPINFO_ENTRY_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)\bmap\s+(\w+)\s*\{([^}]*)\}").unwrap());
static UMAPINFO_LEVELNAME_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)\blevelname\s*=\s*"((?:[^"\\]|\\.)*)""#).unwrap());
/// `map MAP01 "Entryway"`, also with a `{` after it as in ZMAPINFO; `lookup` names don't match
static MAPINFO_ENTRY_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?im)^\s*map\s+(\w+)\s+"((?:[^"\\]|\\.)*)""#).unwrap());
static DEHACKED_TEXT_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^text\s+(\d+)\s+(\d+)").unwrap());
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
            Self::Doom => episodic(&DOOM),
            Self::Doom2 => numbered(&DOOM2),
            Self::Plutonia => numbered(&PLUTONIA),
            Self::Tnt => numbered(&TNT),
            Self::Heretic => episodic(&HERETIC),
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
    let caps = HUSTR_REGEX.captures(key)?;
    if let Some(map) = caps.get(1) {
        return Some(map.as_str().to_string());
    }
    let number: u32 = caps[3].parse().ok()?;
    (&caps[2] == game.hustr_prefix()).then(|| format!("MAP{number:02}"))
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

// Parsers. Names are returned as written, prefixes like "level 1: " included.

/// `(map, levelname)` of each UMAPINFO entry setting one.
fn parse_umapinfo(text: &str) -> Vec<(String, String)> {
    let text = strip_comments(text, false);
    (UMAPINFO_ENTRY_REGEX.captures_iter(&text))
        .filter_map(|entry| {
            let name = UMAPINFO_LEVELNAME_REGEX.captures(&entry[2])?;
            Some((normalize_map(&entry[1]), unescape(&name[1])))
        })
        .collect()
}

/// `(map, name)` from MAPINFO (Hexen's and ZDoom's old format, where `;` starts a comment)
/// or ZMAPINFO. Hexen numbers maps: `map 1` is MAP01.
fn parse_mapinfo(text: &str, semicolon_comments: bool) -> Vec<(String, String)> {
    let text = strip_comments(text, semicolon_comments);
    (MAPINFO_ENTRY_REGEX.captures_iter(&text))
        .map(|entry| (normalize_map(&entry[1]), unescape(&entry[2])))
        .collect()
}

#[derive(Debug, Default, PartialEq)]
struct Dehacked {
    /// BEX `[STRINGS]` entries, e.g. `("HUSTR_1", "level 1: Foo")`, keys uppercased
    strings: Vec<(String, String)>,
    /// `Text` blocks: original text and its replacement
    texts: Vec<(String, String)>,
}

/// A DEHACKED lump or a .deh/.bex patch.
fn parse_dehacked(text: &str) -> Dehacked {
    // Lengths in Text blocks don't count carriage returns
    let text = text.replace('\r', "");
    let mut rest = text.as_str();
    let mut result = Dehacked::default();
    let mut in_strings = false;
    while let Some(line) = next_line(&mut rest) {
        let trimmed = line.trim();
        if let Some(caps) = DEHACKED_TEXT_REGEX.captures(trimmed) {
            in_strings = false;
            // Both texts follow the header line directly and may span lines
            let old = take_chars(&mut rest, caps[1].parse().unwrap_or(0));
            let new = take_chars(&mut rest, caps[2].parse().unwrap_or(0));
            result.texts.push((old.to_string(), new.to_string()));
        } else if trimmed.starts_with('[') {
            in_strings = trimmed.eq_ignore_ascii_case("[strings]");
        } else if in_strings
            && !trimmed.starts_with('#')
            && let Some((key, value)) = trimmed.split_once('=')
        {
            let mut value = value.trim().to_string();
            // A trailing backslash continues the value on the next line
            while let Some(stripped) = value.strip_suffix('\\') {
                value = stripped.to_string();
                match next_line(&mut rest) {
                    Some(next) => value.push_str(next.trim()),
                    None => break,
                }
            }
            let value = value.replace("\\n", " ").trim().to_string();
            result
                .strings
                .push((key.trim().to_ascii_uppercase(), value));
        }
    }
    result
}

fn next_line<'a>(rest: &mut &'a str) -> Option<&'a str> {
    if rest.is_empty() {
        return None;
    }
    let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
    *rest = after;
    Some(line)
}

fn take_chars<'a>(rest: &mut &'a str, count: usize) -> &'a str {
    let end = (rest.char_indices().nth(count)).map_or(rest.len(), |(i, _)| i);
    let (taken, after) = rest.split_at(end);
    *rest = after;
    taken
}

/// Uppercase lump name; Hexen's map numbers become MAPxx.
fn normalize_map(map: &str) -> String {
    match map.parse::<u32>() {
        Ok(number) => format!("MAP{number:02}"),
        Err(_) => map.to_ascii_uppercase(),
    }
}

fn unescape(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (c, chars.clone().next()) {
            ('\\', Some('n')) => {
                chars.next();
                result.push(' ');
            }
            ('\\', Some(next)) => {
                chars.next();
                result.push(next);
            }
            _ => result.push(c),
        }
    }
    result
}

/// Removes `//` and `/* */` comments, and `;` ones too if asked, leaving quoted text alone.
fn strip_comments(text: &str, semicolon: bool) -> String {
    let mut result = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_quotes = false;
    while let Some(c) = chars.next() {
        if in_quotes {
            result.push(c);
            match c {
                '\\' => result.extend(chars.next()),
                '"' => in_quotes = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_quotes = true;
                result.push(c);
            }
            ('/', Some('/')) => skip_line(&mut chars, &mut result),
            (';', _) if semicolon => skip_line(&mut chars, &mut result),
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
                result.push(' ');
            }
            _ => result.push(c),
        }
    }
    result
}

/// Skips to the end of the line, keeping the line break.
fn skip_line(chars: &mut std::iter::Peekable<std::str::Chars>, result: &mut String) {
    for c in chars.by_ref() {
        if c == '\n' {
            result.push('\n');
            break;
        }
    }
}

// Names the stock IWADs don't contain, as the ports have them built in, capitalized for display.

/// Doom and Ultimate Doom, E1M1 to E4M9; DEHACKED keys `HUSTR_E1M1` and on.
#[rustfmt::skip]
const DOOM: [[&str; 9]; 4] = [
    [
        "Hangar", "Nuclear Plant", "Toxin Refinery", "Command Control", "Phobos Lab",
        "Central Processing", "Computer Station", "Phobos Anomaly", "Military Base",
    ],
    [
        "Deimos Anomaly", "Containment Area", "Refinery", "Deimos Lab", "Command Center",
        "Halls of the Damned", "Spawning Vats", "Tower of Babel", "Fortress of Mystery",
    ],
    [
        "Hell Keep", "Slough of Despair", "Pandemonium", "House of Pain", "Unholy Cathedral",
        "Mt. Erebus", "Limbo", "Dis", "Warrens",
    ],
    [
        "Hell Beneath", "Perfect Hatred", "Sever The Wicked", "Unruly Evil", "They Will Repent",
        "Against Thee Wickedly", "And Hell Followed", "Unto The Cruel", "Fear",
    ],
];

/// Doom 2, MAP01 to MAP33 (BFG Edition); DEHACKED keys `HUSTR_1` and on.
#[rustfmt::skip]
const DOOM2: [&str; 33] = [
    "Entryway", "Underhalls", "The Gantlet", "The Focus", "The Waste Tunnels", "The Crusher",
    "Dead Simple", "Tricks and Traps", "The Pit", "Refueling Base", "'O' of Destruction!",
    "The Factory", "Downtown", "The Inmost Dens", "Industrial Zone", "Suburbs", "Tenements",
    "The Courtyard", "The Citadel", "Gotcha!", "Nirvana", "The Catacombs", "Barrels o' Fun",
    "The Chasm", "Bloodfalls", "The Abandoned Mines", "Monster Condo", "The Spirit World",
    "The Living End", "Icon of Sin", "Wolfenstein", "Grosse", "Betray",
];

/// The Plutonia Experiment; DEHACKED keys `PHUSTR_1` and on.
#[rustfmt::skip]
const PLUTONIA: [&str; 32] = [
    "Congo", "Well of Souls", "Aztec", "Caged", "Ghost Town", "Baron's Lair", "Caughtyard", "Realm",
    "Abattoire", "Onslaught", "Hunted", "Speed", "The Crypt", "Genesis", "The Twilight", "The Omen",
    "Compound", "Neurosphere", "NME", "The Death Domain", "Slayer", "Impossible Mission",
    "Tombstone", "The Final Frontier", "The Temple of Darkness", "Bunker", "Anti-Christ",
    "The Sewers", "Odyssey of Noises", "The Gateway of Hell", "Cyberden", "Go 2 It",
];

/// TNT: Evilution; DEHACKED keys `THUSTR_1` and on.
#[rustfmt::skip]
const TNT: [&str; 32] = [
    "System Control", "Human BBQ", "Power Control", "Wormhole", "Hanger", "Open Season", "Prison",
    "Metal", "Stronghold", "Redemption", "Storage Facility", "Crater", "Nukage Processing",
    "Steel Works", "Dead Zone", "Deepest Reaches", "Processing Area", "Mill", "Shipping/Respawning",
    "Central Processing", "Administration Center", "Habitat", "Lunar Mining Project", "Quarry",
    "Baron's Den", "Ballistyx", "Mount Pain", "Heck", "River Styx", "Last Call", "Pharaoh",
    "Caribbean",
];

/// Heretic and Shadow of the Serpent Riders, E1M1 to E5M9.
#[rustfmt::skip]
const HERETIC: [[&str; 9]; 5] = [
    [
        "The Docks", "The Dungeons", "The Gatehouse", "The Guard Tower", "The Citadel",
        "The Cathedral", "The Crypts", "Hell's Maw", "The Graveyard",
    ],
    [
        "The Crater", "The Lava Pits", "The River of Fire", "The Ice Grotto", "The Catacombs",
        "The Labyrinth", "The Great Hall", "The Portals of Chaos", "The Glacier",
    ],
    [
        "The Storehouse", "The Cesspool", "The Confluence", "The Azure Fortress",
        "The Ophidian Lair", "The Halls of Fear", "The Chasm", "D'Sparil's Keep", "The Aquifer",
    ],
    [
        "Catafalque", "Blockhouse", "Ambulatory", "Sepulcher", "Great Stair",
        "Halls of the Apostate", "Ramparts of Perdition", "Shattered Bridge", "Mausoleum",
    ],
    [
        "Ochre Cliffs", "Rapids", "Quay", "Courtyard", "Hydratyr", "Colonnade", "Foetid Manse",
        "Field of Judgement", "Skein of D'Sparil",
    ],
];

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn umapinfo() {
        let text = r#"
            // comment with map MAP99 { levelname = "Nope" }
            MAP MAP01
            {
                levelname = "The \"First\" One"
                label = "MAP01"
                next = "MAP02"
            }
            map e1m1 { /* no name */ music = "D_E1M1" }
            Map MAP02 { LevelName = "Second // not a comment" }
        "#;
        assert_eq!(
            parse_umapinfo(text),
            pairs(&[
                ("MAP01", "The \"First\" One"),
                ("MAP02", "Second // not a comment"),
            ])
        );
    }

    #[test]
    fn mapinfo() {
        let hexen = "; Hexen\nmap 1 \"WINNOWING HALL\"\nwarptrans 1\n;map 2 \"Commented\"\n";
        assert_eq!(
            parse_mapinfo(hexen, true),
            pairs(&[("MAP01", "WINNOWING HALL")])
        );
        let zmapinfo = r#"
            map MAP01 "Entry; with semicolon" {
                next = "MAP02"
            }
            map MAP02 lookup "HUSTR_2"
            map E1M1 "Hangar Redux"
        "#;
        assert_eq!(
            parse_mapinfo(zmapinfo, false),
            pairs(&[("MAP01", "Entry; with semicolon"), ("E1M1", "Hangar Redux")])
        );
    }

    #[test]
    fn dehacked() {
        let text = "Patch File for DeHackEd v3.0\r\n\
            Thing 1 (Player)\r\nHit points = 100\r\n\
            Text 17 10\r\nlevel 1: entrywaylevel 1: X\r\n\
            [STRINGS]\r\n\
            # comment\r\n\
            HUSTR_2 = level 2: Under \\\r\n  Halls\r\n\
            hustr_e1m1 = E1M1: Hangar Two\r\n\
            [PARS]\r\npar 1 30\r\n";
        let parsed = parse_dehacked(text);
        assert_eq!(parsed.texts, pairs(&[("level 1: entryway", "level 1: X")]));
        assert_eq!(
            parsed.strings,
            pairs(&[
                ("HUSTR_2", "level 2: Under Halls"),
                ("HUSTR_E1M1", "E1M1: Hangar Two"),
            ])
        );
    }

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
        let dir = std::env::temp_dir().join(format!("wadkeep-mapnames-{}", std::process::id()));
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
