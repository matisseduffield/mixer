<p align="center"><img src="docs/banner.webp" alt="Mixer: headset or speakers in one click, and a volume for every app"></p>

<div align="center">

[<img src="docs/get-windows.webp" width="276" alt="Download for Windows 10 and 11">](https://github.com/matisseduffield/mixer/releases/latest/download/Mixer.exe)[<img src="docs/get-linux.webp" width="276" alt="Get it for Linux. New">](https://github.com/matisseduffield/mixer/releases/tag/linux-v0.9.0)

</div>

Click the icon: every app that's playing has its own volume, and the two buttons on top choose your headset, speakers and microphone.

<p align="center"><img src="docs/moving.webp" width="100%" alt="Mixer moving: a volume for each app, and where the sound goes"></p>

<p align="center"><img src="docs/output.webp" width="415" align="top" alt="Headset or speakers: Choose where sound comes out, right in the popup."><img src="docs/input.webp" width="415" align="top" alt="Your microphone: Switch it, turn it up or mute it."><img src="docs/own.webp" width="415" align="top" alt="An output for each app: Music on the speakers, the rest on your headset."><img src="docs/window.webp" width="415" align="top" alt="Or a window of its own: As big as you like, on the taskbar and in Alt+Tab."><img src="docs/mute.webp" width="415" align="top" alt="Mute with a click: Press an app's logo, and press it again."><img src="docs/apps.webp" width="415" align="top" alt="Only the apps you want: Hide the ones you never touch."></p>

## And also

- **Swap your two favourites** with a double-click on the icon.
- **Muted stays muted,** also when another microphone takes over.
- **Shortcuts** to open Mixer, swap the output or mute the microphone.
- **Your own names** for devices, and only the ones you use in the list.
- **Any size.** Pull an edge of the popup and it shows more at once. Two clicks on the edge bring it back.
- **Light.** 8 MB of RAM at rest and one file of 7 MB. SteelSeries GG takes 209 MB, and 1.3 GB on the disk. [How it was measured](https://github.com/matisseduffield/kit/blob/main/docs/notes.md#how-light-they-are)

## Downloads

| | File | Works on |
|---|---|---|
| **Windows** | [Mixer.exe](https://github.com/matisseduffield/mixer/releases/latest/download/Mixer.exe) | Windows 10 and 11. One file, nothing to install |
| **Linux** | [Mixer-0.9.0.deb](https://github.com/matisseduffield/mixer/releases/download/linux-v0.9.0/Mixer-0.9.0.deb) | Ubuntu 22.04, Mint 21, Debian 12 and newer, on a 64-bit PC |
| | [Mixer-0.9.0-linux.tar.gz](https://github.com/matisseduffield/mixer/releases/download/linux-v0.9.0/Mixer-0.9.0-linux.tar.gz) | Other Linux, 64-bit. Unpack it and start `mixer` |

**Linux is new.** It was tried on virtual desktops, but not on a real Linux PC yet. It works with PulseAudio and PipeWire. Only PulseAudio was tried so far. [More about it](https://github.com/matisseduffield/mixer/releases/tag/linux-v0.9.0)

On Windows, [Kit](https://github.com/matisseduffield/kit) gets all the apps in one go and keeps them new.

## Good to know

- **Some apps choose an output themselves** and only move once they're started again. Mixer says which.
- **Windows may warn you** the first time, as the program isn't signed: press **More info**, then **Run anyway**.
- **Online only if you say yes,** to look for new versions.

## More

[What's new](CHANGELOG.md) · [Notes](docs/notes.md) · [Something wrong?](https://github.com/matisseduffield/mixer/issues) · Build it yourself with Rust 1.95 or newer: `cargo build --release`

<sub>[MIT licence](LICENSE). App logos belong to their owners. Other people's code is listed in [THIRD-PARTY.txt](THIRD-PARTY.txt).</sub>

<br>

<p align="center"><sub><a href="https://taskbar.cc">More small apps</a></sub><br>
<a href="https://github.com/matisseduffield/kit"><img src="https://raw.githubusercontent.com/matisseduffield/kit/main/assets/icon.png" width="44" title="Kit" alt="Kit: gets, updates and backs up all of them"></a>
<a href="https://github.com/matisseduffield/stash"><img src="https://raw.githubusercontent.com/matisseduffield/stash/main/assets/icon.png" width="44" title="Stash" alt="Stash: passwords and codes"></a>
<a href="https://github.com/matisseduffield/swap"><img src="https://raw.githubusercontent.com/matisseduffield/swap/main/assets/icon.png" width="44" title="Swap" alt="Swap: Steam accounts"></a>
<a href="https://github.com/matisseduffield/clips"><img src="https://raw.githubusercontent.com/matisseduffield/clips/main/assets/icon.png" width="44" title="Clips" alt="Clips: clipboard history"></a>
<a href="https://github.com/matisseduffield/snap"><img src="https://raw.githubusercontent.com/matisseduffield/snap/main/assets/icon.png" width="44" title="Snap" alt="Snap: screenshots"></a>
<a href="https://github.com/matisseduffield/charge"><img src="https://raw.githubusercontent.com/matisseduffield/charge/main/assets/icon.png" width="44" title="Charge" alt="Charge: battery levels"></a>
<a href="https://github.com/matisseduffield/scenes"><img src="https://raw.githubusercontent.com/matisseduffield/scenes/main/assets/icon.png" width="44" title="Scenes" alt="Scenes: sound, screens and apps"></a>
<a href="https://github.com/matisseduffield/tidy"><img src="https://raw.githubusercontent.com/matisseduffield/tidy/main/assets/icon.png" width="44" title="Tidy" alt="Tidy: drives and startup"></a>
<a href="https://github.com/matisseduffield/terrace"><img src="https://raw.githubusercontent.com/matisseduffield/terrace/main/docs/images/logo.png" width="44" title="Terrace" alt="Terrace: a taskbar for Windows 11"></a></p>
