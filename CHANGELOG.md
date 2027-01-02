# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- TAS (A) demo option, off by default: records with `-tas`, which lifts strict mode and so allows rewind and such. Shown only for sourceports that support it: dsda-doom, Woof 16+ and Nugget Doom 6+
- Demos recorded with `-tas`, from the option or extra args, get "TAS" at the end of their name, before the "X" of those in which no level was finished
- Warp screen lists maps of pk3 files, with level names and par times, including maps with 3-digit numbers and, for ZDoom-based sourceports, ones without a number such as HUBMAP.
- Monster, item and secret totals of maps in UDMF and Hexen formats
- With ZDoom-based sourceports, monster, item and secret totals follow their rules: actors defined in DECORATE and ZSCRIPT are counted, and so are lost souls
- Level names defined in LANGUAGE are shown, in WADs too
- `wadkeep set-sourceport`, `set-iwad` and `set-proton` change a profile's sourceport, IWAD or Proton runner with a single command, or clear it with `--clear`
- `wadkeep list-protons` lists installed Proton runners
- `wadkeep warp` runs a profile on a map given by its index or name, or chosen from the list of maps. Demo options are given as `--record`, `--complevel`, `--skill`, `--longtics`, `--shorttics` and `--tas`; separately from those set on the TUI warp screen

### Changed

- `wadkeep add` is now `wadkeep create`

## [1.4.0] - 2026-12-25

### Added

- New demos in which no level was finished get an "X" at the end of their name, with sourceports that support levelstat

### Changed

- New profiles are added on top of the list. Sorting by recency or playtime keeps profiles never played on top, newest first
- Demos are renamed with Space instead of E, in place in the list, like profiles. If renaming fails, the error is shown and the name can be corrected
- Tab and Shift+Tab in the file browser select the next and previous entry starting with the typed name, ignoring case, instead of just the next and previous one
- Recording (R) is turned on and off only on the warp screen, and only warps are recorded. Playing from the main screen or with `wadkeep run` never records
- "Warp options" are now "Demo options", include Recording and don't use Ctrl: Complevel (L), Skill (S), Tics (T)
- "Profile options" are "Wrappers" again, without Ctrl: Umu-Run (U), Prime-Run (P), Mangohud (M)
- "Global options" are "Options" again

### Removed

- Complevel, Skill and Tics profile options, now only on the warp screen. Values set for a profile are dropped; use extra args to pass them when playing without a warp
- `wadkeep info` no longer prints complevel, skill and tics

### Fixed

- With several demos recorded in one session, each was saved and shown with the levelstat of the whole session. New ones only get the levels finished in them

## [1.3.0] - 2026-12-23

### Added

- Warp screen shows the selected map's monster count on the current skill, items, secrets and par time
- Warp screen shows the levelstat entries and demos of the selected map, and the map list shows how many of each a map has
- Recording can be turned on and off (R) on the warp screen
- Warp screen shows the commandline, including the selected map
- Complevel (Ctrl+L), Skill (Ctrl+S) and Tics (Ctrl+T) warp options, separate from the profile's own

### Changed

- "Longtics" profile option (Ctrl+T) is now "Tics": Auto, Long or Short. Short passes `-shorttics`, also when not recording, so it can be forced where a port records with long tics by default, as with MBF21 in Woof
- Warps no longer use the profile's Complevel and Tics options, and their skill is changed with Ctrl+S instead of [ and ]
- `wadkeep info` prints "tics" instead of "longtics"
- Profile folders, which hold saves and sourceport configs, are named after profile titles instead of ids and renamed along with them. Existing ones are renamed on the first start, after which earlier versions won't find them
- A title is no longer refused or numbered because a screenshot or demo folder with that name exists. When renaming a profile, such a folder, unless empty, and the profile's old one are both left as they are
- Deleted profiles are kept in the config as archived, and their folders are moved to `profiles/archive`. Screenshot and demo folders stay where they are. Restoring deleted profiles isn't available yet
- CLI commands stop with an error if the config can't be read, instead of replacing it with a new one. The TUI still starts anew, but tells where the old config was moved, and doesn't start if it couldn't be moved

### Fixed

- Deleting or editing a file crashed if a further one was selected in another profile before
- `wadkeep run` and `wadkeep cmd` ignored the complevel the WAD declares when recording
- Files with an upper-case extension, such as `MOD.WAD`, weren't used for the profile's title, map list and level progress
- Copying the commandline crashed without a clipboard available
- The TUI crashed if the config couldn't be saved
- `bfgdoom.wad` got the wrong complevel number for Vanilla, and profiles of it, `bfgdoom2.wad` and `doom2f.wad` were titled after the file instead of the game
- Level names replaced by DEHACKED weren't shown with Heretic IWADs named differently, such as `heretic-v13.wad`

## [1.2.0] - 2026-12-22

### Added

- Profile list shows each profile's sourceport, completed and total levels, and playtime, as space allows
- Filter (F) shows only the profiles whose title contains the typed text
- Complevel (Ctrl+L) and Skill (Ctrl+S) profile options. By default the complevel is the one the WAD declares when recording, or MBF21 if it doesn't
- Longtics (Ctrl+T) profile option records demos with full turning precision. By default it's on when that doesn't change the demo format, as with MBF21 in dsda-doom
- Sessions can be selected and deleted (X) on the levelstat screen
- Empty main page sections show placeholders
- `wadkeep info` prints complevel, skill and longtics

### Changed

- "Wrappers" are now "Profile options" and use Ctrl: Umu-Run (Ctrl+U), Prime-Run (Ctrl+P), Mangohud (Ctrl+H) instead of U, P and M
- "Options" are now "Global options"
- Screenshot and demo folders of a profile are renamed along with it, including when its automatic title changes
- Profile titles are unique: automatic ones get a number, such as `Vanilla Doom 2 (2)`, and a taken title or folder name is refused
- Changing the sourceport to one that isn't a Windows executable turns Umu-Run off, and the CLI asks for Proton only for Windows executables
- Native sourceports without the executable permission, such as freshly downloaded AppImages, get it when run
- Main page sections that don't fit on the F2 page either move to F3 and further pages
- Sessions shorter than a minute aren't added to levelstat, unless they completed a level or recorded a demo
- Levelstat sessions with no completed levels are greyed out instead of labelled
- Adjusted colors of files and demos

### Fixed

- Recording failed in dsda-doom, Woof 16 and Nugget Doom 6, which need a complevel and a skill for it
- Without any profiles, color scheme and profile ordering couldn't be changed, and choosing a screenshot or demo folder crashed

## [1.1.0] - 2026-12-21

### Added

- Setup (S) runs the sourceport's setup tool, such as `crispy-heretic-setup`, for executables and flatpaks, through umu-run if configured
- Levelstat screen (L) listing all sessions
- Demo screen lists each personal demo's levelstat below it

### Changed

- Every levelstat session is kept, including runs with no completed levels
- Main page sections stack vertically, and those that don't fit move to the F2 page
- External demos are listed and counted on the main page
- Demo names get an attempt number only when a session recorded several demos
- Left in the file browser selects the folder it came from, and toggling hidden files keeps the selection
- About screen draws faster, as it uses block characters instead of braille

### Removed

- S toggle between stats and levelstat, now both shown
- Left/Right and H/L profile paging

### Fixed

- Panic on very short terminals

## [1.0.0] - 2026-12-19

Initial public release.

### Added

- TUI and CLI interfaces for managing and launching Doom engine game profiles
- Sourceports as plain executables or flatpak packages
- Demo recording and playback, including adding external demos to a profile
- Automatic screenshot transfer to a configured folder, with per-profile subfolders
- General stats and extended levelstat for supporting sourceports
- Warp with level list and custom level names parsed from input files
- Customizable commandline for extra sourceport options
- Umu-launcher support with Proton version picker for Windows builds of sourceports
- Mangohud and prime-run support, as wrapper executables or env variables
- Native terminal colors by default + doom, heretic, black & white color themes
