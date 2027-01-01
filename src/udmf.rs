//! Reading what totals need from a UDMF map's TEXTMAP lump, which is text up to tens of
//! megabytes, mostly of linedefs and vertices.

use crate::mapstats::MapThing;

#[derive(Debug, Default, PartialEq)]
pub struct Udmf {
    /// Lowercase, tells how sector types are numbered
    pub namespace: String,
    pub things: Vec<MapThing>,
    pub sector_specials: Vec<u16>,
}

pub fn read_udmf(text: &[u8]) -> Udmf {
    let mut udmf = Udmf::default();
    let mut rest = text;
    while let Some(name) = next_token(&mut rest) {
        match next_token(&mut rest) {
            Some(b"{") if name.eq_ignore_ascii_case(b"thing") => {
                let mut thing = MapThing::default();
                while let Some((key, value)) = next_field(&mut rest) {
                    set_thing_field(&mut thing, key, value);
                }
                udmf.things.push(thing);
            }
            Some(b"{") if name.eq_ignore_ascii_case(b"sector") => {
                let mut special = 0;
                while let Some((key, value)) = next_field(&mut rest) {
                    if key.eq_ignore_ascii_case(b"special") {
                        special = number(value);
                    }
                }
                udmf.sector_specials.push(special);
            }
            Some(b"{") => while next_field(&mut rest).is_some() {},
            Some(b"=") => {
                let value = next_token(&mut rest).unwrap_or_default();
                if name.eq_ignore_ascii_case(b"namespace") {
                    let value = String::from_utf8_lossy(value);
                    udmf.namespace = value.trim_matches('"').to_ascii_lowercase();
                }
                next_token(&mut rest); // Semicolon
            }
            _ => {}
        }
    }
    udmf
}

fn set_thing_field(thing: &mut MapThing, key: &[u8], value: &[u8]) {
    let is_true = value.eq_ignore_ascii_case(b"true");
    match key.to_ascii_lowercase().as_slice() {
        b"type" => thing.id = number(value),
        b"single" => thing.is_single_player = is_true,
        b"friend" | b"strifeally" => thing.is_friend |= is_true,
        b"nocount" => thing.is_uncounted = is_true,
        b"countsecret" => thing.is_secret = is_true,
        [b's', b'k', b'i', b'l', b'l', skill @ b'1'..=b'5'] => {
            thing.skills[usize::from(skill - b'1')] = is_true;
        }
        _ => {}
    }
}

fn number(value: &[u8]) -> u16 {
    (std::str::from_utf8(value).ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

/// `key = value;`, or `None` at the end of the block.
fn next_field<'a>(rest: &mut &'a [u8]) -> Option<(&'a [u8], &'a [u8])> {
    let key = next_token(rest).filter(|key| *key != b"}")?;
    next_token(rest); // Equals sign
    let value = next_token(rest)?;
    next_token(rest); // Semicolon
    Some((key, value))
}

/// Quoted text, one of `{}=;`, or whatever is between those, spaces and comments,
/// which may directly follow a word, as in SLADE's `thing//#0`.
fn next_token<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    loop {
        *rest = rest.trim_ascii_start();
        if rest.starts_with(b"//") {
            let len = rest.iter().position(|&b| b == b'\n');
            *rest = &rest[len.unwrap_or(rest.len())..];
        } else if rest.starts_with(b"/*") {
            let len = rest[2..].windows(2).position(|w| w == b"*/");
            *rest = &rest[len.map_or(rest.len(), |len| len + 4)..];
        } else {
            break;
        }
    }
    let len = match rest.first()? {
        b'"' => {
            let mut is_escaped = false;
            let end = rest[1..].iter().position(|&b| {
                let is_end = b == b'"' && !is_escaped;
                is_escaped = b == b'\\' && !is_escaped;
                is_end
            });
            end.map_or(rest.len(), |end| end + 2)
        }
        b'{' | b'}' | b'=' | b';' => 1,
        _ => (rest.iter())
            .position(|b| b.is_ascii_whitespace() || b"{}=;\"/".contains(b))
            .map(|len| len.max(1) /* A lone slash */)
            .unwrap_or(rest.len()),
    };
    let (token, after) = rest.split_at(len);
    *rest = after;
    Some(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn things_and_sectors() {
        let udmf = read_udmf(
            br#"Namespace = "ZDoom";
            vertex // 0
            { x = -1.5; y = 2; }
            thing { type = 3001; single = true; skill1 = true; Skill5=true; comment = "a } \" ;"; }
            /* thing { type = 1; } */
            thing { type = 9; friend = true; nocount = true; countsecret = true; skill2 = false; }
            sector { texturefloor = "A"; special = 1024; }
            sector//#1
            { }"#,
        );
        assert_eq!(udmf.namespace, "zdoom");
        assert_eq!(udmf.sector_specials, [1024, 0]);
        let imp = MapThing {
            id: 3001,
            skills: [true, false, false, false, true],
            is_single_player: true,
            ..Default::default()
        };
        let friend = MapThing {
            id: 9,
            is_friend: true,
            is_uncounted: true,
            is_secret: true,
            ..Default::default()
        };
        assert_eq!(udmf.things, [imp, friend]);
    }

    #[test]
    fn broken_text_ends() {
        for text in [
            "thing {",
            "thing { type",
            "/ / {/",
            "a = \"b",
            "/* a",
            "} } = ;",
            "sector { special =",
        ] {
            read_udmf(text.as_bytes());
        }
    }
}
