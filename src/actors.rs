//! What things count as in ZDoom-based ports, where files can define their own actors in
//! DECORATE and ZSCRIPT lumps, and give them type numbers for maps to use.

use regex::Regex;
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use crate::{
    mapstats::{Counted, CountedThings},
    zdoom_actors::{COMMON_EDNUMS, DOOM_EDNUMS, HERETIC_EDNUMS, ITEMS, MONSTERS},
};

/// Comments, quoted text, words (with the `.` or `/` in them), or any other character
static TOKEN_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"//[^\n]*|(?s:/\*.*?\*/)|"(?:[^"\\]|\\.)*"|'[^'\n]*'|\w(?:[\w.]|/\w)*|\S"#)
        .unwrap()
});
static EDNUMS_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\bDoomEdNums\s*\{([^}]*)\}").unwrap());
static EDNUM_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?m)^\s*(\d+)\s*=\s*"?(\$?\w+)"#).unwrap());

/// Spawns one of the actors it lists with `DropItem`
const RANDOM_SPAWNER: &str = "randomspawner";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flag {
    CountKill,
    CountItem,
    Friendly,
}

/// Class names are lowercase.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Actor {
    pub name: String,
    pub parent: Option<String>,
    pub replaces: Option<String>,
    /// Type number maps use
    pub ednum: Option<u16>,
    /// Changes to the parent's flags, in order
    pub flags: Vec<(Flag, bool)>,
    pub drops: Vec<String>,
}

const CLEARED_FLAGS: [(Flag, bool); 3] = [
    (Flag::CountKill, false),
    (Flag::CountItem, false),
    (Flag::Friendly, false),
];

/// Actors defined in a DECORATE or ZSCRIPT lump.
pub fn parse_actors(text: &str) -> Vec<Actor> {
    let tokens: Vec<&str> = (TOKEN_REGEX.find_iter(text))
        .map(|token| token.as_str())
        .filter(|token| !token.starts_with("//") && !token.starts_with("/*"))
        .collect();
    let mut actors = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let is_class = tokens[i].eq_ignore_ascii_case("class");
        let is_partial =
            i > 0 && ["extend", "mixin"].contains(&tokens[i - 1].to_ascii_lowercase().as_str());
        if (is_class && !is_partial) || tokens[i].eq_ignore_ascii_case("actor") {
            let len = tokens[i..].iter().position(|t| ["{", ";"].contains(t));
            let body = i + len.unwrap_or(tokens.len() - i);
            let end = block_end(&tokens, body);
            let mut actor = parse_header(&tokens[i + 1..body], !is_class);
            add_defaults(&mut actor, &defaults(&tokens[body..end], is_class));
            actors.push(actor);
            i = end;
        } else {
            i = block_end(&tokens, i);
        }
    }
    actors
}

/// The index after the block starting at `start`, or after `start` itself if none does.
fn block_end(tokens: &[&str], start: usize) -> usize {
    let mut depth = 0;
    for (i, token) in tokens.iter().enumerate().skip(start) {
        match *token {
            "{" => depth += 1,
            "}" => depth -= 1,
            _ => {}
        }
        if depth <= 0 {
            return i + 1;
        }
    }
    tokens.len()
}

fn class_name(token: &str) -> String {
    token.trim_matches(['"', '\'']).to_ascii_lowercase()
}

/// `Name : Parent replaces Other 1234`, the number only in DECORATE.
fn parse_header(tokens: &[&str], is_decorate: bool) -> Actor {
    let after = |word: &str| {
        let idx = tokens.iter().position(|t| t.eq_ignore_ascii_case(word))?;
        tokens.get(idx + 1).map(|t| class_name(t))
    };
    Actor {
        name: tokens.first().map(|t| class_name(t)).unwrap_or_default(),
        parent: after(":"),
        replaces: after("replaces"),
        ednum: (tokens.iter().skip(1))
            .filter(|_| is_decorate)
            .find_map(|t| t.parse().ok()),
        ..Default::default()
    }
}

/// What sets properties and flags: in ZSCRIPT the `Default` block, in DECORATE everything
/// outside of inner blocks. `body` includes the braces.
fn defaults<'a>(body: &[&'a str], is_zscript: bool) -> Vec<&'a str> {
    let mut result = Vec::new();
    let mut i = 1;
    while i < body.len() {
        if body[i] != "{" {
            if !is_zscript {
                result.push(body[i]);
            }
            i += 1;
            continue;
        }
        let end = block_end(body, i);
        if is_zscript && body[i - 1].eq_ignore_ascii_case("default") {
            result.extend(&body[i + 1..end]);
        }
        i = end;
    }
    result
}

fn add_defaults(actor: &mut Actor, tokens: &[&str]) {
    for (i, token) in tokens.iter().enumerate() {
        let next = tokens.get(i + 1).copied().unwrap_or_default();
        match token.to_ascii_lowercase().as_str() {
            "+" | "-" => {
                let flag = match next.to_ascii_lowercase().as_str() {
                    "countkill" => Flag::CountKill,
                    "countitem" => Flag::CountItem,
                    "friendly" => Flag::Friendly,
                    _ => continue,
                };
                actor.flags.push((flag, *token == "+"));
            }
            "monster" => actor.flags.push((Flag::CountKill, true)),
            "clearflags" | "skip_super" => actor.flags.extend(CLEARED_FLAGS),
            "dropitem" => actor.drops.push(class_name(next)),
            _ => {}
        }
    }
}

/// `(type number, lowercase class)` from `DoomEdNums` blocks of a MAPINFO without comments.
pub fn parse_ednums(text: &str) -> Vec<(u16, String)> {
    (EDNUMS_REGEX.captures_iter(text))
        .flat_map(|block| {
            let entries = EDNUM_REGEX.captures_iter(block.get(1).unwrap().as_str());
            entries.filter_map(|e| Some((e[1].parse().ok()?, class_name(&e[2]))))
        })
        .collect()
}

/// Actor classes and the type numbers maps use for them.
pub struct Actors {
    classes: HashMap<String, Actor>,
    ednums: HashMap<u16, String>,
    replacements: HashMap<String, String>,
}

/// Those built into the ports.
pub fn builtin_actors(is_heretic: bool) -> Actors {
    let classes = |names: &str, flag| -> Vec<(String, Actor)> {
        (names.split_whitespace())
            .map(|name| {
                let actor = Actor {
                    name: class_name(name),
                    flags: vec![(flag, true)],
                    ..Default::default()
                };
                (actor.name.clone(), actor)
            })
            .collect()
    };
    let game_ednums = match is_heretic {
        true => HERETIC_EDNUMS,
        false => DOOM_EDNUMS,
    };
    Actors {
        classes: (classes(MONSTERS, Flag::CountKill).into_iter())
            .chain(classes(ITEMS, Flag::CountItem))
            .collect(),
        ednums: (COMMON_EDNUMS.split_whitespace())
            .chain(game_ednums.split_whitespace())
            .filter_map(|entry| entry.split_once('='))
            .filter_map(|(ednum, class)| Some((ednum.parse().ok()?, class_name(class))))
            .collect(),
        replacements: HashMap::new(),
    }
}

/// `ednums` are those set in MAPINFO.
pub fn add_actors(actors: &mut Actors, defined: &[Actor], ednums: &[(u16, String)]) {
    for actor in defined {
        if let Some(replaced) = &actor.replaces {
            (actors.replacements).insert(replaced.clone(), actor.name.clone());
        }
        if let Some(ednum) = actor.ednum {
            actors.ednums.insert(ednum, actor.name.clone());
        }
        actors.classes.insert(actor.name.clone(), actor.clone());
    }
    actors.ednums.extend(ednums.iter().cloned());
}

/// DEHACKED changes to the thing that had `original_ednum`, or to one that isn't placed on maps
/// without changes, by its `number`.
pub fn patch_actor(
    actors: &mut Actors,
    number: u32,
    original_class: Option<&str>,
    ednum: Option<u16>,
    counted: Option<Option<Counted>>,
) {
    let class = original_class.map_or_else(|| format!("dehacked {number}"), String::from);
    if let Some(ednum) = ednum {
        actors.ednums.retain(|_, c| *c != class);
        actors.ednums.insert(ednum, class.clone());
    }
    if let Some(counted) = counted {
        let actor = actors.classes.entry(class).or_default();
        actor.flags.extend(CLEARED_FLAGS);
        match counted {
            Some(Counted::Monster) => actor.flags.push((Flag::CountKill, true)),
            Some(Counted::Item) => actor.flags.push((Flag::CountItem, true)),
            _ => {}
        }
    }
}

pub fn ednum_class(actors: &Actors, ednum: u16) -> Option<&str> {
    actors.ednums.get(&ednum).map(String::as_str)
}

pub fn counted_actors(actors: &Actors) -> CountedThings {
    (actors.ednums.iter())
        .filter_map(|(&ednum, class)| Some((ednum, counted_class(actors, class, 0)?)))
        .collect()
}

/// `depth` is of random spawners spawning others.
fn counted_class(actors: &Actors, class: &str, depth: usize) -> Option<Counted> {
    const MAX_DEPTH: usize = 8;
    let class = replacement(actors, class);
    if class == "secrettrigger" {
        return Some(Counted::Secret);
    }
    let ancestry = ancestry(actors, class);
    let is_spawner = (ancestry.iter()).any(|a| a.parent.as_deref() == Some(RANDOM_SPAWNER));
    if is_spawner && depth < MAX_DEPTH {
        // Known only if it's the same for everything it may spawn
        let drops = &ancestry.iter().find(|a| !a.drops.is_empty())?.drops;
        let mut counted = (drops.iter())
            .filter(|drop| *drop != "none")
            .map(|drop| counted_class(actors, drop, depth + 1));
        let first = counted.next()??;
        return counted.all(|c| c == Some(first)).then_some(first);
    }
    let has = |flag: Flag| {
        let mut changes = ancestry.iter().flat_map(|a| a.flags.iter().rev());
        changes.find(|(f, _)| *f == flag).is_some_and(|(_, on)| *on)
    };
    if has(Flag::CountKill) && !has(Flag::Friendly) {
        Some(Counted::Monster)
    } else if has(Flag::CountItem) {
        Some(Counted::Item)
    } else {
        None
    }
}

/// The class that appears in place of `class`.
fn replacement<'a>(actors: &'a Actors, class: &'a str) -> &'a str {
    let mut class = class;
    let mut seen = HashSet::new();
    while let Some(next) = actors.replacements.get(class)
        && seen.insert(class)
    {
        class = next;
    }
    class
}

/// The class and its known ancestors, closest first.
fn ancestry<'a>(actors: &'a Actors, class: &str) -> Vec<&'a Actor> {
    let mut result: Vec<&Actor> = Vec::new();
    let mut next = actors.classes.get(class);
    while let Some(actor) = next
        && !result.iter().any(|a| a.name == actor.name)
    {
        result.push(actor);
        next = (actor.parent.as_ref()).and_then(|parent| actors.classes.get(parent));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(text: &str, ednums: &str) -> CountedThings {
        let mut actors = builtin_actors(false);
        add_actors(&mut actors, &parse_actors(text), &parse_ednums(ednums));
        counted_actors(&actors)
    }

    #[test]
    fn builtin() {
        let counted = counted("", "");
        for (ednum, expected) in [
            (3001 /* Imp */, Some(Counted::Monster)),
            (3006 /* Lost soul */, Some(Counted::Monster)),
            (3004 /* Zombieman */, Some(Counted::Monster)),
            (22 /* Dead cacodemon */, None),
            (2014 /* Health bonus */, Some(Counted::Item)),
            (2007 /* Clip */, None),
            (9046, Some(Counted::Secret)),
        ] {
            assert_eq!(counted.get(&ednum).copied(), expected, "{ednum}");
        }
        let heretic = counted_actors(&builtin_actors(true));
        assert_eq!(heretic.get(&66), Some(&Counted::Monster));
    }

    #[test]
    fn decorate() {
        let counted = counted(
            r#"
            #include "other" // actor Commented 20 { Monster }
            ACTOR BigImp : DoomImp 30001 { Health 500 States { Spawn: TROO A 1 Loop } }
            actor "Statue" : BigImp 30002 { -COUNTKILL +SOLID }
            actor Ghost 30003 { Tag "Monster" SeeSound monster/see }
            actor Turret 30004 { Monster +FRIENDLY }
            actor Gem : CustomInventory 30005 { +COUNTITEM }
            actor Corpse : BigImp 30006 { Skip_Super }
            actor Soul replaces LostSoul { States { Spawn: TNT1 A 0 } }
            actor Spawner : RandomSpawner 30007 { DropItem "BigImp" DropItem "Demon", 255, 2 }
            actor Mixed : RandomSpawner 30008 { DropItem "BigImp" DropItem "Statue" }
            "#,
            "",
        );
        for (ednum, expected) in [
            (20, None),
            (30001, Some(Counted::Monster)),
            (30002, None),
            (30003, None),
            (30004, None),
            (30005, Some(Counted::Item)),
            (30006, None),
            (3006, None),
            (30007, Some(Counted::Monster)),
            (30008, None),
        ] {
            assert_eq!(counted.get(&ednum).copied(), expected, "{ednum}");
        }
    }

    #[test]
    fn zscript() {
        let counted = counted(
            r#"
            version "4.10"
            class Brute : Actor {
                int monster;
                Default { Monster; +FLOAT; Tag "}"; }
                override void Tick() { if (a) { b = x +COUNTITEM; } }
            }
            extend class Brute { void Foo() {} }
            class Child : Brute { Default { Health 5; } }
            struct S { int a; }
            class Pet : Brute replaces Demon { Default { -COUNTKILL } }
            "#,
            "DoomEdNums { \n 30001 = Child\n 30002 = \"Brute\", 1\n 3001 = None\n }",
        );
        for (ednum, expected) in [
            (30001, Some(Counted::Monster)),
            (30002, Some(Counted::Monster)),
            (3001, None),
            (3002 /* Demon */, None),
        ] {
            assert_eq!(counted.get(&ednum).copied(), expected, "{ednum}");
        }
    }

    #[test]
    fn cycles_end() {
        let text = "actor A : B replaces B 30001 {} actor B : A replaces A {}
            actor C : RandomSpawner 30002 { DropItem C }";
        assert_eq!(counted(text, "").get(&30001), None);
    }
}
