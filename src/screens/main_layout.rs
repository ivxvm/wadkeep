use ratatui::layout::{
    Constraint::{Fill, Length, Min},
    Layout, Rect,
};

pub const SECTION_CHROME: u16 = 4; // Borders + padding
const GLOBAL_OPTIONS_HEIGHT: u16 = 4 + SECTION_CHROME;
const PROFILE_OPTIONS_HEIGHT: u16 = 6 + SECTION_CHROME;
const DEMOS_HEIGHT: u16 = 3 + SECTION_CHROME;
const STATS_HEIGHT: u16 = 5 + SECTION_CHROME;
// One content line; with less room a shrinkable section is hidden
const SHRUNK_MIN_HEIGHT: u16 = 1 + SECTION_CHROME;
// With less room, levelstat is hidden
const LEVELSTAT_MIN_HEIGHT: u16 = 2 + SECTION_CHROME;
// Below this, the base commandline collapses to make room for profiles
const MIN_PROFILE_ROWS: u16 = 5;

/// A section that can be hidden from the main page for lack of room
#[derive(Clone, Copy, PartialEq)]
pub enum Section {
    Stats,
    Levelstat,
    Demos,
    ProfileOptions,
    GlobalOptions,
}

pub struct MainLayout {
    pub profiles_area: Rect,
    pub sourceport_area: Rect,
    pub iwad_area: Rect,
    pub files_area: Rect,
    pub profile_options_area: Rect,
    /// `None` without demos, or without room for them
    pub demos_area: Option<Rect>,
    pub stats_area: Rect,
    /// `None` without levelstat, or without room for it
    pub levelstat_area: Option<Rect>,
    pub commandline_area: Rect,
    pub global_options_area: Rect,
    /// Base commandline is shown as "..." so that extra args fit
    pub commandline_collapsed: bool,
    /// Sections left without room
    pub hidden_sections: Vec<Section>,
}

impl MainLayout {
    /// Profiles on the left with commandline and global options below them, details on the right.
    /// The base commandline is collapsed if it would leave fewer than `MIN_PROFILE_ROWS`,
    /// and global options are hidden if not even one profile row would be left. If profiles leave
    /// room, a shorter commandline grows to line up with demos stacked above profile options.
    /// `commandline_height` gives the commandline section's height (chrome included) at a
    /// width, collapsed or not.
    /// Sourceport, IWAD and files always get their full height; stats, levelstat, demos and
    /// profile options are stacked below them, profile options at the bottom. Levelstat is hidden
    /// first, below `LEVELSTAT_MIN_HEIGHT`, then demos shrink or hide, then stats, then
    /// profile options.
    /// Levelstat and demos split the spare height evenly, demos keeping their full height;
    /// without levelstat, demos, or stats without both, grow to the commandline height if
    /// files leave room.
    pub fn build(
        area: Rect,
        files_count: usize,
        profiles_count: usize,
        with_demos: bool,
        with_levelstat: bool,
        commandline_height: impl Fn(u16, bool) -> u16,
    ) -> Self {
        let [left_area, details_area] = Layout::horizontal([Fill(1); 2]).areas(area);

        let below_profiles = |commandline_height, global_options_height| {
            Layout::vertical([
                Fill(1),
                Length(commandline_height),
                Length(global_options_height),
            ])
            .areas(left_area)
        };
        let full_commandline_height = commandline_height(left_area.width, false);
        let collapsed_commandline_height = commandline_height(left_area.width, true);
        let mut commandline_collapsed = false;
        let [
            mut profiles_area,
            mut commandline_area,
            mut global_options_area,
        ] = below_profiles(full_commandline_height, GLOBAL_OPTIONS_HEIGHT);
        if profiles_area.height < MIN_PROFILE_ROWS + SECTION_CHROME {
            commandline_collapsed = true;
            [profiles_area, commandline_area, global_options_area] =
                below_profiles(collapsed_commandline_height, GLOBAL_OPTIONS_HEIGHT);
        }
        if profiles_area.height < 1 + SECTION_CHROME {
            [profiles_area, commandline_area, global_options_area] =
                below_profiles(collapsed_commandline_height, 0);
        }

        let files_height = u16::max(files_count as u16 + SECTION_CHROME, 5);
        let spare_height = details_area.height.saturating_sub(5 + 5 + files_height);
        // Height for a section that shrinks to its first lines, or hides below one line
        let shrunk = |available: u16, full: u16| match available {
            h if h >= SHRUNK_MIN_HEIGHT => h.min(full),
            _ => 0,
        };
        let profile_options_height = shrunk(spare_height, PROFILE_OPTIONS_HEIGHT);
        let stats_height = shrunk(spare_height - profile_options_height, STATS_HEIGHT);
        let demos_height = match with_demos {
            true => shrunk(
                spare_height - profile_options_height - stats_height,
                DEMOS_HEIGHT,
            ),
            false => 0,
        };
        let levelstat_room = spare_height - profile_options_height - stats_height - demos_height;
        let levelstat_requested = with_levelstat;
        let with_levelstat = with_levelstat && levelstat_room >= LEVELSTAT_MIN_HEIGHT;
        let rest_height = spare_height - profile_options_height - stats_height;
        // Alone above profile options, stats line up with the commandline when files leave room
        let stats_height = match !with_levelstat
            && !with_demos
            && rest_height + stats_height >= commandline_area.height
        {
            true => stats_height.max(commandline_area.height),
            false => stats_height,
        };
        let (files_constraint, levelstat_constraint, demos_height) = match with_levelstat {
            // Demos keep their full height, the rest is split evenly
            true => {
                let demos_height = match demos_height > 0 {
                    true => (rest_height / 2)
                        .max(DEMOS_HEIGHT)
                        .min(rest_height - LEVELSTAT_MIN_HEIGHT),
                    false => 0,
                };
                (Length(files_height), Fill(1), demos_height)
            }
            // Demos line up with the commandline when files leave room
            false => {
                let demos_height = match demos_height > 0 && rest_height >= commandline_area.height
                {
                    true => demos_height.max(commandline_area.height),
                    false => demos_height,
                };
                (Min(files_height), Length(0), demos_height)
            }
        };
        let [
            sourceport_area,
            iwad_area,
            files_area,
            stats_area,
            levelstat_area,
            demos_area,
            profile_options_area,
        ] = Layout::vertical([
            Length(5),
            Length(5),
            files_constraint,
            Length(stats_height),
            levelstat_constraint,
            Length(demos_height),
            Length(profile_options_height),
        ])
        .areas(details_area);
        let demos_area = Some(demos_area).filter(|a| a.height > 0);
        let levelstat_area = Some(levelstat_area).filter(|_| with_levelstat);
        // Global options line up with the taller profile options when there's room
        let extra_height = (profile_options_area.height).saturating_sub(global_options_area.height);
        if !commandline_collapsed
            && profiles_area.height >= MIN_PROFILE_ROWS + SECTION_CHROME + extra_height
        {
            [profiles_area, commandline_area, global_options_area] = below_profiles(
                commandline_area.height,
                global_options_area.height + extra_height,
            );
        }
        // With rows to spare for profiles, the commandline lines up with demos above profile options
        if let Some(demos) = demos_area
            && !commandline_collapsed
            && profile_options_area.height == global_options_area.height
            && demos.height > commandline_area.height
            && (profiles_area.height + commandline_area.height).saturating_sub(demos.height)
                >= profiles_count as u16 + SECTION_CHROME
        {
            [profiles_area, commandline_area, global_options_area] =
                below_profiles(demos.height, global_options_area.height);
        }
        let hidden_sections = [
            (Section::Stats, stats_area.height == 0),
            (
                Section::Levelstat,
                levelstat_requested && levelstat_area.is_none(),
            ),
            (Section::Demos, with_demos && demos_area.is_none()),
            (Section::ProfileOptions, profile_options_area.height == 0),
            (Section::GlobalOptions, global_options_area.height == 0),
        ]
        .into_iter()
        .filter_map(|(section, hidden)| hidden.then_some(section))
        .collect();

        Self {
            profiles_area,
            sourceport_area,
            iwad_area,
            files_area,
            profile_options_area,
            demos_area,
            stats_area,
            levelstat_area,
            commandline_area,
            global_options_area,
            commandline_collapsed,
            hidden_sections,
        }
    }

    /// Second page: profiles on the left, `sections` stacked on the right at full height:
    /// demos, levelstat taking the spare height, stats, profile options, global options. Other sections
    /// get empty areas.
    pub fn hidden_page(area: Rect, sections: &[Section]) -> Self {
        let [profiles_area, details_area] = Layout::horizontal([Fill(1); 2]).areas(area);
        let has = |section| sections.contains(&section);
        let height = |section, full| match has(section) {
            true => Length(full),
            false => Length(0),
        };
        let [
            demos_area,
            levelstat_area,
            stats_area,
            profile_options_area,
            global_options_area,
            _,
        ] = Layout::vertical([
            height(Section::Demos, DEMOS_HEIGHT),
            match has(Section::Levelstat) {
                true => Fill(1),
                false => Length(0),
            },
            height(Section::Stats, STATS_HEIGHT),
            height(Section::ProfileOptions, PROFILE_OPTIONS_HEIGHT),
            height(Section::GlobalOptions, GLOBAL_OPTIONS_HEIGHT),
            Fill(match has(Section::Levelstat) {
                true => 0,
                false => 1,
            }),
        ])
        .areas(details_area);

        Self {
            profiles_area,
            sourceport_area: Rect::default(),
            iwad_area: Rect::default(),
            files_area: Rect::default(),
            profile_options_area,
            demos_area: Some(demos_area).filter(|a| a.height > 0),
            stats_area,
            levelstat_area: Some(levelstat_area).filter(|a| a.height > 0),
            commandline_area: Rect::default(),
            global_options_area,
            commandline_collapsed: false,
            hidden_sections: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_at_any_size() {
        for width in [0, 30, 120] {
            for height in 0..=70 {
                for (with_demos, with_levelstat) in
                    [(false, false), (true, false), (false, true), (true, true)]
                {
                    let area = Rect::new(0, 0, width, height);
                    let layout = MainLayout::build(
                        area,
                        3,
                        6,
                        with_demos,
                        with_levelstat,
                        |_, collapsed| {
                            if collapsed { 5 } else { 9 }
                        },
                    );
                    MainLayout::hidden_page(area, &layout.hidden_sections);
                }
            }
        }
    }
}
