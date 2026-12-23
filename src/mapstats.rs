//! Monster, item and secret totals for the warp screen, as single player ports count them.
//! Only maps in Doom's binary format are read, not Hexen's or UDMF ones.

use crustywad::{
    Wad,
    map::{MapFormat, MapGroup, detect_map_format},
};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

use crate::{
    maptexts::{ThingPatch, is_wad},
    warp::is_map_lump,
};

const THING_SIZE: usize = 10;
const SECTOR_SIZE: usize = 26;

// Thing flags
const NOT_SINGLE_PLAYER: u16 = 0x10;
const FRIEND: u16 = 0x80;
/// Set by editors that fill unused bits with junk, making the extended ones meaningless
const RESERVED: u16 = 0x100;
const VANILLA_FLAGS: u16 = 0x1f;

// DEHACKED thing bits
const COUNTKILL_BIT: i64 = 0x0040_0000;
const COUNTITEM_BIT: i64 = 0x0080_0000;
const FRIEND_BIT: i64 = 0x4000_0000;

/// A thing Heretic 1.0 has and later versions don't, which shifts the ones after it
const HERETIC_REMOVED_THING: u32 = 88;

const SECRET_SECTOR: u16 = 9;
const BOOM_SECRET_BIT: u16 = 0x80;

/// What a thing adds to on the intermission screen.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Counted {
    Monster,
    Item,
}

/// Monsters and items are by skill: easy ones, medium, hard ones.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapStats {
    monsters: [usize; 3],
    items: [usize; 3],
    pub secrets: usize,
}

impl MapStats {
    pub fn monsters(&self, skill: u8) -> usize {
        self.monsters[skill_index(skill)]
    }

    pub fn items(&self, skill: u8) -> usize {
        self.items[skill_index(skill)]
    }
}

fn skill_index(skill: u8) -> usize {
    match skill {
        0..=2 => 0,
        3 => 1,
        _ => 2,
    }
}

/// Totals of each map by lump name, from the last file that has it. `patches` are the
/// DEHACKED changes to things; extra args say how a Heretic one numbers them.
pub fn read_map_stats(
    iwad: Option<&str>,
    files: &[String],
    patches: &[ThingPatch],
    extra_args: &[String],
) -> HashMap<String, MapStats> {
    let mut stats = HashMap::new();
    let Some(counted) = iwad.and_then(|iwad| counted_things(iwad, patches, extra_args)) else {
        return stats;
    };
    for path in iwad.into_iter().chain(files.iter().map(String::as_str)) {
        if !is_wad(path) {
            continue;
        }
        let Ok(wad) = Wad::from_path_mapped(path) else {
            continue;
        };
        for group in wad.map_groups() {
            if !is_map_lump(&group.name) {
                continue;
            }
            match detect_map_format(&wad, &group) {
                MapFormat::Doom => {
                    let things = map_lump(&wad, &group, "THINGS");
                    let sectors = map_lump(&wad, &group, "SECTORS");
                    stats.insert(group.name, count_map(things, sectors, &counted));
                }
                _ => {
                    stats.remove(&group.name);
                }
            }
        }
    }
    stats
}

/// Counted things by the type number maps use, `None` for games that don't count them.
fn counted_things(
    iwad: &str,
    patches: &[ThingPatch],
    extra_args: &[String],
) -> Option<HashMap<u16, Counted>> {
    let stem = Path::new(iwad)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if stem.starts_with("hexen") || stem.starts_with("strife") {
        return None;
    }
    let is_heretic = stem.starts_with("heretic");
    let (ids, monsters, items) = match is_heretic {
        true => (&HERETIC_THING_IDS[..], HERETIC_MONSTERS, HERETIC_ITEMS),
        false => (&DOOM_THING_IDS[..], DOOM_MONSTERS, DOOM_ITEMS),
    };
    // By DEHACKED thing number: the type number maps use, and what it counts as
    let mut things: BTreeMap<u32, (u16, Option<Counted>)> = (ids.iter().zip(1..))
        .map(|(&id, number)| {
            let counted = if monsters.contains(&number) {
                Some(Counted::Monster)
            } else if items.contains(&number) {
                Some(Counted::Item)
            } else {
                None
            };
            (number, (id, counted))
        })
        .collect();
    // Ports take patches for Heretic 1.0 unless told otherwise
    let hhe_version = (extra_args.iter().position(|a| a == "-hhever"))
        .and_then(|idx| extra_args.get(idx + 1))
        .map_or("1.0", String::as_str);
    let skips_removed_thing = is_heretic && hhe_version != "1.0";
    for patch in patches {
        let (id, counted) = things
            .entry(
                match skips_removed_thing && patch.number >= HERETIC_REMOVED_THING {
                    true => patch.number + 1,
                    false => patch.number,
                },
            )
            .or_default();
        match patch.key.as_str() {
            // Negative for things that aren't placed on maps
            "id #" => *id = patch.value.parse().unwrap_or(0),
            "bits" | "bits 1" /* Heretic */ => *counted = counted_by_bits(&patch.value),
            _ => {}
        }
    }
    // With the same type number, ports pick the last thing
    let by_id: HashMap<u16, Option<Counted>> = things.into_values().collect();
    Some(
        (by_id.into_iter())
            .filter(|(id, _)| *id != 0)
            .filter_map(|(id, counted)| Some((id, counted?)))
            .collect(),
    )
}

/// `value` is a number, or names and numbers like "SOLID+SHOOTABLE | COUNTKILL".
fn counted_by_bits(value: &str) -> Option<Counted> {
    let bits = value
        .split(|c: char| c.is_whitespace() || "+|,".contains(c))
        .map(|bit| match bit.to_ascii_uppercase().as_str() {
            "COUNTKILL" => COUNTKILL_BIT,
            "COUNTITEM" => COUNTITEM_BIT,
            "FRIEND" => FRIEND_BIT,
            number => number.parse().unwrap_or(0),
        })
        .fold(0, |bits, bit| bits | bit);
    if bits & COUNTKILL_BIT != 0 && bits & FRIEND_BIT == 0 {
        Some(Counted::Monster)
    } else if bits & COUNTITEM_BIT != 0 {
        Some(Counted::Item)
    } else {
        None
    }
}

fn map_lump<'a>(wad: &'a Wad, group: &MapGroup, name: &str) -> &'a [u8] {
    (group.data_indices.iter())
        .filter_map(|&idx| wad.lump(idx))
        .find(|lump| lump.name() == name)
        .map_or(&[], |lump| wad.lump_data(lump))
}

fn count_map(things: &[u8], sectors: &[u8], counted: &HashMap<u16, Counted>) -> MapStats {
    let u16_at = |record: &[u8], at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
    let mut stats = MapStats::default();
    for thing in things.chunks_exact(THING_SIZE) {
        let mut flags = u16_at(thing, 8);
        if flags & RESERVED != 0 {
            flags &= VANILLA_FLAGS;
        }
        if flags & NOT_SINGLE_PLAYER != 0 {
            continue;
        }
        let totals = match counted.get(&u16_at(thing, 6)) {
            Some(Counted::Monster) if flags & FRIEND == 0 => &mut stats.monsters,
            Some(Counted::Item) => &mut stats.items,
            _ => continue,
        };
        for (skill_idx, total) in totals.iter_mut().enumerate() {
            *total += usize::from(flags >> skill_idx & 1);
        }
    }
    stats.secrets = (sectors.chunks_exact(SECTOR_SIZE))
        .map(|sector| u16_at(sector, 22))
        .filter(|&special| special == SECRET_SECTOR || special & BOOM_SECRET_BIT != 0)
        .count();
    stats
}

/// Type numbers maps use, by DEHACKED thing number starting from 1; 0 if not placed on maps.
const DOOM_THING_IDS: [u16; 145] = [
    0, 3004, 9, 64, 0, 66, 0, 0, 67, 0, 65, 3001, 3002, 58, 3005, 3003, 0, 69, 3006, 7, 68, 16, 71,
    84, 72, 88, 89, 87, 0, 0, 2035, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 14, 0, 2018, 2019, 2014, 2015, 5,
    13, 6, 39, 38, 40, 2011, 2012, 2013, 2022, 2023, 2024, 2025, 2026, 2045, 83, 2007, 2048, 2010,
    2046, 2047, 17, 2008, 2049, 8, 2006, 2002, 2005, 2003, 2004, 2001, 82, 85, 86, 2028, 30, 31,
    32, 33, 37, 36, 41, 42, 43, 44, 45, 46, 55, 56, 57, 47, 48, 34, 35, 49, 50, 51, 52, 53, 59, 60,
    61, 62, 63, 22, 15, 18, 21, 23, 20, 19, 10, 12, 28, 24, 27, 29, 25, 26, 54, 70, 73, 74, 75, 76,
    77, 78, 79, 80, 81, 5001, 5002, 888, 0, 0, 2016, 2017, 14164,
];
/// By DEHACKED thing number. Lost souls aren't counted
const DOOM_MONSTERS: &[u32] = &[
    2, 3, 4, 6, 9, 11, 12, 13, 14, 15, 16, 18, 20, 21, 22, 23, 24, 25, 140,
];
/// By DEHACKED thing number
const DOOM_ITEMS: &[u32] = &[46, 47, 56, 57, 58, 59, 61, 62, 63, 143, 144];
/// Like `DOOM_THING_IDS`, numbered as in Heretic 1.0
const HERETIC_THING_IDS: [u16; 161] = [
    81, 85, 31, 8, 35, 75, 82, 83, 84, 86, 30, 0, 32, 33, 34, 0, 36, 2035, 0, 43, 0, 0, 0, 0, 0, 0,
    17, 24, 25, 26, 28, 27, 29, 37, 38, 39, 40, 76, 44, 47, 48, 49, 50, 51, 94, 95, 96, 0, 87, 0,
    0, 74, 52, 0, 0, 0, 14, 0, 0, 0, 2005, 0, 0, 53, 0, 0, 0, 0, 0, 2002, 0, 0, 0, 0, 2004, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 2003, 0, 0, 0, 0, 2001, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 68, 45, 69,
    46, 0, 0, 70, 0, 0, 0, 0, 92, 0, 0, 6, 0, 0, 0, 0, 90, 15, 0, 66, 5, 0, 0, 0, 64, 65, 0, 0, 7,
    0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 73, 79, 80, 10, 12, 13, 16, 18, 19, 20, 21, 22, 23, 54, 55, 42,
    41,
];
const HERETIC_MONSTERS: &[u32] = &[
    101, 103, 104, 105, 106, 109, 114, 117, 122, 123, 125, 126, 130, 131, 134, 136, 141,
];
const HERETIC_ITEMS: &[u32] = &[4, 5, 6, 7, 8, 9, 10, 11, 13, 14, 15, 17];

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(number: u32, key: &str, value: &str) -> ThingPatch {
        ThingPatch {
            number,
            key: key.into(),
            value: value.into(),
        }
    }

    #[test]
    fn counts_things_by_skill_and_secrets() {
        let things: Vec<u8> = [
            (3001u16, 0b111u16),
            (3001, 0b100),
            (3001, 0b111 | NOT_SINGLE_PLAYER),
            (3001, 0b111 | FRIEND),
            (3001, 0b010 | FRIEND | RESERVED),
            (3006 /* Lost soul */, 0b111),
            (2014, 0b110),
        ]
        .iter()
        .flat_map(|(id, flags)| {
            let mut thing = vec![0; 6];
            thing.extend(id.to_le_bytes());
            thing.extend(flags.to_le_bytes());
            thing
        })
        .collect();
        let sectors: Vec<u8> = [0u16, 9, 1, 0x80, 0x81]
            .iter()
            .flat_map(|special| {
                let mut sector = vec![0; 22];
                sector.extend(special.to_le_bytes());
                sector.extend([0; 2]);
                sector
            })
            .collect();
        let counted = counted_things("/g/DOOM2.WAD", &[], &[]).unwrap();
        let stats = count_map(&things, &sectors, &counted);
        assert_eq!([1, 2, 3, 4, 5].map(|s| stats.monsters(s)), [1, 1, 2, 2, 2]);
        assert_eq!([1, 2, 3, 4, 5].map(|s| stats.items(s)), [0, 0, 1, 1, 1]);
        assert_eq!(stats.secrets, 3);
    }

    #[test]
    fn dehacked_changes_what_is_counted() {
        let patches = [
            patch(12, "bits", "SOLID+SHOOTABLE"), // Imp
            patch(19, "bits", "4194310"),         // Lost soul
            patch(151, "id #", "20001"),
            patch(151, "bits", "SHOOTABLE | COUNTKILL"),
            patch(46, "id #", "20002"), // Health bonus
            patch(22, "bits", "COUNTKILL+FRIEND"),
        ];
        let counted = counted_things("/g/doom2.wad", &patches, &[]).unwrap();
        for (id, expected) in [
            (3001, None),
            (3006, Some(Counted::Monster)),
            (20001, Some(Counted::Monster)),
            (2014, None),
            (20002, Some(Counted::Item)),
            (16, None),
            (0, None),
        ] {
            assert_eq!(counted.get(&id).copied(), expected, "{id}");
        }
    }

    #[test]
    fn counted_things_by_game() {
        const IMP: u16 = 3001;
        const GARGOYLE: u16 = 66;
        for (iwad, counted_monster) in [
            ("/g/doom.wad", Some(IMP)),
            ("/g/chex.wad", Some(IMP)),
            ("/g/My Game.wad", Some(IMP)),
            ("/g/HERETIC.WAD", Some(GARGOYLE)),
            ("/g/heretic-v13.wad", Some(GARGOYLE)),
            ("/g/hexen.wad", None),
            ("/g/Hexen-1.1.wad", None),
            ("/g/strife1.wad", None),
        ] {
            let counted = counted_things(iwad, &[], &[]);
            let monster = counted.map(|counted| {
                let is_monster = |id: &u16| counted.get(id) == Some(&Counted::Monster);
                *[IMP, GARGOYLE].iter().find(|id| is_monster(id)).unwrap()
            });
            assert_eq!(monster, counted_monster, "{iwad}");
        }
    }

    #[test]
    fn heretic_patches_are_numbered_by_version() {
        // Clink in Heretic 1.0, the wizard after it in later versions
        let patches = [patch(122, "bits 1", "0"), patch(3, "bits 1", "8388608")];
        let counted = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            let counted = counted_things("/g/heretic.wad", &patches, &args).unwrap();
            [
                90, /* Clink */
                15, /* Wizard */
                31, /* Thing 3 */
            ]
            .map(|id| counted.get(&id).copied())
        };
        let (monster, item) = (Some(Counted::Monster), Some(Counted::Item));
        assert_eq!(counted(&[]), [None, monster, item]);
        assert_eq!(counted(&["-hhever", "1.0"]), [None, monster, item]);
        assert_eq!(counted(&["-hhever", "1.3"]), [monster, None, item]);
    }
}
