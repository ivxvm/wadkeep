//! Reading pk3 files, which are zip archives: lumps are files in the root, named without their
//! extension, and each map is a WAD in `maps/`, named by its file name whatever its marker lump is.

use crustywad::{Wad, map::MapGroup};
use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
};
use zip::ZipArchive;

use crate::warp::{sort_maps, wad_maps};

pub type Pk3 = ZipArchive<BufReader<File>>;

/// The backdrop of the title screen, not meant to be played
const TITLE_MAP: &str = "TITLEMAP";

pub fn is_pk3(path: &str) -> bool {
    (Path::new(path).extension()).is_some_and(|e| e.eq_ignore_ascii_case("pk3"))
}

/// Reads only the archive's directory, as it may take up gigabytes.
pub fn open_pk3(path: &str) -> Option<Pk3> {
    ZipArchive::new(BufReader::new(File::open(path).ok()?)).ok()
}

/// Map names, sorted, including those in WADs in the root.
pub fn pk3_maps(pk3: &mut Pk3) -> Vec<String> {
    let mut maps: Vec<String> = file_names(pk3)
        .filter_map(|name| {
            let name = name.to_ascii_uppercase();
            let map = name.strip_prefix("MAPS/")?.strip_suffix(".WAD")?;
            (!map.is_empty() && !map.contains('/') && map != TITLE_MAP).then(|| map.to_string())
        })
        .collect();
    maps.extend(root_wads(pk3).iter().flat_map(wad_maps));
    sort_maps(&mut maps);
    maps
}

/// `(lump name, data)` of root files with one of the `names`, which several may share, as in
/// MAPINFO.hub and MAPINFO.txt.
pub fn root_lumps(pk3: &mut Pk3, names: &[&str]) -> Vec<(String, Vec<u8>)> {
    let lump_name = |file: &str| {
        let stem = file.split('.').next().unwrap_or(file);
        stem.to_ascii_uppercase()
    };
    (root_files(pk3).into_iter())
        .map(|file| (lump_name(&file), file))
        .filter(|(lump, _)| names.contains(&lump.as_str()))
        .filter_map(|(lump, file)| Some((lump, read_file(pk3, &file)?)))
        .collect()
}

/// WADs in the root, which ports load as if they were given separately.
pub fn root_wads(pk3: &mut Pk3) -> Vec<Wad> {
    (root_files(pk3).into_iter())
        .filter(|file| file.to_ascii_uppercase().ends_with(".WAD"))
        .filter_map(|file| Wad::from_bytes(read_file(pk3, &file)?).ok())
        .collect()
}

/// The WAD with `map`, and its lumps there.
pub fn read_pk3_map(pk3: &mut Pk3, map: &str) -> Option<(Wad, MapGroup)> {
    if let Some(data) = read_file(pk3, &format!("maps/{map}.wad")) {
        let wad = Wad::from_bytes(data).ok()?;
        let group = wad.map_groups().into_iter().next()?;
        return Some((wad, group));
    }
    (root_wads(pk3).into_iter().rev()).find_map(|wad| wad.map_group(map).map(|group| (wad, group)))
}

/// `path` is in any case, as in an `include`.
pub fn read_file(pk3: &mut Pk3, path: &str) -> Option<Vec<u8>> {
    let name = match pk3.index_for_name(path) {
        Some(_) => path.to_string(),
        None => file_names(pk3).find(|name| name.eq_ignore_ascii_case(path))?,
    };
    let mut data = Vec::new();
    pk3.by_name(&name).ok()?.read_to_end(&mut data).ok()?;
    Some(data)
}

fn file_names(pk3: &Pk3) -> impl Iterator<Item = String> {
    (pk3.file_names()).filter_map(|name| Some(name.ok()?.into_owned()))
}

/// In load order.
fn root_files(pk3: &Pk3) -> Vec<String> {
    let mut files: Vec<String> = file_names(pk3).filter(|name| !name.contains('/')).collect();
    files.sort_by_key(|name| name.to_ascii_lowercase());
    files
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write;
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

    pub fn write_pk3(path: &Path, files: &[(&str, &[u8])]) {
        let mut pk3 = ZipWriter::new(File::create(path).unwrap());
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in files {
            pk3.start_file(*name, options).unwrap();
            pk3.write_all(data).unwrap();
        }
        pk3.finish().unwrap();
    }

    /// With empty lumps.
    pub fn wad_bytes(lumps: &[&str]) -> Vec<u8> {
        let mut bytes = b"PWAD".to_vec();
        bytes.extend((lumps.len() as u32).to_le_bytes());
        bytes.extend(12u32.to_le_bytes());
        for lump in lumps {
            let mut name = lump.as_bytes().to_vec();
            name.resize(8, 0);
            bytes.extend([0; 8]);
            bytes.extend(name);
        }
        bytes
    }

    #[test]
    fn maps_and_lumps() {
        let path = std::env::temp_dir().join(format!("wadkeep-{}.pk3", std::process::id()));
        let map = wad_bytes(&["MAP01"]);
        let root_wad = wad_bytes(&["MAP03", "OTHER"]);
        write_pk3(
            &path,
            &[
                ("maps/HUBMAP.wad", &map),
                ("maps/MAP116.WAD", &map),
                ("maps/map20.wad", &map),
                ("maps/titlemap.wad", &map),
                ("maps/old/MAP05.wad", &map),
                ("maps/readme.txt", b""),
                ("more.wad", &root_wad),
                ("MAPINFO.b", b"second"),
                ("mapinfo.a", b"first"),
                ("sub/MAPINFO", b"not a lump"),
            ],
        );
        let mut pk3 = open_pk3(path.to_str().unwrap()).unwrap();
        assert_eq!(pk3_maps(&mut pk3), ["MAP03", "MAP20", "MAP116", "HUBMAP"]);
        let lump = |data: &[u8]| ("MAPINFO".to_string(), data.to_vec());
        assert_eq!(
            root_lumps(&mut pk3, &["MAPINFO"]),
            [lump(b"first"), lump(b"second")]
        );
        assert_eq!(read_file(&mut pk3, "SUB/mapinfo").unwrap(), b"not a lump");
        std::fs::remove_file(path).unwrap();
    }
}
