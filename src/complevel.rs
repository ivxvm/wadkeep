use crustywad::Wad;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Engine behavior a WAD is made for, which demos are tied to.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Complevel {
    Vanilla,
    Boom,
    Mbf,
    Mbf21,
}

impl Complevel {
    /// Includes `None` (automatic), as profiles store `Option<Complevel>`.
    pub const ALL: [Option<Self>; 5] = [
        None,
        Some(Self::Vanilla),
        Some(Self::Boom),
        Some(Self::Mbf),
        Some(Self::Mbf21),
    ];
}

pub fn complevel_name(complevel: Complevel) -> &'static str {
    match complevel {
        Complevel::Vanilla => "Vanilla",
        Complevel::Boom => "Boom",
        Complevel::Mbf => "MBF",
        Complevel::Mbf21 => "MBF21",
    }
}

/// Value for `-complevel`. Numeric, as not every port and version knows the names.
pub fn complevel_arg(complevel: Complevel, iwad: &str) -> &'static str {
    match complevel {
        Complevel::Vanilla => match iwad_stem(iwad).as_str() {
            "doom" | "doomu" | "doom1" | "bfgdoom" | "freedoom1" | "chex" => "3",
            "tnt" | "plutonia" => "4",
            _ => "2",
        },
        Complevel::Boom => "9",
        Complevel::Mbf => "11",
        Complevel::Mbf21 => "21",
    }
}

/// The complevel a user's `-complevel` value stands for, `None` for ones not offered here.
pub fn complevel_from_arg(value: &str) -> Option<Complevel> {
    match value.to_ascii_lowercase().as_str() {
        "2" | "3" | "4" | "1.9" | "doom2" | "ultimate" | "udoom" | "final" | "tnt" | "plutonia"
        | "vanilla" => Some(Complevel::Vanilla),
        "9" | "boom" => Some(Complevel::Boom),
        "11" | "mbf" => Some(Complevel::Mbf),
        "21" | "mbf21" => Some(Complevel::Mbf21),
        _ => None,
    }
}

/// Ports run these games with a fixed complevel.
pub fn has_fixed_complevel(iwad: &str) -> bool {
    let stem = iwad_stem(iwad);
    stem.starts_with("heretic") || stem.starts_with("hexen")
}

/// From the COMPLVL lump of the last of `paths` that has one, as later WADs override earlier.
pub fn read_wad_complevel<'a>(
    paths: impl DoubleEndedIterator<Item = &'a str>,
) -> Option<Complevel> {
    let is_wad = |path: &&str| {
        (Path::new(path).extension()).is_some_and(|ext| ext.eq_ignore_ascii_case("wad"))
    };
    paths.rev().filter(is_wad).find_map(|path| {
        let wad = Wad::from_path_mapped(Path::new(path)).ok()?;
        let lump = wad.lumps().iter().rfind(|l| l.name() == "COMPLVL")?;
        Some(parse_complevel(wad.lump_data(lump)))
    })?
}

fn parse_complevel(lump: &[u8]) -> Option<Complevel> {
    match lump.trim_ascii().to_ascii_lowercase().as_slice() {
        b"vanilla" => Some(Complevel::Vanilla),
        b"boom" => Some(Complevel::Boom),
        b"mbf" => Some(Complevel::Mbf),
        b"mbf21" => Some(Complevel::Mbf21),
        _ => None,
    }
}

fn iwad_stem(iwad: &str) -> String {
    (Path::new(iwad).file_stem())
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args() {
        assert_eq!(complevel_arg(Complevel::Vanilla, "/g/DOOM.WAD"), "3");
        assert_eq!(complevel_arg(Complevel::Vanilla, "/g/doom2.wad"), "2");
        assert_eq!(complevel_arg(Complevel::Vanilla, "/g/tnt.wad"), "4");
        assert_eq!(complevel_arg(Complevel::Mbf21, "/g/doom2.wad"), "21");
    }

    #[test]
    fn lump_of_the_last_wad_wins() {
        let dir = std::env::temp_dir().join(format!("wadkeep-complevel-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let wad = |name: &str, lump: &str, data: &[u8]| {
            let mut bytes = b"PWAD".to_vec();
            bytes.extend(1u32.to_le_bytes());
            bytes.extend((12 + data.len() as u32).to_le_bytes());
            bytes.extend(data);
            bytes.extend(12u32.to_le_bytes());
            bytes.extend((data.len() as u32).to_le_bytes());
            let mut lump_name = lump.as_bytes().to_vec();
            lump_name.resize(8, 0);
            bytes.extend(lump_name);
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            path.display().to_string()
        };
        let boom = wad("boom.wad", "COMPLVL", b"boom");
        let mbf21 = wad("mbf21.WAD", "COMPLVL", b"MBF21\n");
        let other = wad("other.wad", "OTHER", b"mbf");
        let read = |paths: &[&String]| read_wad_complevel(paths.iter().map(|p| p.as_str()));
        assert_eq!(read(&[&boom, &mbf21, &other]), Some(Complevel::Mbf21));
        assert_eq!(read(&[&mbf21, &boom]), Some(Complevel::Boom));
        assert_eq!(read(&[&other]), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
