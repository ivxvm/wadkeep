use crustywad::Wad;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::LazyLock};

use crate::{
    complevel::Complevel,
    game::{Game, iwad_game},
};

static MAP_LUMP_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(MAP\d\d|E\dM\d)$").unwrap());
static EPISODE_MAP_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^E(\d)M(\d)$").unwrap());

pub const DEFAULT_SKILL: u8 = 4; // Ultra-Violence, what most runs are played on
pub const SKILLS: std::ops::RangeInclusive<u8> = 1..=5;
/// Digits typed for a map: "15" is MAP15, or E1M5 in episodic games
pub const MAX_INPUT_LEN: usize = 2;

/// Warp screen choices, kept per profile; only the warp screen uses them.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WarpOptions {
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
    /// Ignored once the input is full.
    pub fn type_digit(&mut self, digit: char) {
        if self.input.chars().count() < MAX_INPUT_LEN {
            self.input.push(digit);
        }
    }

    /// Sets `input` to what selects `map`: "7" for MAP07, "15" for E1M5.
    pub fn select(&mut self, map: &str) {
        let digits: String = map.chars().filter(char::is_ascii_digit).collect();
        self.input = match map.starts_with("MAP") {
            true => digits.trim_start_matches('0').to_string(),
            false => digits,
        };
    }

    /// The map `input` stands for, in the naming `maps` use; it may be missing from them.
    pub fn map(&self, maps: &[String]) -> Option<String> {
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

pub fn is_map_lump(name: &str) -> bool {
    MAP_LUMP_REGEX.is_match(name)
}

/// Map lump names in `wad`, sorted.
pub fn wad_maps(wad: &Wad) -> Vec<String> {
    let mut maps: Vec<String> = (wad.lumps().iter())
        .map(|l| l.name().to_string())
        .filter(|name| is_map_lump(name))
        .collect();
    maps.sort();
    maps.dedup();
    maps
}

pub fn read_wad_maps(path: &str) -> Vec<String> {
    Wad::from_path_mapped(Path::new(path))
        .map(|wad| wad_maps(&wad))
        .unwrap_or_default()
}

/// `-warp` arguments; `map` is one of `wad_maps`.
pub fn warp_args(map: &str) -> Vec<String> {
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
        typed.type_digit('5');
        typed.type_digit('3');
        assert_eq!(typed.input, "15");

        let mut selected = options("");
        selected.select("MAP07");
        assert_eq!(selected.input, "7");
        assert_eq!(selected.map(&doom2).as_deref(), Some("MAP07"));
        selected.select("E1M5");
        assert_eq!(selected.map(&heretic).as_deref(), Some("E1M5"));
    }

    #[test]
    fn args() {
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
