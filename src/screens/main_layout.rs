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

pub struct MainLayout {
    pub profiles_area: Rect,
    pub sourceport_area: Rect,
    pub iwad_area: Rect,
    pub files_area: Rect,
    pub wrappers_area: Rect,
    /// Beside wrappers if both fit, or below them with the commandline below the profiles;
    /// `None` without demos, or without room for them
    pub demos_area: Option<Rect>,
    pub stats_area: Rect,
    /// Beside stats if both fit, else they share `stats_area`; `None` without levelstat too
    pub levelstat_area: Option<Rect>,
    pub commandline_area: Rect,
    pub options_area: Rect,
    /// Base commandline is shown as "..." so that extra args fit
    pub commandline_collapsed: bool,
}

impl MainLayout {
    /// Profiles on the left, details on the right. Commandline and options go at the
    /// bottom right if they fit there, else below the profiles, with the base commandline
    /// collapsed if it would leave fewer than `MIN_PROFILE_ROWS`, and options hidden if not
    /// even one profile row would be left. `commandline_height` gives the commandline
    /// section's height (chrome included) at a width, collapsed or not.
    /// Sourceport, IWAD and files always get their full height. Demos below wrappers shrink
    /// or hide first, then stats, then wrappers.
    pub fn build(
        area: Rect,
        files_count: usize,
        with_demos: bool,
        with_levelstat: bool,
        commandline_height: impl Fn(u16, bool) -> u16,
    ) -> Self {
        let [mut profiles_area, details_area] = Layout::horizontal([Fill(1); 2]).areas(area);
        let files_height = u16::max(files_count as u16 + SECTION_CHROME, 5);
        let details_fixed_height = 5 + 5 + files_height;
        let details_min_height = details_fixed_height + WRAPPERS_HEIGHT + STATS_HEIGHT;
        let mut commandline_collapsed = false;

        let right_commandline_height = commandline_height(details_area.width, false);
        let (details_top_area, commandline_area, options_area, commandline_below) = if details_area
            .height
            >= details_min_height + right_commandline_height + OPTIONS_HEIGHT
        {
            // Commandline and options split the rest about evenly, each getting at least
            // its content's height; the check above ensures both fit
            let rest_height = details_area.height - details_min_height;
            let split_commandline_height = rest_height
                .div_ceil(2)
                .clamp(right_commandline_height, rest_height - OPTIONS_HEIGHT);
            let [top, commandline, options] = Layout::vertical([
                Length(details_min_height),
                Length(split_commandline_height),
                Fill(1),
            ])
            .areas(details_area);
            (top, commandline, options, false)
        } else {
            // Not enough room on the right: move commandline and options below the profiles,
            // and let files take the spare height
            let below_profiles = |collapsed, options_height| {
                Layout::vertical([
                    Fill(1),
                    Length(commandline_height(profiles_area.width, collapsed)),
                    Length(options_height),
                ])
                .areas(profiles_area)
            };
            let [mut profiles, mut commandline, mut options] =
                below_profiles(false, OPTIONS_HEIGHT);
            if profiles.height < MIN_PROFILE_ROWS + SECTION_CHROME {
                commandline_collapsed = true;
                [profiles, commandline, options] = below_profiles(true, OPTIONS_HEIGHT);
            }
            if profiles.height < 1 + SECTION_CHROME {
                [profiles, commandline, options] = below_profiles(true, 0);
            }
            profiles_area = profiles;
            (details_area, commandline, options, true)
        };
        // Height for a section that shrinks to its first lines, or hides below one line
        let shrunk = |available: u16, full: u16| match available {
            h if h >= SHRUNK_MIN_HEIGHT => h.min(full),
            _ => 0,
        };
        let spare_height = details_top_area.height.saturating_sub(details_fixed_height);
        let wrappers_height = shrunk(spare_height, WRAPPERS_HEIGHT);
        let stats_height = shrunk(spare_height - wrappers_height, STATS_HEIGHT);
        let demos_standalone = with_demos && commandline_below;
        let demos_height = match demos_standalone {
            true => shrunk(spare_height - wrappers_height - stats_height, DEMOS_HEIGHT),
            false => 0,
        };
        let [
            sourceport_area,
            iwad_area,
            files_area,
            wrappers_area,
            standalone_demos_area,
            stats_area,
        ] = Layout::vertical([
            Length(5),
            Length(5),
            Min(files_height),
            Length(wrappers_height),
            Length(demos_height),
            Length(stats_height),
        ])
        .areas(details_top_area);
        let (wrappers_area, demos_area) = if demos_standalone {
            (
                wrappers_area,
                Some(standalone_demos_area).filter(|a| a.height > 0),
            )
        } else if with_demos && wrappers_area.width >= STATS_SPLIT_WIDTH + DEMOS_MIN_WIDTH {
            let [wrappers, demos] =
                Layout::horizontal([Length(STATS_SPLIT_WIDTH), Fill(1)]).areas(wrappers_area);
            (wrappers, Some(demos))
        } else {
            (wrappers_area, None)
        };
        let (stats_area, levelstat_area) =
            if with_levelstat && stats_area.width >= STATS_SPLIT_WIDTH + LEVELSTAT_MIN_WIDTH {
                let [stats, levelstat] =
                    Layout::horizontal([Length(STATS_SPLIT_WIDTH), Fill(1)]).areas(stats_area);
                (stats, Some(levelstat))
            } else {
                (stats_area, None)
            };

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
        }
    }
}
