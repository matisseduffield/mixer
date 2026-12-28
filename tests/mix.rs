use mixer::{
    drawing,
    keep::{Half, Kept},
    logos,
    mix::{self, Kind, Output, State, Stream, apps, is_made_up, short_name, where_it_plays},
};

fn output(id: &str, name: &str, kind: Kind, made_up: bool) -> Output {
    Output { made_up, ..Output::new(id, name, kind) }
}

fn fill(kept: &mut Kept, outputs: &[Output]) -> bool {
    kept.fill(&State { outputs: outputs.to_vec(), ..Default::default() })
}

/// A PC with SteelSeries Sonar on it.
fn outputs() -> Vec<Output> {
    vec![
        output("hyperx", "HyperX Cloud Alpha Wireless", Kind::Headset, false),
        output("gaming", "SteelSeries Sonar - Gaming", Kind::Headset, true),
        output("yeti", "Yeti X", Kind::Speakers, false),
        output("chat", "SteelSeries Sonar - Chat", Kind::Headset, true),
    ]
}

fn stream(path: &str, output: &str, volume: f32, playing: bool, heard: Option<u64>) -> Stream {
    Stream { path: path.into(), output: output.into(), volume, muted: false, playing, heard }
}

fn rows(streams: &[Stream], current: &str, now: u64) -> Vec<(String, u8)> {
    apps(streams, &outputs(), Some(current), (now, mix::STAYS), |path| path.rsplit('\\').next().unwrap().to_owned()).into_iter().map(|app| (app.key, app.volume)).collect()
}

#[test]
fn outputs_have_short_names() {
    for (full, short) in [
        ("Headphones (HyperX Cloud Alpha Wireless)", "HyperX Cloud Alpha Wireless"),
        ("SteelSeries Sonar - Gaming (SteelSeries Sonar Virtual Audio Device)", "SteelSeries Sonar - Gaming"),
        ("Speakers (Yeti X)", "Yeti X"),
        ("Speakers (2- Yeti X)", "Yeti X"),
        ("1 - LG ULTRAGEAR+ (AMD High Definition Audio Device)", "LG ULTRAGEAR+"),
        ("Digital Output (Realtek USB2.0 Audio)", "Realtek USB2.0 Audio"),
        ("Wired HyperX (Realtek USB2.0 Audio)", "Wired HyperX"),
        ("Speakers (Realtek(R) Audio)", "Realtek(R) Audio"),
        ("3D Sound", "3D Sound"),
        ("", ""),
    ] {
        assert_eq!(short_name(full), short, "{full}");
    }
    assert!(is_made_up("SteelSeries Sonar - Gaming (SteelSeries Sonar Virtual Audio Device)"));
    assert!(!is_made_up("Speakers (Yeti X)"));
    assert_eq!([(3, "a"), (5, "a"), (9, "a"), (1, "a"), (3, "Galaxy Buds")].map(|(form, name)| Kind::guess(form, name)), [Kind::Headset, Kind::Headset, Kind::Screen, Kind::Speakers, Kind::Earbuds]);
}

#[test]
fn what_plays_comes_first_and_what_stopped_long_ago_goes() {
    let streams = [
        stream(r"C:\a\Old.exe", "yeti", 1.0, false, Some(100)),
        stream(r"C:\a\Spotify.exe", "yeti", 0.28, false, Some(4000)),
        stream(r"C:\a\Discord.exe", "yeti", 0.64, true, Some(3000)),
        stream(r"C:\a\Game.exe", "yeti", 0.8, true, Some(4500)),
        stream(r"C:\a\Never.exe", "yeti", 1.0, false, None),
    ];
    assert_eq!(rows(&streams, "yeti", 5000), [("game.exe".into(), 80), ("discord.exe".into(), 64), ("spotify.exe".into(), 28)]);
    // With nothing to hear, whatever could play is there.
    assert_eq!(rows(&streams[4..], "yeti", 5000), [("never.exe".into(), 100)]);
    assert!(rows(&[], "yeti", 5000).is_empty());
}

#[test]
fn it_is_known_when_the_next_quiet_program_goes() {
    let mut streams = vec![stream(r"C:\a\Quiet.exe", "yeti", 1.0, false, Some(100)), stream(r"C:\a\Playing.exe", "yeti", 1.0, true, Some(50)), stream(r"C:\a\Never.exe", "yeti", 1.0, false, None)];
    let left = mix::until_one_goes(&streams, 400, mix::STAYS).unwrap();
    assert_eq!(rows(&streams, "yeti", 400 + left - 1).len(), 2);
    assert_eq!(rows(&streams, "yeti", 400 + left), [("playing.exe".into(), 100)]);
    // Long gone, playing or never heard: there's nothing to wait for.
    assert_eq!(mix::until_one_goes(&streams, 400 + left, mix::STAYS), None);
    streams.remove(0);
    assert_eq!(mix::until_one_goes(&streams, 400, mix::STAYS), None);
}

#[test]
fn a_program_has_one_row_and_its_loudness_is_that_of_where_it_plays() {
    let streams = [
        stream(r"C:\x\steam.exe", "hyperx", 0.5, false, None),
        stream(r"C:\x\steamwebhelper.exe", "yeti", 0.3, true, Some(1)),
        stream(r"C:\x\steam.exe", "gaming", 0.9, false, None),
        stream(r"C:\Program Files\SteelSeries\SteelSeriesSonar.exe", "hyperx", 1.0, true, Some(2)),
    ];
    // It plays on another output than the chosen one, and Sonar only passes things on.
    assert_eq!(rows(&streams, "gaming", 10), [("steam.exe".into(), 30)]);
    let all = apps(&streams, &outputs(), Some("gaming"), (10, mix::STAYS), |_| "Steam".into());
    assert_eq!(all[0].elsewhere.as_deref(), Some("Yeti X"));
    assert_eq!(where_it_plays(&streams, "steam.exe", Some("gaming")).as_deref(), Some("yeti"));
    // Quiet everywhere: the chosen output counts.
    assert_eq!(where_it_plays(&[streams[0].clone(), streams[2].clone()], "steam.exe", Some("gaming")).as_deref(), Some("gaming"));
    assert_eq!(mix::key(r"\Device\X\FOO.EXE"), "foo.exe");
}

#[test]
fn the_switch_fills_itself_with_real_outputs() {
    let mut kept = Kept::default();
    assert!(fill(&mut kept, &outputs()));
    assert_eq!(kept.switch.clone().map(|half| half.unwrap().id), ["hyperx", "yeti"]);
    assert!(!fill(&mut kept, &outputs()));
    // Plugged in elsewhere, it has another id.
    let moved = [output("other", "HyperX Cloud Alpha Wireless", Kind::Headset, false)];
    assert_eq!(kept.switch[0].as_ref().unwrap().find(&moved).unwrap().id, "other");
    assert!(kept.switch[1].as_ref().unwrap().find(&moved).is_none());
    // One output can't be on both sides.
    let mut kept = Kept::default();
    fill(&mut kept, &[output("tv", "TV", Kind::Screen, false)]);
    assert!(kept.switch[0].is_none() && kept.switch[1].is_some());
}

#[test]
fn putting_an_output_on_the_other_side_swaps_them() {
    let (mut kept, outputs) = (Kept::default(), outputs());
    fill(&mut kept, &outputs);
    kept.switch[0].as_mut().unwrap().kind = Kind::Earbuds;
    kept.put(1, &outputs[0]);
    assert_eq!(kept.switch.clone().map(|half| half.unwrap().id), ["yeti", "hyperx"]);
    assert_eq!(kept.switch[1].as_ref().unwrap().kind, Kind::Earbuds);
    kept.put(0, &outputs[1]);
    assert_eq!(kept.switch.clone().map(|half| half.unwrap().id), ["gaming", "hyperx"]);
}

#[test]
fn an_output_plugged_in_elsewhere_cannot_be_on_both_sides() {
    let mut kept = Kept::default();
    fill(&mut kept, &outputs());
    let mut moved = outputs();
    moved[0].id = "other port".into();
    assert!(fill(&mut kept, &moved) && !fill(&mut kept, &moved));
    kept.put(1, &moved[0]);
    assert_eq!(kept.switch.clone().map(|half| half.unwrap().id), ["yeti", "other port"]);
    // Two that are alike, one on each side: when one is unplugged, its side doesn't become the other one.
    let alike = [output("a", "TV", Kind::Screen, false), output("b", "TV", Kind::Screen, false)];
    let mut kept = Kept { switch: [Some(Half::of(&alike[0])), Some(Half::of(&alike[1]))], ..Default::default() };
    assert!(!fill(&mut kept, &alike[1..]));
    // Without a name, nothing says that it's the same one.
    assert!(Half::of(&output("a", "", Kind::Screen, false)).find(&[output("b", "", Kind::Screen, false)]).is_none());
}

#[test]
fn what_is_kept_comes_back_and_what_cannot_be_read_is_left_out() {
    let file = std::env::temp_dir().join(format!("mixer-kept-{}.json", std::process::id()));
    let mut kept = Kept { anchor: Some((5, 6)), ..Default::default() };
    fill(&mut kept, &outputs());
    kept.calls.insert("gaming".into(), "chat".into());
    kept.save(&file).unwrap();
    assert_eq!(Kept::load(&file), kept);
    std::fs::write(&file, r#"{"switch": [{"id": "x", "name": "X", "kind": "Hologram"}, null], "anchor": [1, 2], "new": 3}"#).unwrap();
    assert_eq!(Kept::load(&file), Kept { anchor: Some((1, 2)), ..Default::default() });
    // One side or one line that can't be read doesn't take the others along.
    std::fs::write(&file, r#"{"switch": [{"id": "x", "name": "X", "kind": "Hologram"}, {"id": "y", "name": "Y", "kind": "Screen"}, null], "calls": {"a": "b", "c": 4}, "anchor": "top"}"#).unwrap();
    let left = Kept::load(&file);
    assert_eq!((&left.switch[0], left.switch[1].as_ref().unwrap().id.as_str(), left.calls.len(), left.anchor), (&None, "y", 1, None));
    std::fs::write(&file, "[]").unwrap();
    assert_eq!(Kept::load(&file), Kept::default());
    std::fs::write(&file, "half a fi").unwrap();
    assert_eq!(Kept::load(&file), Kept::default());
    std::fs::remove_file(&file).unwrap();
    assert_eq!(Half::of(&outputs()[2]).kind, Kind::Speakers);
}

#[test]
fn every_logo_can_be_drawn_and_programs_find_theirs() {
    let names: Vec<_> = logos::names().collect();
    assert!(names.len() > 50);
    for name in names {
        let picture = logos::pixels(name).unwrap_or_else(|| panic!("{name} can't be read"));
        assert_eq!(picture.dimensions(), (logos::SIZE, logos::SIZE), "{name}");
    }
    for (file, logo) in [("discord.exe", "discord"), ("spotify.exe", "spotify"), ("steam.exe", "steam"), ("chrome.exe", "googlechrome"), ("msedge.exe", "microsoftedge"), ("cs2.exe", "counterstrike"), ("obs64.exe", "obsstudio")] {
        assert_eq!(logos::find(file), Some(logo));
    }
    assert_eq!(logos::find("something.exe"), None);
}

#[test]
fn every_drawing_fits_its_square() {
    for kind in Kind::ALL {
        for line in drawing::of(kind) {
            assert!(line.points.iter().all(|(x, y)| x.abs() <= 10.0 && y.abs() <= 10.0), "{kind:?}");
        }
        let dots = drawing::dots(&drawing::of(kind), 32, 0.86, 2.0, [255; 3]);
        assert_eq!(dots.len(), 32 * 32 * 4);
        assert!(dots.chunks(4).filter(|dot| dot[3] > 200).count() > 60);
    }
}

/// What the lists say, as "name, under".
fn faces(state: &State, input: bool) -> Vec<String> {
    state.choices(input).into_iter().map(|one| state.face(one)).map(|face| format!("{}, {}", face.name, face.under)).collect()
}

#[test]
fn a_list_says_what_things_are_and_what_sets_them_apart() {
    let (outputs, mics) = mix::made_up_devices();
    let mut state = State { outputs, current: Some("sonar".into()), mics, mic: Some("yeti".into()), ..Default::default() };
    // Sonar has one for each sort of sound, and only the usual one is there to choose.
    assert_eq!(faces(&state, false), ["Headset, Sonar", "Headset, Without Sonar", "Yeti X, Headphone socket", "Monitor, Off in Windows"]);
    assert_eq!(faces(&state, true), ["Yeti X, Sonar", "Headset, Studio Wireless", "Yeti X, Without Sonar"]);
    // Unless another is in use.
    state.current = Some("sonar chat".into());
    assert_eq!(faces(&state, false)[1], "Headset, Sonar Chat");
    // Sonar doesn't say where it goes.
    state.outputs.iter_mut().for_each(|o| o.behind = None);
    assert_eq!(faces(&state, false)[..3], ["Sonar, Gaming", "Sonar, Chat", "Headset, Studio Wireless"]);
    // With two of a kind the names have to say which.
    state.outputs.push(output("second", "Other Phones", Kind::Headset, false));
    assert_eq!(faces(&state, false)[2..4], ["Studio Wireless, Headset", "Other Phones, Headset"]);
}

#[test]
fn a_double_click_goes_to_sonar_if_that_plays_in_the_headset() {
    let (outputs, mics) = mix::made_up_devices();
    let mut state = State { outputs, mics, ..Default::default() };
    let ids = |kept: &Kept| kept.switch.clone().map(|half| half.map(|half| half.id).unwrap_or_default());
    // What an older version put there by itself gives way, and what somebody chose doesn't.
    let old = [Some(Half::of(&state.outputs[0])), Some(Half::of(&state.outputs[2]))];
    let mut kept = Kept { switch: old.clone(), ..Default::default() };
    assert!(kept.fill(&state) && !kept.fill(&state));
    assert_eq!(ids(&kept), ["sonar", "socket"]);
    let mut chosen = Kept { switch: old, picked: [true; 2], ..Default::default() };
    assert!(!chosen.fill(&state));
    // Once the monitor is switched on, it's more of a speaker than a microphone's socket.
    state.outputs[4].off = false;
    assert!(kept.fill(&state));
    assert_eq!(ids(&kept), ["sonar", "screen"]);
}

#[test]
fn sonar_keeps_its_side_until_it_says_where_it_goes() {
    let (outputs, mics) = mix::made_up_devices();
    let mut state = State { outputs, mics, ..Default::default() };
    let mut kept = Kept::default();
    kept.fill(&state);
    let left = |kept: &Kept| kept.switch[0].as_ref().unwrap().id.clone();
    assert_eq!(left(&kept), "sonar");
    // After a start it's a moment before it answers, or longer if it starts later.
    let said: Vec<_> = state.outputs.iter_mut().map(|o| o.behind.take()).collect();
    assert!(!kept.fill(&state));
    assert_eq!(left(&kept), "sonar");
    // Once it says that it plays somewhere else, the headset itself is better.
    state.outputs.iter_mut().zip(said).for_each(|(o, behind)| o.behind = behind.map(|_| "socket".into()));
    assert!(kept.fill(&state));
    assert_eq!(left(&kept), "headset");
}

#[test]
fn sonar_is_only_asked_on_this_pc() {
    use mixer::sonar::{here, routes};
    assert_eq!(here("http://127.0.0.1:5123"), Some((false, 5123)));
    assert_eq!(here("https://127.0.0.1:80"), Some((true, 80)));
    for wrong in ["http://example.com:80", "http://127.0.0.1.example.com:80", "ftp://127.0.0.1:80", "127.0.0.1:80", "http://127.0.0.1:80/x", ""] {
        assert_eq!(here(wrong), None, "{wrong}");
    }
    let said = routes(r#"[{"id":"game","deviceId":"a","isRunning":true},{"id":"mic","deviceId":"b"},{"id":"new","deviceId":"c"},{"id":"chat","deviceId":""}]"#).unwrap();
    assert_eq!(said.into_iter().collect::<Vec<_>>(), [("Gaming".to_owned(), "a".to_owned()), ("Microphone".to_owned(), "b".to_owned())]);
    assert_eq!(routes("<html>"), None);
}

#[test]
fn settings_are_read_one_by_one() {
    let file = std::env::temp_dir().join(format!("mixer-prefs-{}.json", std::process::id()));
    let mut kept = Kept::default();
    kept.prefs.step = 5;
    kept.prefs.keys[1] = Some((3, 0x4D));
    kept.prefs.hidden.insert("a.exe".into(), ("A".into(), "C:\\a.exe".into()));
    kept.prefs.called.insert("x".into(), "Desk".into());
    kept.save(&file).unwrap();
    assert_eq!(Kept::load(&file), kept);
    // From another version: what can't be read is as it was at first, and what makes no sense is put right.
    std::fs::write(&file, r#"{"prefs": {"step": "a lot", "names": true, "rows": 900, "drawn": {"x": "Hologram"}, "swap": false, "later": [1]}}"#).unwrap();
    let prefs = Kept::load(&file).prefs;
    assert_eq!((prefs.step, prefs.names, prefs.rows, prefs.drawn.len(), prefs.swap), (2, true, 8, 0, false));
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn what_is_hidden_and_renamed_is_so_everywhere() {
    let (outputs, mics) = mix::made_up_devices();
    let mut state = State { outputs, mics, current: Some("sonar".into()), mic: Some("yeti".into()), ..Default::default() };
    let mut prefs = mixer::keep::Prefs::default();
    prefs.away.extend(["socket".into(), "sonar".into()]);
    prefs.called.insert("sonar".into(), "Cans".into());
    prefs.drawn.insert("headset".into(), Kind::Earbuds);
    prefs.dress(&mut state);
    let ids = |state: &State| state.choices(false).iter().map(|o| o.id.clone()).collect::<Vec<_>>();
    // The one in use is always there, or nobody could see which it is.
    assert_eq!(ids(&state), ["sonar", "headset", "screen"]);
    let face = |id: &str| state.face(state.output(id).unwrap());
    assert_eq!((face("sonar").name.as_str(), face("sonar").kind, face("headset").kind), ("Cans", Kind::Earbuds, Kind::Earbuds));
    assert_eq!(state.known(false).len(), 4);
    // Also behind the name of a program that plays there. Of two that are alike, nobody knows which it is.
    let app = &apps(&[stream(r"C:\a\Game.exe", "headset", 1.0, true, None)], &state.outputs, Some("sonar"), (0, mix::STAYS), |_| "Game".into())[0];
    assert_eq!(app.elsewhere.as_deref(), Some("Studio Wireless"));
    prefs.called.insert("headset".into(), "Kitchen".into());
    let place = |state: &mut State| {
        state.apps = vec![app.clone()];
        prefs.dress(state);
        state.apps[0].elsewhere.clone().unwrap()
    };
    assert_eq!(place(&mut state), "Kitchen");
    state.outputs.push(output("second", "Studio Wireless", Kind::Headset, false));
    assert_eq!(place(&mut state), "Studio Wireless");
    state.outputs.pop();
    prefs.every = true;
    prefs.dress(&mut state);
    assert_eq!(state.known(false).len(), 5);
}

#[test]
fn a_microphone_is_called_after_what_it_is() {
    for (full, short) in [("Microphone (Yeti X)", "Yeti X"), ("Microphone (HyperX Cloud Alpha Wireless)", "HyperX Cloud Alpha Wireless"), ("Microphone Array (2- Realtek Audio)", "Realtek Audio"), ("SteelSeries Sonar - Microphone (SteelSeries Sonar Virtual Audio Device)", "SteelSeries Sonar - Microphone")] {
        assert_eq!(mix::short_name(full), short);
    }
}
