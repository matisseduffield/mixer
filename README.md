<p align="center"><img src="assets/icon.png" width="96" alt=""></p>
<h1 align="center">Mixer</h1>
<p align="center">Headset or speakers in one click, and a volume for each program.</p>
<p align="center"><img src="docs/popup.png" width="664" alt="Mixer's popup"></p>

**Download:** `Mixer.exe` from the [latest release](https://github.com/matisseduffield/mixer/releases/latest). It isn't signed, so Windows may warn
the first time: choose More info, then Run anyway.

Headset or speakers in one click, and a volume for each program, from an icon on the Windows taskbar. One program, no installer,
nothing online. Written in Rust.

- **Click** the icon for the popup. **Click it with the wheel** to go to the other output without opening anything. **Right-click**
  for the outputs that aren't on the switch, Choose outputs, Start with Windows and Quit.
- The icon shows where the sound goes. In the popup that side of the switch is lit. If it's on neither side, such as one of
  SteelSeries Sonar's, a line under the switch names it. That stays until the popup closes, and a click on it goes back there.
- Rows are programs that play, or did in the last half hour, the latest first. If there are none, it's whatever could play, and
  without any of those it's the volume of everything. Six are in view; with more, the wheel over the logos goes through them.
- Click a logo to mute. The wheel over a slider changes it by 2, a double-click makes it 100.
- The lighter part of the blue is how loud it is right now.
- Nothing runs while it's closed, except one look when a program has been quiet for half an hour, and a few tries if Windows' sound
  isn't there. Windows says when something changes. How loud things are is only asked while it's open.

## Good to know

- Windows has no official way to change the output. `IPolicyConfig` is what every program like this uses, and an update of Windows
  could break it. Then a row says so and opens Windows' own sound settings.
- Programs that chose an output themselves stay there, and so do some older ones until they're started again. Pointing at the row
  says where one plays, if that isn't the chosen output.
- Windows keeps a volume for each program on each output, so sliders can move when the output changes.
- Calls go along with the switch. If they went elsewhere before, as with SteelSeries Sonar's Gaming and Chat, they go there again
  when that output is chosen again (`calls` in what's kept).
- SteelSeries Sonar's own outputs aren't put on the switch by themselves, only by hand. Using a real one goes around Sonar.

## Where things are

- `src/sound.rs` is all that talks to Windows about sound. `src/mix.rs` decides what's shown, `src/app.rs` draws it.
- The two outputs on the switch are in `%APPDATA%\Mixer\mixer.json`. `MIXER_DIR` puts that somewhere else, for testing.
- `popup/` is shared with Charge. Newer here than in Charge 0.2.0: the click with the wheel, `open_page`, and Windows can no longer
  draw a title bar over the popup for a moment (`all_of_it` in `platform.rs`). Also `Event::Closed`, `motion::drift` for the loudness,
  Ctrl and plus no longer enlarge it, and `--quit` waits until the old copy is gone.
- Logos are some of Stash's (`assets/logos.txt`). Other programs show their own icon.
- `Mixer.exe --quit` stops the copy that's running, for putting in a new version.

## Building

`cargo test --workspace`, then `cargo build --release`. The program is `target\release\mixer.exe`.

`cargo run --example probe` lists outputs and programs and changes nothing. `cargo run --example real` turns the program that's
playing down and mutes it, and puts it back; with `switch` behind it, it goes to each real output and back as well.

`MIXER_PICTURES=<folder> cargo test pictures -- --ignored` draws every page into that folder without a window.

Made-up programs in the real window: `cargo build --features pretend`, then set `MIXER_PRETEND` to something like
`discord:64 spotify:28x steam:80`, an x being muted.

If the gnu toolchain finds no matching linker, LLVM-MinGW works when it's told outright:
`RUSTFLAGS="-C link-self-contained=yes -C linker=<llvm-mingw>/bin/x86_64-w64-mingw32-clang.exe -C dlltool=<llvm-mingw>/bin/x86_64-w64-mingw32-dlltool.exe"`.

`cargo run --example make_icon` draws the icon again.

## Licence

MIT, see `LICENSE`. The code of others that's built in is listed in `THIRD-PARTY.txt`. The font is
Inter (SIL Open Font License, `popup/FONT-LICENSE.txt`). The company logos belong to their owners and are only there to show which program a
row is for. They come from Dashboard Icons (Apache-2.0), SVG Logos and Simple Icons (CC0).
