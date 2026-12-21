# wadkeep

`wadkeep` is a terminal-based profile organizer and launcher for Doom engine games (such as Doom, Heretic, Hexen, etc). It provides both TUI and CLI interfaces.

## Features

* Fast and easy profile management
* Sourceports can be simple executables or flatpak packages
* Demo recording and playback, support for adding external demos to profile
* Transfer screenshots automatically to specified folder, with per-profile subfolder
* Simple general stats + extended levelstat for supporting sourceports
* Warp with list of levels and custom level names parsed from input files
* Launching the setup tool of sourceports that ship one, such as Chocolate and Crispy
* Customizable commandline to add exotic options when needed (such as `-hhever`)
* Umu-launcher support with Proton version picker, for Windows builds of sourceports
* Mangohud & prime-run support, either as wrapper executable or env variables
* Native terminal colors by default + Doom, Heretic and Black & White color themes

## Installation

Each [release](https://github.com/ivxvm/wadkeep/releases) provides an x86_64 Linux binary, which runs on any distribution, and a `deb` package for Debian, Ubuntu and derivatives.

* **Binary:** extract the `tar.gz` and put `wadkeep` somewhere on your `PATH`, e.g. `~/.local/bin`, or just run it directly
* **Deb package:** `sudo apt install ./wadkeep_<version>-1_amd64.deb`

It's also possible to install from source using Rust 1.94 or newer:

```sh
cargo install --locked --git https://github.com/ivxvm/wadkeep --branch stable
```

## TUI

By default, `wadkeep` opens the TUI. All application features are accessible from it. It's responsive and adapts to the available space.

<table>
  <tr>
    <td rowspan="2" align="center">
      <a href="assets/large.jpg"><img src="assets/large.jpg" width="480"></a><br>
      <sub>Full layout</sub>
    </td>
    <td colspan="2" align="center">
      <a href="assets/medium.jpg"><img src="assets/medium.jpg" width="300"></a><br>
      <sub>Compact layout</sub>
    </td>
  </tr>
  <tr>
    <td align="center">
      <a href="assets/small_a.jpg"><img src="assets/small_a.jpg" width="145"></a><br>
      <sub>Small layout, screen 1</sub>
    </td>
    <td align="center">
      <a href="assets/small_b.jpg"><img src="assets/small_b.jpg" width="145"></a><br>
      <sub>Small layout, screen 2</sub>
    </td>
  </tr>
</table>

## CLI

The application can also be used as a CLI. Not all TUI features are implemented yet, but full feature parity is planned.

```
Usage: wadkeep [OPTIONS] [COMMAND]

Commands:
  list                                    List profiles, * marks the selected one
  info [INDEX|NAME]                       Print details of the selected profile, or one found as with select
  select <INDEX>                          Select a profile by its index from list
  select <NAME>                           Select a profile by name (case-insensitive, partial match)
  add [TITLE]                             Add a profile and select it, asking for its sourceport, IWAD and Proton
  add [TITLE] -e|--empty                  Add a profile without sourceport, IWAD and Proton, silently
  edit [INDEX|NAME]                       Change the sourceport, IWAD and Proton of the selected profile, or one found as with select
  files [INDEX|NAME]                      List files of the selected profile, or one found as with select
  files [INDEX|NAME] add <PATH>...        Add files to it
  files [INDEX|NAME] delete <INDEX|NAME>  Remove a file from it, found by index or partial file name
  delete [-f|--force]                     Delete the selected profile; --force skips confirmation
  delete <INDEX|NAME> [-f]                Delete a profile found the same way as with select
  run [INDEX|NAME]                        Run the selected profile, or one found the same way as with select
  cmd [INDEX|NAME]                        Print the commandline of the selected profile, or one found as with select
  cmd [INDEX|NAME] extra                  Print its extra commandline args
  cmd [INDEX|NAME] extra <ARGS>...        Replace its extra commandline args
  cmd [INDEX|NAME] extra -c|--clear       Clear its extra commandline args
  help                                    Print help

Options:
  -c, --config <PATH>  Use this config file
  -h, --help           Print help
```

## Disclosure

Initial prototype and general project architecture fully by myself; final polish, consistency and extra features - with heavy AI assistance (Claude Opus 5.5). First commit that uses AI is [`f61ccad`](../../commit/f61ccad3cbaff3b3377c6e95eeefeb80ec6f56e0).

## License

Copyright (c) ivxvm <ivxvm@protonmail.com>

This program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the [LICENSE] file or <https://www.gnu.org/licenses/gpl-3.0.html> for details.

[LICENSE]: ./LICENSE
