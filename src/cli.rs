use std::{
    fmt::Display,
    io::{IsTerminal, Write},
    path::Path,
    sync::OnceLock,
};

use crate::{
    State,
    archive::archive_profile,
    components::sectioned_list::uses_annotation,
    helpers::format_playtime,
    launch::{IGNORED_PROTON_WARNING, Run, needs_sourceport_and_iwad, play_profile},
    profile::{Launch, Profile, WrapperMode},
    screens::{
        iwad_picker::collect_profile_iwads,
        main_screen::{STATS_DATE_FORMAT, create_new_profile},
        profile_options::{complevel_label, launch_skill_label, tics_label},
        proton_picker::find_installed_proton_runners,
        sourceport_picker::collect_profile_sourceports,
    },
    sourceport::{FlatpakApp, Sourceport, find_installed_flatpak_apps, flatpak_label},
    titles::{check_title, load_profile_files, refresh_profile},
};

pub enum FilesAction {
    List,
    Add {
        paths: Vec<String>,
    },
    /// `query` as in `select`, matching file names
    Delete {
        query: String,
    },
}

pub enum ExtraAction {
    Print,
    Clear,
    Set { args: Vec<String> },
}

pub enum Command {
    Help,
    List,
    Add {
        title: Option<String>,
        empty: bool,
    },
    Select {
        query: String,
    },
    /// `query` as in `select`; the selected profile when `None`
    Edit {
        query: Option<String>,
    },
    /// `query` as in `select`; the selected profile when `None`
    Files {
        query: Option<String>,
        action: FilesAction,
    },
    /// `query` as in `select`; the selected profile when `None`
    Run {
        query: Option<String>,
    },
    /// `query` as in `select`; the selected profile when `None`
    Info {
        query: Option<String>,
    },
    /// `query` as in `select`; the selected profile when `None`
    Cmd {
        query: Option<String>,
        /// Works on the extra args instead of printing the commandline
        extra: Option<ExtraAction>,
    },
    /// `query` as in `select`; the selected profile when `None`
    Delete {
        query: Option<String>,
        force: bool,
    },
}

const COMMANDS: &[(&str, &str)] = &[
    ("list", "List profiles, * marks the selected one"),
    (
        "info [INDEX|NAME]",
        "Print details of the selected profile, or one found as with select",
    ),
    ("select <INDEX>", "Select a profile by its index from list"),
    (
        "select <NAME>",
        "Select a profile by name (case-insensitive, partial match)",
    ),
    (
        "add [TITLE]",
        "Add a profile and select it, asking for its sourceport, IWAD and Proton",
    ),
    (
        "add [TITLE] -e|--empty",
        "Add a profile without sourceport, IWAD and Proton, silently",
    ),
    (
        "edit [INDEX|NAME]",
        "Change the sourceport, IWAD and Proton of the selected profile, or one found as with select",
    ),
    (
        "files [INDEX|NAME]",
        "List files of the selected profile, or one found as with select",
    ),
    ("files [INDEX|NAME] add <PATH>...", "Add files to it"),
    (
        "files [INDEX|NAME] delete <INDEX|NAME>",
        "Remove a file from it, found by index or partial file name",
    ),
    (
        "delete [-f|--force]",
        "Delete the selected profile; --force skips confirmation",
    ),
    (
        "delete <INDEX|NAME> [-f]",
        "Delete a profile found the same way as with select",
    ),
    (
        "run [INDEX|NAME]",
        "Run the selected profile, or one found the same way as with select",
    ),
    (
        "cmd [INDEX|NAME]",
        "Print the commandline of the selected profile, or one found as with select",
    ),
    ("cmd [INDEX|NAME] extra", "Print its extra commandline args"),
    (
        "cmd [INDEX|NAME] extra <ARGS>...",
        "Replace its extra commandline args",
    ),
    (
        "cmd [INDEX|NAME] extra -c|--clear",
        "Clear its extra commandline args",
    ),
    ("help", "Print help"),
];

const OPTIONS: &[(&str, &str)] = &[
    ("-c, --config <PATH>", "Use this config file"),
    ("-h, --help", "Print help"),
];

// Standard ANSI codes only, so the terminal's color theme applies.
// Menus and the profile list follow the TUI's native theme:
const BOLD: &str = "1";
const RED: &str = "31"; // file_error
const HOTKEY: &str = "33"; // hotkey_fg, yellow
const CYAN: &str = "36"; // wrapper_off
const BLUE: &str = "34"; // file_secondary
const MAGENTA: &str = "35"; // sourceport, proton_version
const DARK_GRAY: &str = "90"; // proton_annotation, placeholder
// Everything else follows cargo and its clap help:
const HEADER: &str = "1;92";
const LITERAL: &str = "1;96";
const PLACEHOLDER: &str = "36";
const ERROR: &str = "1;91";
const WARN: &str = "1;93";
const GOOD: &str = "1;92";
const VALID: &str = "1;96";

fn usage() -> String {
    format!(
        "{} {}",
        paint(HEADER, "Usage:"),
        style_spec("wadkeep [OPTIONS] [COMMAND]")
    )
}

/// Styles a command or option spec as clap does, token by token: ones with `<VALUE>`s or
/// upper-case words, such as `[TITLE]`, as placeholders, the rest, such as `[-f|--force]`,
/// as literals.
fn style_spec(spec: &str) -> String {
    let mut styled = String::new();
    for (i, token) in spec.split(' ').enumerate() {
        if i > 0 {
            styled.push(' ');
        }
        let (token, comma) = match token.strip_suffix(',') {
            Some(token) => (token, ","),
            None => (token, ""),
        };
        let code = if token.contains('<') || token.chars().any(|c| c.is_ascii_uppercase()) {
            PLACEHOLDER
        } else {
            LITERAL
        };
        styled.push_str(&paint(code, token));
        styled.push_str(comma);
    }
    styled
}

pub fn print_help() {
    println!("Profile organizer and launcher for Doom engine games");
    println!();
    println!("{}", usage());
    for (heading, rows) in [("Commands:", COMMANDS), ("Options:", OPTIONS)] {
        let width = rows.iter().map(|(spec, _)| spec.len()).max().unwrap_or(0);
        println!();
        println!("{}", paint(HEADER, heading));
        for (spec, description) in rows {
            let padding = " ".repeat(width - spec.len());
            println!("  {}{padding}  {description}", style_spec(spec));
        }
    }
    println!();
    println!(
        "Without a command, {} opens the TUI.",
        paint(LITERAL, "wadkeep")
    );
}

pub fn print_usage_error(message: &str) {
    print_error(message);
    eprintln!();
    eprintln!("{}", usage());
    eprintln!();
    eprintln!("For more information, try {}.", quote("wadkeep help"));
}

pub fn print_error(message: &str) {
    eprintln!("{} {message}", paint(ERROR, "error:"));
}

pub fn print_warning(message: &str) {
    eprintln!("{} {message}", paint(WARN, "warning:"));
}

/// A value within a message, quoted as cargo does.
pub fn quote(value: impl Display) -> String {
    format!("`{value}`")
}

/// Off unless both stdout and stderr are terminals, or when NO_COLOR is set
/// (https://no-color.org).
fn color_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::io::stdout().is_terminal()
            && std::io::stderr().is_terminal()
            && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
    })
}

fn paint(code: &str, text: impl Display) -> String {
    let text = text.to_string();
    if color_enabled() && !text.is_empty() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text
    }
}

/// `1. label` with the number right-aligned to `max`'s width.
fn numbered(n: usize, max: usize, label: &str) -> String {
    let width = max.to_string().len();
    format!("{n:>width$}. {label}")
}

/// `annotation` follows the option in dark gray.
/// `annotation` follows the option in dark gray. The `current` one is marked `*` and bold,
/// as the selected profile in `list`.
fn print_option(n: usize, max: usize, code: &str, label: &str, annotation: &str, current: bool) {
    let (marker, code) = if current {
        ("* ", format!("{BOLD};{code}"))
    } else {
        ("  ", code.to_string())
    };
    println!(
        "{}{}",
        paint(&code, format!("{marker}{}", numbered(n, max, label))),
        paint(DARK_GRAY, annotation)
    );
}

fn missing_argument(spec: &str) -> String {
    format!(
        "the following required arguments were not provided:\n  {}",
        paint(VALID, spec)
    )
}

/// Parses what follows the command name.
pub fn parse_command(name: &str, args: Vec<String>) -> Result<Command, String> {
    let own_args = || {
        args.iter()
            .take_while(|a| !(name == "cmd" && *a == "extra"))
    };
    if own_args().any(|a| a == "-h" || a == "--help") {
        return Ok(Command::Help);
    }
    let unexpected = |arg: &str| format!("unexpected argument {} found", quote(arg));
    // The first argument past the `allowed` count
    let too_many = |args: &[String], allowed: usize| unexpected(&args[allowed]);
    match name {
        "help" => Ok(Command::Help),
        "list" if args.is_empty() => Ok(Command::List),
        "list" => Err(too_many(&args, 0)),
        "add" => {
            let (mut title, mut empty) = (None, false);
            for arg in args {
                match arg.as_str() {
                    "-e" | "--empty" => empty = true,
                    _ if arg.starts_with('-') || title.is_some() => return Err(unexpected(&arg)),
                    _ => title = Some(arg),
                }
            }
            Ok(Command::Add { title, empty })
        }
        "select" => match <[String; 1]>::try_from(args) {
            Ok([query]) => Ok(Command::Select { query }),
            Err(args) if args.is_empty() => Err(missing_argument("<INDEX|NAME>")),
            Err(args) => Err(too_many(&args, 1)),
        },
        "edit" if args.len() <= 1 => Ok(Command::Edit {
            query: args.into_iter().next(),
        }),
        "edit" => Err(too_many(&args, 1)),
        "files" => {
            let mut args = args.into_iter().peekable();
            let query = args.next_if(|a| a != "add" && a != "delete");
            let action = match args.next().as_deref() {
                None => FilesAction::List,
                Some("add") => {
                    let paths: Vec<String> = args.collect();
                    if paths.is_empty() {
                        return Err(missing_argument("<PATH>..."));
                    }
                    FilesAction::Add { paths }
                }
                Some("delete") => match (args.next(), args.next()) {
                    (Some(query), None) => FilesAction::Delete { query },
                    (None, _) => return Err(missing_argument("<INDEX|NAME>")),
                    (_, Some(extra)) => return Err(unexpected(&extra)),
                },
                Some(other) => return Err(unexpected(other)),
            };
            Ok(Command::Files { query, action })
        }
        "run" if args.len() <= 1 => Ok(Command::Run {
            query: args.into_iter().next(),
        }),
        "run" => Err(too_many(&args, 1)),
        "info" if args.len() <= 1 => Ok(Command::Info {
            query: args.into_iter().next(),
        }),
        "info" => Err(too_many(&args, 1)),
        "cmd" => {
            let mut args = args.into_iter().peekable();
            let query = args.next_if(|a| a != "extra");
            let extra = match args.next().as_deref() {
                None => None,
                Some("extra") => {
                    let args: Vec<String> = args.collect();
                    Some(match args.as_slice() {
                        [] => ExtraAction::Print,
                        [flag] if flag == "-c" || flag == "--clear" => ExtraAction::Clear,
                        _ => ExtraAction::Set { args },
                    })
                }
                Some(other) => return Err(unexpected(other)),
            };
            Ok(Command::Cmd { query, extra })
        }
        "delete" => {
            let (mut query, mut force) = (None, false);
            for arg in args {
                match arg.as_str() {
                    "-f" | "--force" => force = true,
                    _ if arg.starts_with('-') || query.is_some() => return Err(unexpected(&arg)),
                    _ => query = Some(arg),
                }
            }
            Ok(Command::Delete { query, force })
        }
        _ => Err(format!("unrecognized subcommand {}", quote(name))),
    }
}

/// Returns whether the state changed and needs saving.
pub fn run_command(command: Command, state: &mut State) -> Result<bool, String> {
    match command {
        Command::Help => {
            print_help();
            Ok(false)
        }
        Command::List => {
            list_profiles(state);
            Ok(false)
        }
        Command::Add { title, empty } => {
            let title = title.filter(|t| !t.trim().is_empty());
            if let Some(title) = &title {
                check_title(state, None, title.trim())?;
            }
            let (sourceport, iwad) = if empty {
                (None, None)
            } else {
                (pick_sourceport(state, None)?, pick_iwad(state, None)?)
            };
            let protonpath = if empty {
                None
            } else {
                ask_proton(state, &sourceport, None)?
            };
            let mut profile = create_new_profile(state);
            profile.umu_protonpath = protonpath;
            profile.sourceport = sourceport.clone();
            profile.iwad = iwad.clone();
            state.profiles.push(profile);
            let idx = state.profiles.len() - 1;
            state.active_profile_idx = idx;
            refresh_profile(state, idx);
            state.last_sourceport = sourceport.or(state.last_sourceport.take());
            state.last_iwad_path = iwad.or(state.last_iwad_path.take());
            if let Some(title) = title {
                state.profiles[idx].set_title(&title);
            }
            if !empty {
                println!();
                println!(
                    "{} `{}`",
                    label("Added profile"),
                    state.profiles[idx].display_title()
                );
            }
            Ok(true)
        }
        Command::Select { query } => {
            state.active_profile_idx = find_profile(state, &query)?;
            let title = state.profiles[state.active_profile_idx].display_title();
            println!("{} `{title}`", label("Selected profile"));
            Ok(true)
        }
        Command::Edit { query } => {
            let idx = find_profile_or_selected(state, query)?;
            let current = &state.profiles[idx];
            let sourceport = pick_sourceport(state, Some(&current.sourceport))?;
            let iwad = pick_iwad(state, Some(&current.iwad))?;
            let current_protonpath = current.umu_protonpath.clone();
            let protonpath = ask_proton(state, &sourceport, current_protonpath.as_deref())?;
            if current_protonpath.is_some() && !proton_applies(&sourceport) {
                print_warning("umu-run turned off, as the sourceport is not a Windows executable");
            }
            let profile = &mut state.profiles[idx];
            profile.umu_protonpath = protonpath;
            profile.sourceport = sourceport.clone();
            profile.iwad = iwad.clone();
            refresh_profile(state, idx);
            println!();
            println!(
                "{} `{}`",
                label("Edited profile"),
                state.profiles[idx].display_title()
            );
            state.last_sourceport = sourceport.or(state.last_sourceport.take());
            state.last_iwad_path = iwad.or(state.last_iwad_path.take());
            Ok(true)
        }
        Command::Files { query, action } => {
            let idx = find_profile_or_selected(state, query)?;
            let profile = &mut state.profiles[idx];
            match action {
                FilesAction::List => {
                    load_profile_files(state, idx); // finds the primary file
                    list_files(&state.profiles[idx]);
                    Ok(false)
                }
                FilesAction::Add { paths } => {
                    let mut added = Vec::new();
                    for path in &paths {
                        let path = existing_file(path)?
                            .ok_or_else(|| format!("no such file {}", quote(path)))?;
                        added.push(path);
                    }
                    for path in added {
                        if profile.files.contains(&path) {
                            print_warning(&format!("{} is already added", quote(&path)));
                            continue;
                        }
                        println!("{} `{path}`", label("Added file"));
                        profile.files.push(path.clone());
                        state.last_file_path = Some(path);
                    }
                    refresh_profile(state, idx);
                    Ok(true)
                }
                FilesAction::Delete { query } => {
                    let names: Vec<&str> = profile.files.iter().map(|f| file_name(f)).collect();
                    let file_idx = find_by_query(&names, &query, "file")?;
                    let path = profile.files.remove(file_idx);
                    refresh_profile(state, idx);
                    println!("{} `{path}`", label("Deleted file"));
                    Ok(true)
                }
            }
        }
        Command::Run { query } => {
            let idx = find_profile_or_selected(state, query)?;
            let title = state.profiles[idx].display_title();
            println!("{} `{title}`", label("Running profile"));
            if state.profiles[idx].ignores_protonpath() {
                print_warning(IGNORED_PROTON_WARNING);
            }
            load_profile_files(state, idx); // finds the WAD's complevel
            play_profile(state, idx, Run::Play)?;
            Ok(true)
        }
        Command::Info { query } => {
            let idx = find_profile_or_selected(state, query)?;
            load_profile_files(state, idx); // finds the primary file
            print_profile_info(&state.profiles[idx]);
            Ok(false)
        }
        Command::Cmd {
            query,
            extra: Some(action),
        } => {
            let idx = find_profile_or_selected(state, query)?;
            let profile = &mut state.profiles[idx];
            match action {
                ExtraAction::Print => {
                    match extra_args(profile) {
                        Some(args) => println!("{args}"),
                        None => println!("{}", paint(DARK_GRAY, "No extra args")),
                    }
                    Ok(false)
                }
                ExtraAction::Clear => {
                    profile.extra_args = None;
                    println!("{}", label("Cleared extra args"));
                    Ok(true)
                }
                ExtraAction::Set { args } => {
                    let joined = shlex::try_join(args.iter().map(String::as_str))
                        .map_err(|e| format!("invalid extra args: {e}"))?;
                    profile.set_extra_args(&joined);
                    let args = extra_args(profile).unwrap_or_default();
                    println!("{} `{args}`", label("Set extra args"));
                    Ok(true)
                }
            }
        }
        Command::Cmd { query, extra: None } => {
            let idx = find_profile_or_selected(state, query)?;
            load_profile_files(state, idx); // finds the WAD's complevel
            let profile = &state.profiles[idx];
            let launch = Launch::Play {
                record: profile.recording,
                warp: None,
            };
            let cmd = profile
                .build_cmd(&state.profiles_dir, true, launch)
                .ok_or_else(|| needs_sourceport_and_iwad(profile.display_title()))?;
            println!("{cmd:?}"); // as the TUI copies it
            Ok(false)
        }
        Command::Delete { query, force } => {
            let idx = find_profile_or_selected(state, query)?;
            let title = state.profiles[idx].display_title().to_string();
            let question = format!("Delete profile `{title}`?");
            if !force && !confirm(&question)? {
                println!("{}", paint(DARK_GRAY, "Cancelled"));
                return Ok(false);
            }
            archive_profile(state, idx)?;
            // When the selected profile goes, the next one takes its index, or the previous
            // if it was last
            if idx < state.active_profile_idx {
                state.active_profile_idx -= 1;
            }
            state.active_profile_idx = state
                .active_profile_idx
                .min(state.profiles.len().saturating_sub(1));
            println!("{} `{title}`", label("Deleted profile"));
            Ok(true)
        }
    }
}

fn list_profiles(state: &State) {
    if state.profiles.is_empty() {
        println!("{}", paint(DARK_GRAY, "No profiles"));
        return;
    }
    let count = state.profiles.len();
    for (i, profile) in state.profiles.iter().enumerate() {
        let title = profile.display_title();
        if i == state.active_profile_idx {
            println!(
                "{}",
                paint(BOLD, format!("* {}", numbered(i + 1, count, title)))
            );
        } else {
            println!("  {}", numbered(i + 1, count, title));
        }
    }
}

/// Laid out as `cargo info` does: `key: value` lines, nested ones aligned on `=`.
fn print_profile_info(profile: &Profile) {
    let key = |key: &str| paint(HEADER, format!("{key}:"));
    let print_values = |rows: &[(&str, String)]| {
        let width = rows.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
        for (name, value) in rows {
            println!("  {name:<width$} = {value}");
        }
    };
    println!("{}", paint(HEADER, profile.display_title()));
    let sourceport = match &profile.sourceport {
        Some(sourceport) => {
            let (_, label, annotation) = sourceport_label(sourceport);
            label
                + &annotation
                + if sourceport.exists() {
                    ""
                } else {
                    " (missing)"
                }
        }
        None => "None".into(),
    };
    println!("{} {sourceport}", key("sourceport"));
    let iwad = match &profile.iwad {
        Some(iwad) if std::fs::exists(iwad).unwrap_or(false) => iwad.clone(),
        Some(iwad) => format!("{iwad} (missing)"),
        None => "None".into(),
    };
    println!("{} {iwad}", key("iwad"));
    if profile.files.is_empty() {
        println!("{} None", key("files"));
    } else {
        println!("{}", key("files"));
    }
    for file in &profile.files {
        let main = if profile.primary_file.as_deref() == Some(file) {
            " (main)"
        } else {
            ""
        };
        let missing = if std::fs::exists(file).unwrap_or(false) {
            ""
        } else {
            " (missing)"
        };
        println!("  {file}{main}{missing}");
    }

    let extra = extra_args(profile).unwrap_or_else(|| "None".into());
    println!("{} {extra}", key("extra args"));
    println!("{}", key("profile options"));
    let wrapper_mode = |mode: Option<WrapperMode>| mode.map_or("No".into(), |m| m.to_string());
    let proton = match &profile.umu_protonpath {
        Some(path) => {
            let name = Path::new(path)
                .file_name()
                .map_or(path.into(), |n| n.to_string_lossy());
            let ignored = if profile.ignores_protonpath() {
                " (ignored for flatpak)"
            } else {
                ""
            };
            format!("{name}{ignored}")
        }
        None => "No".into(),
    };
    print_values(&[
        ("complevel", complevel_label(profile, false)),
        ("skill", launch_skill_label(profile, false)),
        ("tics", tics_label(profile, false)),
        ("umu-run", proton),
        ("prime-run", wrapper_mode(profile.primerun_mode)),
        ("mangohud", wrapper_mode(profile.mangohud_mode)),
    ]);

    println!("{}", key("stats"));
    let last_played = profile.last_played.map_or_else(
        || "Never".to_string(),
        |t| t.format(STATS_DATE_FORMAT).to_string(),
    );
    print_values(&[
        (
            "last session",
            format_playtime(profile.last_session_playtime),
        ),
        ("total playtime", format_playtime(profile.total_playtime)),
        ("last played", last_played),
        (
            "created",
            profile.created_at.format(STATS_DATE_FORMAT).to_string(),
        ),
        ("levelstat entries", profile.levelstats.len().to_string()),
        ("recorded demos", profile.personal_demos.len().to_string()),
        ("external demos", profile.external_demos.len().to_string()),
    ]);
}

/// Shell-quoted only where needed, unlike the stored form.
fn extra_args(profile: &Profile) -> Option<String> {
    let args = profile.extra_args_list();
    let joined = shlex::try_join(args.iter().map(String::as_str));
    (!args.is_empty()).then(|| joined.unwrap_or_else(|_| args.join(" ")))
}

fn file_name(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
}

fn list_files(profile: &Profile) {
    if profile.files.is_empty() {
        println!("{}", paint(DARK_GRAY, "No files"));
        return;
    }
    let count = profile.files.len();
    for (i, file) in profile.files.iter().enumerate() {
        let line = numbered(i + 1, count, file);
        let (line, annotation) = if !std::fs::exists(file).unwrap_or(false) {
            (paint(RED, line), " (missing)")
        } else if profile.primary_file.as_deref() == Some(file) {
            (paint(BOLD, line), " (main)")
        } else {
            (line, "")
        };
        println!("  {line}{}", paint(DARK_GRAY, annotation));
    }
}

fn find_profile_or_selected(state: &State, query: Option<String>) -> Result<usize, String> {
    match query {
        Some(query) => find_profile(state, &query),
        None if state.profiles.is_empty() => Err("no profile selected".into()),
        None => Ok(state.active_profile_idx),
    }
}

fn find_profile(state: &State, query: &str) -> Result<usize, String> {
    let titles: Vec<&str> = state.profiles.iter().map(Profile::display_title).collect();
    find_by_query(&titles, query, "profile")
}

/// `query` is a 1-based index, an exact name, or a unique part of a name; names match
/// case-insensitively.
fn find_by_query(names: &[&str], query: &str, noun: &str) -> Result<usize, String> {
    if let Ok(index) = query.parse::<usize>() {
        return match index {
            1.. if index <= names.len() => Ok(index - 1),
            _ => Err(format!(
                "no {noun} at index {}, there are {}",
                quote(index),
                names.len()
            )),
        };
    }
    let lowercase_query = query.to_lowercase();
    let lowercase_names: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    if let Some(idx) = lowercase_names.iter().position(|n| *n == lowercase_query) {
        return Ok(idx);
    }
    let matches: Vec<usize> = (0..names.len())
        .filter(|&i| lowercase_names[i].contains(&lowercase_query))
        .collect();
    match matches[..] {
        [idx] => Ok(idx),
        [] => Err(format!("no {noun} matches {}", quote(query))),
        _ => Err(matches.iter().fold(
            format!("several {noun}s match {}:", quote(query)),
            |msg, &i| format!("{msg}\n  {}", numbered(i + 1, names.len(), names[i])),
        )),
    }
}

/// Color code, text and annotation, as listed in menus.
fn sourceport_label(sourceport: &Sourceport) -> (&'static str, String, String) {
    match sourceport {
        Sourceport::Executable(path) if sourceport.exists() => {
            (MAGENTA, path.clone(), String::new())
        }
        Sourceport::Executable(path) => (RED, path.clone(), String::new()),
        Sourceport::Flatpak {
            flatpak,
            name,
            command,
        } => {
            let (name, id) = flatpak_label(flatpak, name.as_deref(), command.as_deref());
            (MAGENTA, name, id)
        }
    }
}

fn iwad_code(iwad: &str) -> &'static str {
    if std::fs::exists(iwad).unwrap_or(false) {
        BLUE
    } else {
        RED
    }
}

/// Leads a command's result, e.g. "Selected profile".
fn label(text: &str) -> String {
    paint(GOOD, text)
}

fn print_heading(heading: &str) {
    println!();
    println!("{}", paint(HEADER, heading));
}

/// With `current`, as when editing, shows it and keeps it on empty input.
fn pick_sourceport(
    state: &State,
    current: Option<&Option<Sourceport>>,
) -> Result<Option<Sourceport>, String> {
    let sourceports = collect_profile_sourceports(state);
    let max = sourceports.len() + 2;
    loop {
        print_heading("Sourceport");
        print_option(1, max, HOTKEY, "Select from file system", "", false);
        print_option(2, max, HOTKEY, "Select from flatpak", "", false);
        if !sourceports.is_empty() {
            print_heading("Select from existing profiles");
        }
        for (i, (sourceport, uses)) in sourceports.iter().enumerate() {
            let (code, label, annotation) = sourceport_label(sourceport);
            let uses = uses_annotation(*uses).unwrap_or_default();
            let is_current = current.and_then(Option::as_ref) == Some(sourceport);
            print_option(i + 3, max, code, &label, &(annotation + &uses), is_current);
        }
        println!();
        print_option(0, max, CYAN, "None", "", current == Some(&None));
        match ask_choice(max, current.is_some())? {
            None => return Ok(current.cloned().flatten()),
            Some(0) => return Ok(None),
            Some(1) => {
                if let Some(path) = ask_path()? {
                    return Ok(Some(Sourceport::Executable(path)));
                }
            }
            Some(2) => {
                if let Some(sourceport) = pick_flatpak()? {
                    return Ok(Some(sourceport));
                }
            }
            Some(n) => return Ok(Some(sourceports[n - 3].0.clone())),
        }
    }
}

/// `None` goes back to the sourceport menu.
fn pick_flatpak() -> Result<Option<Sourceport>, String> {
    let apps = find_installed_flatpak_apps();
    let (known, others): (Vec<_>, Vec<_>) = apps
        .iter()
        .enumerate()
        .partition(|(_, app)| app.is_known_sourceport());
    let max = apps.len();
    let print_app = |(i, app): (usize, &FlatpakApp)| {
        let (name, id) = flatpak_label(&app.id, Some(&app.name), app.command.as_deref());
        print_option(i + 1, max, MAGENTA, &name, &id, false);
    };
    if apps.is_empty() {
        print_heading("Flatpak");
        println!("{}", paint(DARK_GRAY, "No flatpak apps found"));
        return Ok(None);
    }
    if !known.is_empty() {
        print_heading("Known sourceports");
        known.into_iter().for_each(print_app);
    }
    if !others.is_empty() {
        print_heading(if max == others.len() {
            "Flatpak"
        } else {
            "Other"
        });
        others.into_iter().for_each(print_app);
    }
    println!();
    print_option(0, max, CYAN, "Back", "", false);
    Ok(match ask_choice(max, false)? {
        Some(n) if n > 0 => Some(apps[n - 1].to_sourceport()),
        _ => None,
    })
}

/// With `current`, as when editing, shows it and keeps it on empty input.
fn pick_iwad(state: &State, current: Option<&Option<String>>) -> Result<Option<String>, String> {
    let iwads = collect_profile_iwads(state);
    let max = iwads.len() + 1;
    loop {
        print_heading("IWAD");
        print_option(1, max, HOTKEY, "Select from file system", "", false);
        if !iwads.is_empty() {
            print_heading("Select from existing profiles");
        }
        for (i, (iwad, uses)) in iwads.iter().enumerate() {
            let uses = uses_annotation(*uses).unwrap_or_default();
            let is_current = current.and_then(Option::as_ref) == Some(iwad);
            print_option(i + 2, max, iwad_code(iwad), iwad, &uses, is_current);
        }
        println!();
        print_option(0, max, CYAN, "None", "", current == Some(&None));
        match ask_choice(max, current.is_some())? {
            None => return Ok(current.cloned().flatten()),
            Some(0) => return Ok(None),
            Some(1) => {
                if let Some(path) = ask_path()? {
                    return Ok(Some(path));
                }
            }
            Some(n) => return Ok(Some(iwads[n - 2].0.clone())),
        }
    }
}

/// Only Windows builds need Proton.
fn proton_applies(sourceport: &Option<Sourceport>) -> bool {
    (sourceport.as_ref()).is_some_and(Sourceport::is_windows_executable)
}

/// Proton for `sourceport`, if it applies: picked from the list straight away when there's
/// a `current` one, which empty input keeps, else only if wanted.
fn ask_proton(
    state: &State,
    sourceport: &Option<Sourceport>,
    current: Option<&str>,
) -> Result<Option<String>, String> {
    if !proton_applies(sourceport) {
        return Ok(None);
    }
    if current.is_none() {
        println!();
        if !confirm("Configure Proton?")? {
            return Ok(None);
        }
    }
    let runners = find_installed_proton_runners();
    let max = runners.len();
    // Runners are sorted by source, so each section is a contiguous run
    let mut source = None;
    for (i, runner) in runners.iter().enumerate() {
        if source != Some(runner.source) {
            source = Some(runner.source);
            print_heading(&format!("Proton ({})", runner.source.label()));
        }
        let path = runner.path.to_string_lossy();
        let uses = (state.profiles.iter())
            .filter(|p| p.umu_protonpath.as_deref() == Some(&path))
            .count();
        let uses = uses_annotation(uses).unwrap_or_default();
        let is_current = current == Some(&path);
        print_option(i + 1, max, MAGENTA, runner.name(), &uses, is_current);
    }
    println!();
    print_option(0, max, CYAN, "None", "", false);
    Ok(match ask_choice(max, current.is_some())? {
        None => current.map(String::from),
        Some(0) => None,
        Some(n) => Some(runners[n - 1].path.to_string_lossy().into_owned()),
    })
}

/// Asks until it gets a number up to `max`. Empty input and EOF give `None` with
/// `can_keep`, as when editing, else 0.
fn ask_choice(max: usize, can_keep: bool) -> Result<Option<usize>, String> {
    let hint = if can_keep {
        format!("Number (0-{max}), or empty to keep current")
    } else {
        format!("Number (0-{max})")
    };
    let question = prompt(&hint);
    let empty = if can_keep { None } else { Some(0) };
    println!();
    loop {
        let Some(answer) = read_answer(&question)? else {
            println!();
            return Ok(empty);
        };
        if answer.is_empty() {
            return Ok(empty);
        }
        match answer.parse::<usize>() {
            Ok(n) if n <= max => return Ok(Some(n)),
            Ok(n) => print_error(&format!("no option {}", quote(n))),
            Err(_) => print_error(&format!("invalid number {}", quote(answer))),
        }
    }
}

/// Asks until it gets a path to an existing file; `None` when left empty.
fn ask_path() -> Result<Option<String>, String> {
    let question = prompt("Path, or empty to go back");
    println!();
    loop {
        let Some(answer) = read_answer(&question)?.filter(|a| !a.is_empty()) else {
            return Ok(None);
        };
        match existing_file(&answer)? {
            Some(path) => return Ok(Some(path)),
            None => print_error(&format!("no such file {}", quote(answer))),
        }
    }
}

/// Absolute path, with `~/` expanded, if `input` names an existing file.
fn existing_file(input: &str) -> Result<Option<String>, String> {
    let path = match (input.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => input.into(),
    };
    if !path.is_file() {
        return Ok(None);
    }
    let path = std::path::absolute(&path).map_err(|e| e.to_string())?;
    Ok(Some(path.display().to_string()))
}

fn prompt(hint: &str) -> String {
    paint(DARK_GRAY, format!("{hint} > "))
}

/// Trimmed line from stdin, `None` at EOF.
fn read_answer(question: &str) -> Result<Option<String>, String> {
    print!("{question}");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let mut answer = String::new();
    let read = std::io::stdin()
        .read_line(&mut answer)
        .map_err(|e| e.to_string())?;
    Ok((read > 0).then(|| answer.trim().to_string()))
}

fn confirm(question: &str) -> Result<bool, String> {
    let answer =
        read_answer(&format!("{question} {} ", paint(DARK_GRAY, "[y/N]")))?.unwrap_or_default();
    Ok(matches!(answer.to_lowercase().as_str(), "y" | "yes"))
}
