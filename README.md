# idtome: idTech organizer for mods & episodes

`idtome` is a terminal-based profile organizer and launcher for idTech1 based games (such as Doom, Heretic, etc). It provides both TUI and CLI interfaces.

## Features

* Fast and easy profiles management
* Sourceports can be simple executables or flatpak packages
* Demo recording and playback, support for adding external demos to profile
* Transfer screenshots automatically to specified folder, with per-profile subfolder
* Simple general stats + extended levelstat for supporting sourceports
* Warp with list of levels and custom level names parsed from input files
* Customizable commandline to add exotic options when needed (such as `-hhever`)
* Umu-launcher support with Proton version picker, for windows builds of sourceports
* Mangohud & prime-run support, either as wrapper executable or env variables

## Screenshots

TUI is responsive and adapts to the available space. Below are a few examples of how the app looks at different window sizes.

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

## Disclosure

Initial prototype and general project architecture fully by myself; final polish, consistency and extra features - with heavy AI assistance (Claude Opus 5.5). First commit that uses AI is [`f61ccad`](../../commit/f61ccad3cbaff3b3377c6e95eeefeb80ec6f56e0).

## License

Copyright (c) ivxvm <ivxvm@protonmail.com>

This program is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the [LICENSE] file or <https://www.gnu.org/licenses/gpl-3.0.html> for details.

[LICENSE]: ./LICENSE
