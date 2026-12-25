//! Demo options section of the warp screen, with its hotkeys.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Styled, Stylize},
    text::Line,
    widgets::{Block, List, Padding},
};

use crate::{
    State,
    complevel::complevel_name,
    helpers::cycle,
    profile::{Profile, extra_complevel, extra_skill, extra_tics},
    sourceport::Longtics,
    warp::{SKILLS, skill_name},
};

/// Its hotkeys are handled by `handle_demo_option_key`.
pub fn render_demo_options(state: &State, frame: &mut Frame, area: Rect, profile: &Profile) {
    let complevel_style = match profile.usable_complevel() {
        _ if !profile.supports_complevel() => state.theme.placeholder,
        Some(_) => state.theme.wrapper_on,
        None => state.theme.file_secondary,
    };
    let skill_style = match profile.warp.skill {
        Some(_) => state.theme.wrapper_on,
        None => state.theme.file_secondary,
    };
    let tics_style = match profile.usable_longtics() {
        _ if profile.longtics_choices().len() == 1 => state.theme.placeholder,
        Some(_) => state.theme.wrapper_on,
        None => state.theme.file_secondary,
    };
    let recording_style = match profile {
        p if !p.supports_demos() => state.theme.placeholder,
        p if p.recording => state.theme.wrapper_on,
        _ => state.theme.wrapper_off,
    };
    let block = Block::bordered()
        .border_style(state.theme.block_border)
        .padding(Padding::uniform(1))
        .title(" Demo options ".set_style(state.theme.block_header));
    frame.render_widget(&block, area);
    let lines = vec![
        Line::from(vec![
            "R: ".fg(state.theme.hotkey_fg),
            "Recording: ".into(),
            recording_label(profile).set_style(recording_style),
        ]),
        Line::from(vec![
            "L: ".fg(state.theme.hotkey_fg),
            "Complevel: ".into(),
            complevel_label(profile).set_style(complevel_style),
        ]),
        Line::from(vec![
            "S: ".fg(state.theme.hotkey_fg),
            "Skill:     ".into(),
            launch_skill_label(profile).set_style(skill_style),
        ]),
        Line::from(vec![
            "T: ".fg(state.theme.hotkey_fg),
            "Tics:      ".into(),
            tics_label(profile).set_style(tics_style),
        ]),
    ];
    frame.render_widget(List::new(lines), block.inner(area));
}

/// Changes a demo option by its hotkey, `false` if `key` isn't one of those shown.
pub fn handle_demo_option_key(key: &KeyEvent, profile: &mut Profile) -> bool {
    match key.code {
        KeyCode::Char('r') => {
            if profile.supports_demos() {
                profile.recording = !profile.recording;
            }
        }
        KeyCode::Char('l') => {
            if profile.supports_complevel() {
                profile.warp.complevel =
                    cycle(&profile.complevel_choices(), profile.warp.complevel);
            }
        }
        KeyCode::Char('s') => {
            let skills: Vec<_> = std::iter::once(None).chain(SKILLS.map(Some)).collect();
            profile.warp.skill = cycle(&skills, profile.warp.skill);
        }
        KeyCode::Char('t') => {
            let choices = profile.longtics_choices();
            if choices.len() > 1 {
                profile.warp.longtics = cycle(&choices, profile.usable_longtics());
            }
        }
        _ => return false,
    }
    true
}

fn recording_label(profile: &Profile) -> &'static str {
    match profile.recording {
        _ if !profile.supports_demos() => "Not supported",
        true => "On",
        false => "Off",
    }
}

/// What a warp passes: "Boom", "Auto (Boom)" if chosen automatically, just "Auto" if
/// nothing is passed, or the extra args' own argument.
fn complevel_label(profile: &Profile) -> String {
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

/// Like `complevel_label`: "4: Ultra-Violence" or "Auto (4: Ultra-Violence)".
fn launch_skill_label(profile: &Profile) -> String {
    if let Some(arg) = extra_skill(&profile.extra_args_list()) {
        return format!("{arg} (extra args)");
    }
    let label = skill_label(profile, profile.launch_skill());
    match profile.warp.skill {
        Some(_) => label,
        None => format!("Auto ({label})"),
    }
}

fn skill_label(profile: &Profile, skill: u8) -> String {
    match skill_name(skill, profile.iwad.as_deref()) {
        Some(name) => format!("{skill}: {name}"),
        None => skill.to_string(),
    }
}

/// Like `complevel_label`: "Long", "Short", "Auto (Long)" or "Auto"; "Long only" if it's fixed.
fn tics_label(profile: &Profile) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{complevel::Complevel, sourceport::Sourceport};

    #[test]
    fn labels() {
        let mut profile = Profile {
            sourceport: Some(Sourceport::Executable("/usr/bin/dsda-doom".into())),
            ..Default::default()
        };
        assert_eq!(complevel_label(&profile), "Auto");
        assert_eq!(launch_skill_label(&profile), "Auto (4: Ultra-Violence)");
        assert_eq!(tics_label(&profile), "Auto");

        profile.recording = true;
        assert_eq!(complevel_label(&profile), "Auto (MBF21)");
        assert_eq!(tics_label(&profile), "Auto (Long)");
        profile.wad_complevel = Some(Complevel::Boom);
        assert_eq!(complevel_label(&profile), "Auto (Boom)");
        assert_eq!(tics_label(&profile), "Auto (Short)");
        profile.warp.longtics = Some(true); // Not allowed by Boom
        assert_eq!(tics_label(&profile), "Auto (Short)");
        profile.warp.longtics = Some(false);
        assert_eq!(tics_label(&profile), "Short");

        profile.set_extra_args("-cl 11 -uv");
        assert_eq!(complevel_label(&profile), "-cl 11 (extra args)");
        assert_eq!(launch_skill_label(&profile), "-uv (extra args)");
        profile.extra_args = None;

        profile.warp.complevel = Some(Complevel::Mbf21);
        profile.warp.skill = Some(4);
        assert_eq!(complevel_label(&profile), "MBF21");
        assert_eq!(launch_skill_label(&profile), "4: Ultra-Violence");
        profile.iwad = Some("/g/heretic.wad".into());
        assert_eq!(complevel_label(&profile), "Not supported");
    }
}
