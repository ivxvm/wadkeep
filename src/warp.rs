use crustywad::Wad;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

use crate::{
    complevel::Complevel,
    game::{Game, iwad_game},
    helpers::natural_cmp,
    maptexts::is_wad,
    pk3::{is_pk3, open_pk3, pk3_maps},
};

static MAP_LUMP_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(MAP\d\d|MAP[1-9]\d\d|E\dM\d)$").unwrap());
static EPISODE_MAP_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^E(\d)M(\d)$").unwrap());

pub const DEFAULT_SKILL: u8 = 4; // Ultra-Violence, what most runs are played on
pub const SKILLS: std::ops::RangeInclusive<u8> = 1..=5;
/// Warp screen choices, kept per profile; only the warp screen uses them.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WarpOptions {
    /// Digits typed for a map: "15" is MAP15, or E1M5 in episodic games. For a map without
    /// a number, which can only be selected from the list, its name.
    pub input: String,
    /// `None` leaves it to the port, or to `Profile::wad_complevel` when recording
    pub complevel: Option<Complevel>,
    /// `None` is `DEFAULT_SKILL`
    pub skill: Option<u8>,
    /// Turning precision: `true` is long tics, `false` is short ones, also when not recording.
    /// `None` records with long ones if that doesn't change the demo format.
    pub longtics: Option<bool>,
    /// Lifts the port's strict mode, which blocks rewind and such, when recording
    pub tas: bool,
}

impl WarpOptions {
    /// Ignored once the input has as many digits as the longest number in `maps`, at least 2.
    pub fn type_digit(&mut self, digit: char, maps: &[String]) {
        if self.is_map_name() {
            self.input.clear();
        }
        let has_long_numbers = (maps.iter()).any(|m| is_map_lump(m) && m.len() > "MAP99".len());
        let max_len = if has_long_numbers { 3 } else { 2 };
        if self.input.len() < max_len {
            self.input.push(digit);
        }
    }

    /// Erases the last digit, or a whole map name.
    pub fn erase(&mut self) {
        match self.is_map_name() {
            true => self.input.clear(),
            false => _ = self.input.pop(),
        }
    }

    fn is_map_name(&self) -> bool {
        self.input.contains(|c: char| !c.is_ascii_digit())
    }

    /// Sets `input` to what selects `map`: "7" for MAP07, "15" for E1M5, "HUBMAP" for HUBMAP.
    pub fn select(&mut self, map: &str) {
        if !is_map_lump(map) {
            self.input = map.to_string();
            return;
        }
        let digits: String = map.chars().filter(char::is_ascii_digit).collect();
        self.input = match map.starts_with("MAP") {
            true => digits.trim_start_matches('0').to_string(),
            false => digits,
        };
    }

    /// The map `input` stands for, in the naming `maps` use; it may be missing from them.
    pub fn map(&self, maps: &[String]) -> Option<String> {
        if self.is_map_name() {
            return Some(self.input.clone());
        }
        let digits: Vec<u32> = self.input.chars().filter_map(|c| c.to_digit(10)).collect();
        if has_episodes(maps) {
            match digits[..] {
                [episode] => Some(format!("E{episode}M1")),
                [episode, map] => Some(format!("E{episode}M{map}")),
                _ => None,
            }
        } else {
            let number = digits.iter().fold(0, |n, d| n * 10 + d);
            (number > 0).then(|| format!("MAP{number:02}"))
        }
    }
}

/// Whether `maps` are named ExMy rather than MAPxx.
pub fn has_episodes(maps: &[String]) -> bool {
    maps.iter().any(|m| EPISODE_MAP_REGEX.is_match(m))
}

/// Whether `name` is of a map with a number, which `-warp` takes.
pub fn is_map_lump(name: &str) -> bool {
    MAP_LUMP_REGEX.is_match(name)
}

/// Map lump names in `wad`, sorted.
pub fn wad_maps(wad: &Wad) -> Vec<String> {
    let mut maps: Vec<String> = (wad.lumps().iter())
        .map(|l| l.name().to_string())
        .filter(|name| is_map_lump(name))
        .collect();
    sort_maps(&mut maps);
    maps
}

/// By number, then those without one by name. Removes duplicates.
pub fn sort_maps(maps: &mut Vec<String>) {
    maps.sort_by(|a, b| {
        (!is_map_lump(a))
            .cmp(&!is_map_lump(b))
            .then_with(|| natural_cmp(a, b))
    });
    maps.dedup();
}

/// Maps in a WAD or pk3, sorted; empty for other files and unreadable ones.
pub fn read_maps(path: &str) -> Vec<String> {
    if is_wad(path) {
        Wad::from_path_mapped(path).map_or_else(|_| Vec::new(), |wad| wad_maps(&wad))
    } else if is_pk3(path) {
        open_pk3(path).map_or_else(Vec::new, |mut pk3| pk3_maps(&mut pk3))
    } else {
        Vec::new()
    }
}

/// Arguments to start at `map`. Only ZDoom-based ports have `+map`, as they do maps without a number.
pub fn warp_args(map: &str) -> Vec<String> {
    if !is_map_lump(map) {
        return vec!["+map".to_string(), map.to_string()];
    }
    let mut args = vec!["-warp".to_string()];
    match EPISODE_MAP_REGEX.captures(map) {
        Some(c) => args.extend([c[1].to_string(), c[2].to_string()]),
        None => args.push(
            map.trim_start_matches("MAP")
                .trim_start_matches('0')
                .to_string(),
        ),
    }
    args
}

/// The game's own name for `skill`, if it has one regardless of player class.
pub fn skill_name(skill: u8, iwad: Option<&str>) -> Option<&'static str> {
    const DOOM: [&str; 5] = [
        "I'm too young to die",
        "Hey, not too rough",
        "Hurt me plenty",
        "Ultra-Violence",
        "Nightmare!",
    ];
    const HERETIC: [&str; 5] = [
        "Thou needeth a wet-nurse",
        "Yellowbellies-r-us",
        "Bringest them oneth",
        "Thou art a smite-meister",
        "Black plague possesses thee",
    ];
    let names = match iwad.map_or(Game::Other, iwad_game) {
        Game::Heretic => HERETIC,
        Game::Hexen | Game::Strife => return None,
        _ => DOOM,
    };
    names.get(usize::from(skill).checked_sub(1)?).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(input: &str) -> WarpOptions {
        WarpOptions {
            input: input.into(),
            ..Default::default()
        }
    }

    #[test]
    fn maps_from_input() {
        let doom2: Vec<String> = ["MAP01", "MAP15"].map(String::from).into();
        let heretic: Vec<String> = ["E1M1", "E1M5"].map(String::from).into();
        assert_eq!(options("15").map(&doom2).as_deref(), Some("MAP15"));
        assert_eq!(options("1").map(&doom2).as_deref(), Some("MAP01"));
        assert_eq!(options("0").map(&doom2), None);
        assert_eq!(options("").map(&doom2), None);
        assert_eq!(options("15").map(&heretic).as_deref(), Some("E1M5"));
        assert_eq!(options("2").map(&heretic).as_deref(), Some("E2M1"));

        let mut typed = options("1");
        typed.type_digit('5', &doom2);
        typed.type_digit('3', &doom2);
        assert_eq!(typed.input, "15");

        let mut selected = options("");
        selected.select("MAP07");
        assert_eq!(selected.input, "7");
        assert_eq!(selected.map(&doom2).as_deref(), Some("MAP07"));
        selected.select("E1M5");
        assert_eq!(selected.map(&heretic).as_deref(), Some("E1M5"));
    }

    #[test]
    fn long_numbers_and_names() {
        let mut maps: Vec<String> = ["REFUGE", "MAP116", "HUBMAP", "MAP20", "MAP20"]
            .map(String::from)
            .into();
        sort_maps(&mut maps);
        assert_eq!(maps, ["MAP20", "MAP116", "HUBMAP", "REFUGE"]);

        let mut warp = options("");
        for map in &maps {
            warp.select(map);
            assert_eq!(warp.map(&maps).as_ref(), Some(map));
        }
        for digit in "1167".chars() {
            warp.type_digit(digit, &maps);
        }
        assert_eq!(warp.input, "116");
        warp.erase();
        assert_eq!(warp.input, "11");
        warp.select("HUBMAP");
        warp.erase();
        assert_eq!(warp.input, "");
    }

    #[test]
    fn args() {
        assert_eq!(warp_args("MAP116"), ["-warp", "116"]);
        assert_eq!(warp_args("HUBMAP"), ["+map", "HUBMAP"]);
        assert_eq!(warp_args("MAP15"), ["-warp", "15"]);
        assert_eq!(warp_args("MAP07"), ["-warp", "7"]);
        assert_eq!(warp_args("E1M5"), ["-warp", "1", "5"]);
    }

    #[test]
    fn skill_names() {
        assert_eq!(skill_name(4, Some("/g/doom2.wad")), Some("Ultra-Violence"));
        assert_eq!(
            skill_name(1, Some("/g/HERETIC.WAD")),
            Some("Thou needeth a wet-nurse")
        );
        assert_eq!(skill_name(3, Some("/g/hexen.wad")), None);
    }
}
