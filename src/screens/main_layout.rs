use ratatui::layout::{
    Constraint::{Fill, Length, Min},
    Layout, Rect,
};

pub const SECTION_CHROME: u16 = 4; // Borders + padding
const OPTIONS_HEIGHT: u16 = 4 + SECTION_CHROME;
const WRAPPERS_HEIGHT: u16 = 3 + SECTION_CHROME;
const DEMOS_HEIGHT: u16 = 3 + SECTION_CHROME;
const STATS_HEIGHT: u16 = 5 + SECTION_CHROME;
// Fits "Last played: 06 Aug 2026, 12:32"; wrappers get it too, so the columns line up
const STATS_SPLIT_WIDTH: u16 = 31 + SECTION_CHROME;
// Fits a default demo name, e.g. "2026_12_18_14_03_22"
const DEMOS_MIN_WIDTH: u16 = 19 + SECTION_CHROME;
// Fits a typical levelstat line, e.g. "MAP01 -  0:32.11 ( 0:32)  K: 20/20   I:  5/9   S: 1/2"
const LEVELSTAT_MIN_WIDTH: u16 = 54 + SECTION_CHROME;
// One content line; with less room a shrinkable section is hidden
const SHRUNK_MIN_HEIGHT: u16 = 1 + SECTION_CHROME;
// Below this, the base commandline collapses to make room for profiles
const MIN_PROFILE_ROWS: u16 = 5;

/// A section that can be hidden from the main page for lack of room
#[derive(Clone, Copy, PartialEq)]
pub enum Section {
    Wrappers,
    Demos,
    Stats,
    Options,
}

pub struct MainLayout {
    pub profiles_area: Rect,
    pub sourceport_area: Rect,
    pub iwad_area: Rect,
    pub files_area: Rect,
    pub wrappers_area: Rect,
    /// Above wrappers, or beside them if both fit but not stacked; `None` without demos,
    /// or without room for them
    pub demos_area: Option<Rect>,
    pub stats_area: Rect,
    /// Below stats, or beside them if both fit, else they share `stats_area`;
    /// `None` without levelstat too
    pub levelstat_area: Option<Rect>,
    pub commandline_area: Rect,
    pub options_area: Rect,
    /// Base commandline is shown as "..." so that extra args fit
    pub commandline_collapsed: bool,
    /// Sections left without room, in display order
    pub hidden_sections: Vec<Section>,
}

impl MainLayout {
    /// Profiles on the left with commandline and options below them, details on the right.
    /// The base commandline is collapsed if it would leave fewer than `MIN_PROFILE_ROWS`,
    /// and options are hidden if not even one profile row would be left. If profiles leave
    /// room, a shorter commandline grows to line up with demos stacked above wrappers.
    /// `commandline_height` gives the commandline section's height (chrome included) at a
    /// width, collapsed or not.
    /// Sourceport, IWAD and files always get their full height, wrappers sit at the bottom.
    /// With room for everything, stats, levelstat and demos are stacked above wrappers,
    /// sharing the spare height evenly. Otherwise levelstat goes beside stats or shares
    /// their area, and demos go beside wrappers if both fit; demos left above wrappers shrink
    /// or hide first, then stats, then wrappers. Demos above wrappers, or stats without
    /// levelstat and demos, grow to the commandline height if files leave room.
    pub fn build(
        area: Rect,
        files_count: usize,
        profiles_count: usize,
        with_demos: bool,
        with_levelstat: bool,
        commandline_height: impl Fn(u16, bool) -> u16,
    ) -> Self {
        let [left_area, details_area] = Layout::horizontal([Fill(1); 2]).areas(area);

        let below_profiles = |commandline_height, options_height| {
            Layout::vertical([Fill(1), Length(commandline_height), Length(options_height)])
                .areas(left_area)
        };
        let full_commandline_height = commandline_height(left_area.width, false);
        let collapsed_commandline_height = commandline_height(left_area.width, true);
        let mut commandline_collapsed = false;
        let [mut profiles_area, mut commandline_area, mut options_area] =
            below_profiles(full_commandline_height, OPTIONS_HEIGHT);
        if profiles_area.height < MIN_PROFILE_ROWS + SECTION_CHROME {
            commandline_collapsed = true;
            [profiles_area, commandline_area, options_area] =
                below_profiles(collapsed_commandline_height, OPTIONS_HEIGHT);
        }
        if profiles_area.height < 1 + SECTION_CHROME {
            [profiles_area, commandline_area, options_area] =
                below_profiles(collapsed_commandline_height, 0);
        }

        let files_height = u16::max(files_count as u16 + SECTION_CHROME, 5);
        let spare_height = details_area.height.saturating_sub(5 + 5 + files_height);
        let demos_full_height = match with_demos {
            true => DEMOS_HEIGHT,
            false => 0,
        };
        let levelstat_stacked = with_levelstat
            && spare_height >= STATS_HEIGHT * 2 + demos_full_height + WRAPPERS_HEIGHT;
        let demos_beside = with_demos
            && !levelstat_stacked
            && spare_height < STATS_HEIGHT + DEMOS_HEIGHT + WRAPPERS_HEIGHT
            && details_area.width >= STATS_SPLIT_WIDTH + DEMOS_MIN_WIDTH;
        // Height for a section that shrinks to its first lines, or hides below one line
        let shrunk = |available: u16, full: u16| match available {
            h if h >= SHRUNK_MIN_HEIGHT => h.min(full),
            _ => 0,
        };
        let wrappers_height = shrunk(spare_height, WRAPPERS_HEIGHT);
        let stats_height = shrunk(spare_height - wrappers_height, STATS_HEIGHT);
        let demos_height = match with_demos && !demos_beside {
            true => shrunk(spare_height - wrappers_height - stats_height, DEMOS_HEIGHT),
            false => 0,
        };
        let levelstat_min_height = match levelstat_stacked {
            true => STATS_HEIGHT,
            false => 0,
        };
        let leftover_height = spare_height
            .saturating_sub(wrappers_height + stats_height + demos_height + levelstat_min_height);
        // Wrappers line up with options when there's room
        let wrappers_height = match leftover_height >= OPTIONS_HEIGHT - WRAPPERS_HEIGHT {
            true => OPTIONS_HEIGHT,
            false => wrappers_height,
        };
        // Alone above wrappers, stats line up with the commandline when files leave room
        let stats_height = match !with_levelstat
            && !with_demos
            && spare_height - wrappers_height >= commandline_area.height
        {
            true => stats_height.max(commandline_area.height),
            false => stats_height,
        };
        // Stacked levelstat and demos split the rest evenly, demos growing first to catch up
        let (files_constraint, levelstat_constraint, demos_height) = match levelstat_stacked {
            true => {
                let shared_height = spare_height - wrappers_height - stats_height;
                let demos_height = match with_demos {
                    true => shared_height - STATS_HEIGHT.max(shared_height.div_ceil(2)),
                    false => 0,
                };
                (Length(files_height), Fill(1), demos_height)
            }
            false => {
                // Demos above wrappers line up with the commandline when files leave room
                let demos_height = match demos_height > 0
                    && spare_height - wrappers_height - stats_height >= commandline_area.height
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
            stacked_levelstat_area,
            standalone_demos_area,
            wrappers_area,
        ] = Layout::vertical([
            Length(5),
            Length(5),
            files_constraint,
            Length(stats_height),
            levelstat_constraint,
            Length(demos_height),
            Length(wrappers_height),
        ])
        .areas(details_area);
        let (wrappers_area, demos_area) = match demos_beside {
            true => {
                let [wrappers, demos] =
                    Layout::horizontal([Length(STATS_SPLIT_WIDTH), Fill(1)]).areas(wrappers_area);
                (wrappers, Some(demos).filter(|a| a.height > 0))
            }
            false => (
                wrappers_area,
                Some(standalone_demos_area).filter(|a| with_demos && a.height > 0),
            ),
        };
        let (stats_area, levelstat_area) = match levelstat_stacked {
            true => (stats_area, Some(stacked_levelstat_area)),
            false => split_stats(stats_area, with_levelstat),
        };
        // With rows to spare for profiles, the commandline lines up with demos above wrappers
        if let Some(demos) = demos_area
            && !demos_beside
            && !commandline_collapsed
            && wrappers_area.height == options_area.height
            && demos.height > commandline_area.height
            && (profiles_area.height + commandline_area.height).saturating_sub(demos.height)
                >= profiles_count as u16 + SECTION_CHROME
        {
            [profiles_area, commandline_area, options_area] =
                below_profiles(demos.height, options_area.height);
        }
        let hidden_sections = [
            (Section::Stats, stats_area.height == 0),
            (Section::Demos, with_demos && demos_area.is_none()),
            (Section::Wrappers, wrappers_area.height == 0),
            (Section::Options, options_area.height == 0),
        ]
        .into_iter()
        .filter_map(|(section, hidden)| hidden.then_some(section))
        .collect();

        Self {
            profiles_area,
            sourceport_area,
            iwad_area,
            files_area,
            wrappers_area,
            demos_area,
            stats_area,
            levelstat_area,
            commandline_area,
            options_area,
            commandline_collapsed,
            hidden_sections,
        }
    }

    /// Second page: profiles on the left, `sections` stacked on the right at full height,
    /// with demos beside wrappers if both fit. Other sections get empty areas.
    pub fn hidden_page(area: Rect, sections: &[Section], with_levelstat: bool) -> Self {
        let [profiles_area, details_area] = Layout::horizontal([Fill(1); 2]).areas(area);
        let has = |section| sections.contains(&section);
        let demos_beside = has(Section::Wrappers)
            && has(Section::Demos)
            && details_area.width >= STATS_SPLIT_WIDTH + DEMOS_MIN_WIDTH;
        let height = |section, full| match has(section) {
            true => full,
            false => 0,
        };
        let [
            stats_area,
            standalone_demos_area,
            wrappers_area,
            options_area,
            _,
        ] = Layout::vertical([
            Length(height(Section::Stats, STATS_HEIGHT)),
            Length(match demos_beside {
                true => 0,
                false => height(Section::Demos, DEMOS_HEIGHT),
            }),
            Length(height(Section::Wrappers, WRAPPERS_HEIGHT)),
            Length(height(Section::Options, OPTIONS_HEIGHT)),
            Fill(1),
        ])
        .areas(details_area);
        let (wrappers_area, demos_area) = if demos_beside {
            let [wrappers, demos] =
                Layout::horizontal([Length(STATS_SPLIT_WIDTH), Fill(1)]).areas(wrappers_area);
            (wrappers, Some(demos))
        } else {
            (
                wrappers_area,
                Some(standalone_demos_area).filter(|a| a.height > 0),
            )
        };
        let (stats_area, levelstat_area) = split_stats(stats_area, with_levelstat);

        Self {
            profiles_area,
            sourceport_area: Rect::default(),
            iwad_area: Rect::default(),
            files_area: Rect::default(),
            wrappers_area,
            demos_area,
            stats_area,
            levelstat_area,
            commandline_area: Rect::default(),
            options_area,
            commandline_collapsed: false,
            hidden_sections: Vec::new(),
        }
    }
}

/// Stats with levelstat beside them if both fit.
fn split_stats(stats_area: Rect, with_levelstat: bool) -> (Rect, Option<Rect>) {
    if with_levelstat && stats_area.width >= STATS_SPLIT_WIDTH + LEVELSTAT_MIN_WIDTH {
        let [stats, levelstat] =
            Layout::horizontal([Length(STATS_SPLIT_WIDTH), Fill(1)]).areas(stats_area);
        (stats, Some(levelstat))
    } else {
        (stats_area, None)
    }
}
