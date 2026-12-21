# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Setup (S) runs the sourceport's setup tool, such as `crispy-heretic-setup`, for executables and flatpaks, through umu-run if configured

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
