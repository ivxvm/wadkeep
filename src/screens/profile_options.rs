//! Profile options section, with its hotkeys.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Styled, Stylize},
    text::Line,
    widgets::{Block, List, Padding},
};
use std::path::Path;

use crate::{
    State,
    complevel::complevel_name,
    helpers::cycle,
    profile::{Profile, WrapperMode, extra_complevel, extra_skill, extra_tics},
    screens::proton_picker::open_proton_picker,
    sourceport::Longtics,
    warp::{SKILLS, skill_name},
};

/// Its hotkeys are handled by `handle_profile_option_key`. `is_warp` is as in `launch_skill`.
pub fn render_profile_options(
    state: &State,
    frame: &mut Frame,
    area: Rect,
    profile: Option<&Profile>,
    is_warp: bool,
) {
    let complevel_style = match profile {
        Some(p) if !p.supports_complevel() => state.theme.placeholder,
        Some(p) if p.usable_complevel().is_some() => state.theme.wrapper_on,
        _ => state.theme.file_secondary,
    };
    let complevel = profile
        .map_or("Auto".into(), complevel_label)
        .set_style(complevel_style);
    let skill_style = match profile.and_then(|p| p.skill) {
        Some(_) => state.theme.wrapper_on,
        None => state.theme.file_secondary,
    };
    let skill = profile
        .map_or("Auto".into(), |p| launch_skill_label(p, is_warp))
        .set_style(skill_style);
    let tics_style = match profile {
        Some(p) if p.longtics_choices().len() == 1 => state.theme.placeholder,
        Some(p) if p.usable_longtics().is_some() => state.theme.wrapper_on,
        _ => state.theme.file_secondary,
    };
    let tics = profile
        .map_or("Auto".into(), tics_label)
        .set_style(tics_style);
    let profile_options_block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(Line::from(vec![
            " Profile options ".set_style(state.theme.block_header),
        ]));
    frame.render_widget(&profile_options_block, area);
    frame.render_widget(
        List::new(vec![
            Line::from(vec![
                "Ctrl+L: ".fg(state.theme.hotkey_fg),
                "Complevel: ".into(),
                complevel,
            ]),
            Line::from(vec![
                "Ctrl+S: ".fg(state.theme.hotkey_fg),
                "Skill:     ".into(),
                skill,
            ]),
            Line::from(vec![
                "Ctrl+T: ".fg(state.theme.hotkey_fg),
                "Tics:      ".into(),
                tics,
            ]),
            Line::from(vec![
                "Ctrl+U: ".fg(state.theme.hotkey_fg),
                "Umu-Run:   ".into(),
                profile
                    .and_then(|p| p.umu_protonpath.as_ref())
                    .and_then(|p| {
                        Path::new(p)
                            .file_name()
                            .and_then(|s| s.to_str())
                            .map(|s| s.to_string())
                    })
                    .map_or("No".set_style(state.theme.wrapper_off), |p| {
                        p.set_style(state.theme.proton_version)
                    }),
            ]),
            Line::from(vec![
                "Ctrl+P: ".fg(state.theme.hotkey_fg),
                "Prime-Run: ".into(),
                profile
                    .and_then(|p| {
                        p.primerun_mode
                            .map(|m| m.to_string().set_style(state.theme.wrapper_on))
                    })
                    .unwrap_or("No".set_style(state.theme.wrapper_off)),
            ]),
            Line::from(vec![
                "Ctrl+H: ".fg(state.theme.hotkey_fg),
                "Mangohud:  ".into(),
                profile
                    .and_then(|p| {
                        p.mangohud_mode
                            .map(|m| m.to_string().set_style(state.theme.wrapper_on))
                    })
                    .unwrap_or("No".set_style(state.theme.wrapper_off)),
            ]),
        ]),
        profile_options_block.inner(area),
    );
}

/// Changes a profile option by its hotkey, `false` if `key` isn't one.
pub fn handle_profile_option_key(key: &KeyEvent, state: &mut State) -> bool {
    if !key.modifiers.contains(KeyModifiers::CONTROL) {
        return false;
    }
    let Some(profile) = state.profiles.get_mut(state.active_profile_idx) else {
        return false;
    };
    match key.code {
        KeyCode::Char('l') => {
            if profile.supports_complevel() {
                profile.complevel = cycle(&profile.complevel_choices(), profile.complevel);
            }
        }
        KeyCode::Char('s') => {
            let skills: Vec<_> = std::iter::once(None).chain(SKILLS.map(Some)).collect();
            profile.skill = cycle(&skills, profile.skill);
        }
        KeyCode::Char('t') => {
            let choices = profile.longtics_choices();
            if choices.len() > 1 {
                profile.longtics = cycle(&choices, profile.usable_longtics());
            }
        }
        KeyCode::Char('u') => open_proton_picker(state),
        KeyCode::Char('p') => {
            profile.primerun_mode = cycle(&WrapperMode::ALL, profile.primerun_mode);
        }
        KeyCode::Char('h') /* Ctrl+M is Enter in many terminals */ => {
            profile.mangohud_mode = cycle(&WrapperMode::ALL, profile.mangohud_mode);
        }
        _ => return false,
    }
    true
}

/// What a launch passes: "Boom", "Auto (Boom)" if chosen automatically, just "Auto" if
/// nothing is passed, or the extra args' own argument.
pub fn complevel_label(profile: &Profile) -> String {
    if let Some(arg) = extra_complevel(&profile.extra_args_list()) {
        return format!("{arg} (extra args)");
    }
    if !profile.supports_complevel() {
        return "Not supported".to_string();
    }
    let passed = profile
        .launch_complevel(profile.recording)
        .map(complevel_name);
    match (passed, profile.usable_complevel()) {
        (Some(name), Some(_)) => name.to_string(),
        (Some(name), None) => format!("Auto ({name})"),
        (None, _) => "Auto".to_string(),
    }
}

/// Like `complevel_label`: "4: Ultra-Violence", "Auto (4: Ultra-Violence)" or "Auto".
pub fn launch_skill_label(profile: &Profile, is_warp: bool) -> String {
    if let Some(arg) = extra_skill(&profile.extra_args_list()) {
        return format!("{arg} (extra args)");
    }
    let passed =
        (profile.launch_skill(profile.recording, is_warp)).map(|s| skill_label(profile, s));
    match (passed, profile.skill) {
        (Some(label), Some(_)) => label,
        (Some(label), None) => format!("Auto ({label})"),
        (None, _) => "Auto".to_string(),
    }
}

fn skill_label(profile: &Profile, skill: u8) -> String {
    match skill_name(skill, profile.iwad.as_deref()) {
        Some(name) => format!("{skill}: {name}"),
        None => skill.to_string(),
    }
}

/// Like `complevel_label`: "Long", "Short", "Auto (Long)" or "Auto"; "Long only" if it's fixed.
pub fn tics_label(profile: &Profile) -> String {
    if let Some(arg) = extra_tics(&profile.extra_args_list()) {
        return format!("{arg} (extra args)");
    }
    let label = match profile.usable_longtics() {
        Some(true) => "Long",
        Some(false) => "Short",
        None if profile.longtics_choices().len() == 1 => match profile.longtics_support() {
            Longtics::Always => "Long only",
            _ => "Not supported",
        },
        None if !profile.recording => "Auto",
        None if profile.records_longtics() => "Auto (Long)",
        None => "Auto (Short)",
    };
    label.to_string()
}
