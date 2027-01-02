# Notes on Mixer

Headset or speakers in one click, and a volume for each program, from an icon on the Windows taskbar. One program, no installer,
it only talks to this PC, and online only to look for new versions if that's switched on. Written in Rust.

- **Click** the icon for the popup. At its top are two buttons: where sound comes out, and where it goes in. Each opens a list to choose
  from, with a slider at its foot: for all sound, or for the microphone. Under them is a row for each program.
- **Double-click** the icon to go to the other of two favourites; the popup shows it. A click with the wheel does that without opening
  anything, but the Smooth taskbar (0.5.0) doesn't pass that click on. **Right-click** for the settings, Windows' own, and Quit.
- The icon shows where the sound goes, and a crossed-out microphone while that's muted. If Windows has another one for calls, both are
  muted, and it only says so while both are.
- Muted counts for whichever microphone is in use: another one that takes over is muted as well (`Hush` in `mix.rs`, `settle` in `sound.rs`),
  also after a while without any, and after a restart. It doesn't matter whether that was done here, in Windows or with a button on the
  headset. Once it's over, those that were muted along the way are let go of, and one that's unplugged as soon as it's back. One that was
  muted before and by somebody else is left as it was, and at the start nothing is ever unmuted. A program that was told to use another
  microphone than Windows' own still hears that one.
- Rows are programs that play, or did in the last half hour, the latest first. If there are none, it's whatever could play, and
  without any of those it's the volume of everything. Six are in view; with more, the wheel over the logos goes through them.
- Click a logo to mute. The drawings on the two buttons at the top do the same for everything and for the microphone. The wheel over a slider changes it by 2, a double-click makes it 100.
- The lighter part of the blue is how loud it is right now.
- Small sounds when something is switched or muted are off until they're turned on in the settings. They're made in `src/chime.rs`, and
  Mixer leaves itself out of its own list of programs that play. Other copies too, as Windows may still list one that was closed long
  ago: they're known by what the file says about itself (`is_mixer` in `sound.rs`), whatever it's called. So are programs that
  were deleted, unless they play or still run (`is_gone`).
- The Smooth taskbar has no row either (`LISTENING` in `mix.rs`). It only listens, for the little bars that move with the music, and to
  Windows that looks like playing.
- **Settings**: the two favourites, a name and a drawing for each device and which are in the lists, which programs show up and for how
  long, how the popup looks, and shortcuts that open Mixer, swap the output or mute the microphone. All of it is in view, in
  small groups side by side.
- Nothing runs while it's closed, except one look when a program has been quiet for half an hour, and a few tries if Windows' sound
  isn't there. Windows says when something changes. How loud things are is only asked while it's open.
  Which devices there are is only asked when Windows says those changed, and when the popup opens: that takes it far longer than saying
  which programs play (`Ask::Look` and `Ask::Programs`).
- It's drawn with Direct3D 11 (`popup/src/run.rs` and `d3d.rs`), and the graphics card is let go 20 seconds after the popup closed:
  that was most of the memory Mixer took. What's drawn is still egui's, and the app still an `eframe::App`.
- What's copied goes to Windows' own clipboard and comes from there (`popup/src/clip.rs`): eframe's part for that is switched off.
- A right-click on the icon while the settings are open puts them away and opens the menu, as that's where Quit is.
- Windows only says where the pointer is once it moves. If the popup comes up right under it, `told` in `popup/src/run.rs` asks before the
  first press or turn of the wheel.
- **The big window** (`src/app/desk.rs`) takes the popup's place when "Opens as" in the settings says so. It's the popup's own window turned into an ordinary one (`unfold` in `platform.rs`), so there's still only one. The settings and the icon's
  menu take its place for a moment, and it comes back as it was, minimised too. Its size and place are kept, and brought back onto a
  screen that's there. Its cross closes it, and the icon opens it again.
- While it's open, a double-click on the icon swaps and the window stays. The shortcut that opens Mixer minimises it. With Windows it
  starts minimised. While it's minimised nothing is drawn and nobody asks how loud things are, and a new version can go in: that one
  opens it again the same way.
- Programs that start to play come at the end there, and those that stop go, but none while a button is held down.
- The second click of a double one on a list does nothing (`second_click` in `app.rs`): the list has closed by then.
- What couldn't be saved is tried again every minute, and so is a file that couldn't be read (`try_again` in `app.rs`).
- Where the icon was pressed is only written down once the popup closes (`keep_place` in `app.rs`), as the popup would wait for it.

## Good to know

- Windows has no official way to change the output. `IPolicyConfig` is what every program like this uses, and an update of Windows
  could break it. Then a row says so and opens Windows' own sound settings.
- Programs that chose an output themselves stay there, and so do some older ones until they're started again. Pointing at the row
  says where one plays, if that isn't the chosen output.
- Windows keeps a volume for each program on each output, so sliders can move when the output changes. A program that plays on two at
  once, such as Discord with a call, is turned down on both, and mute counts everywhere.
- Games from Steam have the name that Steam's own files give them (`steam_name` in `sound.rs`).
- Calls go along with the output, unless the settings say they stay. If they went elsewhere before, as with SteelSeries Sonar's Gaming and Chat, they go there again
  when that output is chosen again (`calls` in what's kept).
- What SteelSeries Sonar plays into, and which microphone it takes, is asked from Sonar itself, on this PC only (`src/sonar.rs`): it has
  a small server for its own window. Nothing is ever changed there. If it doesn't answer, the lists say "Sonar" and no more. Choosing a
  real output goes around Sonar.
- An output for a single program is what Windows' own volume mixer sets, by an equally unofficial way (`IOwnPolicy`). Windows remembers it
  by the program's file, and needs a running process of it to change it. Many programs move at once, others only when they're started
  again: those that still play where they were after two seconds are said to be late. `given` in what's kept is only there to undo it when
  that's switched off. Sonar leaves programs with their own output alone.
- A monitor whose sound is off in Windows is in the list, dimmed. Pressing it opens Windows' settings, as only those can turn it on.

## Where things are

- `src/sound.rs` is all that talks to Windows about sound. `src/mix.rs` decides what's shown, `src/app.rs` draws the popup and
  `src/app/settings.rs` the settings, from the same parts as Swap's (`src/app/parts.rs`).
- Everything that's kept is in `%APPDATA%\Mixer\mixer.json`. `MIXER_DIR` puts that somewhere else, for testing. If it can't be understood,
  it's kept as `mixer.bad` and Mixer starts afresh. If it can't be opened, it's never written over: Mixer tries again every minute, and
  what was chosen meanwhile comes on top of what's in there.
- `popup/` is shared with Charge. Newer here than in Charge 0.2.0: the click with the wheel, `open_page`, and Windows can no longer
  draw a title bar over the popup for a moment (`all_of_it` in `platform.rs`). Also `Event::Closed`, `motion::drift` for the loudness,
  Ctrl and plus no longer enlarge it, and `--quit` waits until the old copy is gone.
  Newer still: letters that Inter lacks come from Windows' own fonts, read only when one is needed (`look.rs`), and `Window::room` says
  how much of the screen the settings can have. On a low screen Mixer draws them smaller, so that all of them fit (`App::fit`).
- A bar that starts after Mixer, as Smooth does, can miss the icon. So it's put there again a few times in the first two minutes, after a
  bar says it's new, and when a program starts or stops playing (`check_icon`, from Charge 0.2.2).
- Logos are some of Stash's (`assets/logos.txt`). Other programs show their own icon.
- `Mixer.exe --quit` stops the copy that's running, for putting in a new version.

## Windows' own taskbar, and others

`popup/src/taskbar.rs` finds out whose bar is in use. With Windows' own the popup stays 8 px from it, also on a small screen, from under the ^ arrow, and with a bar that hides by itself or sits on another edge. White parts of the icon turn dark on a light bar. If the icon is under the ^ arrow, one message says so, once ever (`tip-shown` beside the settings). With another bar, such as Smooth, none of that counts: the popup stands on the bar and the icon stays as it was.

`popup/src/watch.rs`: a popup that Windows never gave the focus goes when someone clicks beside it or another program comes to the front. It looks only until it has the focus or is closed.

## Building

`cargo test --workspace`, then `cargo build --release`. The program is `target\release\mixer.exe`.

`cargo run --example probe` lists outputs and programs and changes nothing. `cargo run --example real` turns the program that's
playing down and mutes it, and puts it back; with `switch` behind it, it goes to each real output and back as well.

`cargo build --example player` makes a program that plays something too soft to hear on the outputs it's told: `player 60 Gaming Chat`.
A copy called `Discord.exe` is Discord to Windows. To run a second Mixer next to the real one, change `NAME` in `src/lib.rs`.

`MIXER_PICTURES=<folder> cargo test pictures -- --ignored` draws every page into that folder without a window.

Made-up programs, outputs and microphones in a real window: `cargo build --release --features pretend`. It's called MixerFilm to
Windows, keeps its things in `data` beside it, and changes nothing about the real sound; only its own small sounds are real. Other
programs: set `MIXER_PRETEND` to something like `discord:64 spotify:28x steam:80`, an x being muted.

If the gnu toolchain finds no matching linker, LLVM-MinGW works when it's told outright:
`RUSTFLAGS="-C link-self-contained=yes -C linker=<llvm-mingw>/bin/x86_64-w64-mingw32-clang.exe -C dlltool=<llvm-mingw>/bin/x86_64-w64-mingw32-dlltool.exe"`.

`cargo run --example make_icon` draws the icon again.

Font: Inter (SIL Open Font License, see `popup/FONT-LICENSE.txt`).

In the moving picture on the page, the app's own code drew its windows, with made-up content. The desktop, pointer and captions were drawn around them, and some waits are shorter than in real life. It isn't a recording of a screen.

## What's new

`CHANGELOG.md` has every version, newest first. It's written once and used three times: About shows the line below the newest heading,
GitHub's release has the whole entry, and `update.txt` gets its short lines from it.

- The heading is `## 0.0.0 · 1 January 2027`, and the line below it says the main thing in at most 60 characters, without markdown.
- Then what someone notices, a line each, about five at most. New things first.
- Small faults aren't listed one by one: "Bug fixes and improvements" covers them. One gets its own line only if people ran into it, or have to do something.

## New versions

A card above the popup asks once how someone wants them: automatically, only to be told, or not at all. Until there's an answer, and after a
no, GitHub is never asked for anything. The About page has a switch for each, and resetting the settings brings the card back. Someone who
answered in Kit isn't asked again here, and a copy from the Microsoft Store has neither card nor switches. With either switch on it asks
GitHub right away and then once a day, for one small text beside the newest release, `update.txt`. GitHub sees the name Mixer and an
address, as with any download, and nothing else. Without an answer it says so and tries again every hour.

- `renew/` does the work and has no window code: looking, getting, checking, putting in place. `popup/src/notice.rs` is what's seen: a
  dot on the icon, a badge on the popup's corner, the page it opens, a line in the menu, and the card and switch on the About page.
  Both are the same in every app.
- With "Update automatically" on, a new version is got and put in place by itself, but only while nothing of it can be seen, and not over a
  game or a film. Without internet it tries again later without a word. A version that didn't start isn't tried a second time by itself.
  Kit leaves an app that's running and does this alone, so the two never do it at once.
- Leaving the badge alone changes nothing. **Later** hides it for that version; the menu and the About page still have the update. The
  badge comes back with the next version.
- `update.txt` says the version, the size and the SHA-256 of the program, and is signed (ECDSA, P-256, by Windows' own code). The public
  half of the key is `KEYS` in `renew/src/lib.rs`. The other half is only on the PC that makes the releases, where Windows doesn't give
  it out. Another app's text, an older version, or a text or program with one bit changed is refused before anything is run. Windows'
  virus scanner sees it too.
- The new program is put beside the old one, the settings are copied to `previous`, and the two change names. If the new one doesn't say
  within a minute that it has started, the old one and its files come back. Otherwise the old one stays as `Mixer (previous).exe`.

A release, on the PC with the key:

1. The tag `v0.4.0` makes GitHub test, build and put up a draft, which nobody else sees. The build's log has the SHA-256 of `Mixer.exe`.
2. Download `Mixer.exe` from the draft and compare: `Get-FileHash Mixer.exe` has to say the same as the log.
3. Sign it with the tool there, which writes `update.txt`, and upload that to the draft.
4. Only then publish the draft as the latest release. Apps look at the latest one only, and one without `update.txt` tells nobody anything.

`cargo test -p renew --features renew/trial` runs the whole of it with programs that take each other's place. With that feature
`RENEW_FROM` and `RENEW_KEY` say whom to ask and which key counts; the real program doesn't have it.

## The links in About

Below the version are the app's page on taskbar.cc, its source code and an address to write to (`popup/src/links.rs`, the same file in every app).
The app itself doesn't go online for them: a press hands the address to the browser, or to whatever someone writes mail with. As not every
PC has that, the button then shows the address for a few seconds.

The row below them says what the newest version brought: the first line of `CHANGELOG.md`, which is built into the program. A press
opens the whole list on GitHub. A test holds that the list starts with the version in `Cargo.toml`. While a new version waits, its card
has that place.

## Linux

- `popup/src/linux` is the part all the apps share (the icon, the window, keys, the clipboard, the keyring), and `src/linux.rs` is this app's own. Windows' code is as it was: everything else sits behind `cfg`. Words that differ go through `here(windows, linux)`, and the tests see those of Windows.
- The window goes through X11, also on Wayland: only there may a program put its popup beside the bar. Started once more, the app opens its popup, so any desktop can put it on a key.
- Keys are locked with the desktop's keyring (Secret Service). Without one nothing secret is written.
- `linux/pack.py` makes the `.deb` and the `.tar.gz`, `linux/try.sh` installs one and starts it, and `linux/THIRD-PARTY.txt` lists what's built into the program there.
- A release has a tag of its own, `linux-v` and the version, and is never marked as the latest: that's where the apps on Windows look for theirs. GitHub makes a draft with the text in `linux/news.md`. The link in the README goes to that release, so it changes along.

### New versions on Linux

The card, the switches and the code are the same as on Windows, and so is the key. What's different is in `renew/src/linux`:

- The signed text is in this repository: `linux/new/deb.txt` for the package and `linux/new/tar.txt` for the archive. It's only put there
  once the release is public. Without it nobody is told anything.
- Each text names what it's for, "Mixer for Linux" or "Mixer for Linux, deb", so none of them goes for the other, for another app or for Windows.
- Unpacked somewhere you may write, Mixer swaps its own program, as on Windows. The old one stays beside it as `mixer (previous)`.
- The `.deb` is the system's. It brings a small program, `renew-mixer`, which the system runs as its administrator through `pkexec`. That
  one trusts nothing it's handed: it checks the signature and the sum once more, takes only this app's package and nothing older than
  what's there, and lets `apt-get` install it. As it can do nothing else, whoever sits at the computer isn't asked for a password
  (`allow_active` in the rule that `linux/pack.py` writes). Anyone else is.
- A copy that came some other way, such as a package somebody else made, has neither card nor switches.
- By itself it only happens while nothing of Mixer can be seen, nothing fills the screen, and what was copied here last isn't needed anymore.

A release for Linux: the draft's two files are compared with the build's log and signed, each for its own name:
`sign "Mixer for Linux" 0.9.1 Mixer-0.9.1-linux.tar.gz` and `sign "Mixer for Linux, deb" 0.9.1 Mixer-0.9.1.deb`. Publish the release, never as the
latest, and only then commit the two texts to `linux/new`.
