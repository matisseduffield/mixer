<p align="center"><img src="docs/banner.webp" alt="Mixer: headset or speakers in one click, and a volume for every app"></p>

<p align="center"><a href="https://github.com/matisseduffield/mixer/releases/latest/download/Mixer.exe"><img src="docs/download.webp" width="260" alt="Download for Windows"></a><br>
<sub>One small program. No installer, no account. Online only to look for new versions, if you say yes to that.</sub></p>

- **Switch** where sound comes out and which microphone is used, right in the popup. Double-click the icon to swap your two favourites.
- **Set a volume** for each app that's playing. Click its logo to mute it, or the microphone at the top.
- **Give an app its own output,** like music on the speakers. Switch it on in the settings, then right-click the app.
- **A window of its own,** as big as you like, on the taskbar and in Alt+Tab. Choose it in the settings at “Opens as”.
- **Shortcuts** to open Mixer, swap the output or mute the microphone.
- **Muted stays muted,** also when another microphone takes over.
- **Name your devices,** and choose which ones and which apps show up.
- **Light.** 8 MB of RAM at rest and one file of 7 MB, written in Rust. SteelSeries GG takes 209 MB, and 1.3 GB on the disk. [How it was measured](https://github.com/matisseduffield/kit/blob/main/docs/notes.md#how-light-they-are)

<p align="center"><img src="docs/moving.webp" width="100%" align="top" alt="Mixer moving: a volume for each app, and where the sound goes"><img src="docs/output.webp" width="33.33%" align="top" alt="Outputs: Headset or speakers"><img src="docs/input.webp" width="33.33%" align="top" alt="Microphones: Switch or turn up"><img src="docs/mute.webp" width="33.33%" align="top" alt="Mute: Click an app's logo"><img src="docs/own.webp" width="100%" align="top" alt="An output for each app: Switch it on in the settings, then right-click an app"><img src="docs/apps.webp" width="100%" align="top" alt="Your apps: Hide the ones you never touch"></p>

Windows may warn the first time, because the program isn't signed: choose **More info**, then **Run anyway**.

**On Linux?** There's a [version for Linux](https://github.com/matisseduffield/mixer/releases/tag/linux-v0.9.0) too. It's new: tried on virtual desktops, but not on a real Linux PC yet.

## What's new

[Every version, newest first](CHANGELOG.md).

## Build it yourself

With Rust 1.95 or newer: `cargo build --release`. More in the [notes](docs/notes.md).

## Licence

[MIT](LICENSE). App logos belong to their owners. Other people's code is listed in [THIRD-PARTY.txt](THIRD-PARTY.txt).

<br>

<p align="center"><sub><a href="https://taskbar.cc">More small apps for the taskbar</a></sub><br>
<a href="https://github.com/matisseduffield/kit"><img src="https://raw.githubusercontent.com/matisseduffield/kit/main/assets/icon.png" width="48" title="Kit" alt="Kit: gets, updates and backs up all of them"></a>
<a href="https://github.com/matisseduffield/stash"><img src="https://raw.githubusercontent.com/matisseduffield/stash/main/assets/icon.png" width="48" title="Stash" alt="Stash: passwords and codes"></a>
<a href="https://github.com/matisseduffield/charge"><img src="https://raw.githubusercontent.com/matisseduffield/charge/main/assets/icon.png" width="48" title="Charge" alt="Charge: battery levels"></a>
<a href="https://github.com/matisseduffield/swap"><img src="https://raw.githubusercontent.com/matisseduffield/swap/main/assets/icon.png" width="48" title="Swap" alt="Swap: Steam accounts"></a>
<a href="https://github.com/matisseduffield/clips"><img src="https://raw.githubusercontent.com/matisseduffield/clips/main/assets/icon.png" width="48" title="Clips" alt="Clips: clipboard history"></a>
<a href="https://github.com/matisseduffield/scenes"><img src="https://raw.githubusercontent.com/matisseduffield/scenes/main/assets/icon.png" width="48" title="Scenes" alt="Scenes: sound, screens and apps"></a>
<a href="https://github.com/matisseduffield/tidy"><img src="https://raw.githubusercontent.com/matisseduffield/tidy/main/assets/icon.png" width="48" title="Tidy" alt="Tidy: drives and startup"></a>
<a href="https://github.com/matisseduffield/snap"><img src="https://raw.githubusercontent.com/matisseduffield/snap/main/assets/icon.png" width="48" title="Snap" alt="Snap: screenshots"></a></p>
