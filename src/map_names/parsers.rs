//! Level names from the lumps and patches that set them. Names are returned as written,
//! prefixes like "level 1: " included.

use regex::Regex;
use std::sync::LazyLock;

static UMAPINFO_ENTRY_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)\bmap\s+(\w+)\s*\{([^}]*)\}").unwrap());
static UMAPINFO_LEVELNAME_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)\blevelname\s*=\s*"((?:[^"\\]|\\.)*)""#).unwrap());
/// `map MAP01 "Entryway"`, also with a `{` after it as in ZMAPINFO; `lookup` names don't match
static MAPINFO_ENTRY_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?im)^\s*map\s+(\w+)\s+"((?:[^"\\]|\\.)*)""#).unwrap());
static DEHACKED_TEXT_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^text\s+(\d+)\s+(\d+)").unwrap());

/// `(map, levelname)` of each UMAPINFO entry setting one.
pub fn parse_umapinfo(text: &str) -> Vec<(String, String)> {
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
pub fn parse_mapinfo(text: &str, semicolon_comments: bool) -> Vec<(String, String)> {
    let text = strip_comments(text, semicolon_comments);
    (MAPINFO_ENTRY_REGEX.captures_iter(&text))
        .map(|entry| (normalize_map(&entry[1]), unescape(&entry[2])))
        .collect()
}

#[derive(Debug, Default, PartialEq)]
pub struct Dehacked {
    /// BEX `[STRINGS]` entries, e.g. `("HUSTR_1", "level 1: Foo")`, keys uppercased
    pub strings: Vec<(String, String)>,
    /// `Text` blocks: original text and its replacement
    pub texts: Vec<(String, String)>,
}

/// A DEHACKED lump or a .deh/.bex patch.
pub fn parse_dehacked(text: &str) -> Dehacked {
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
}
