//! Tries the real sound of this PC, and puts everything back: the volume and mute of a program that plays, and with `switch`
//! the output as well. Something has to be playing.
use mixer::{mix::State, sound::{self, Ask}};
use std::{sync::{Arc, Mutex}, thread::sleep, time::Duration};

fn main() {
    let state = Arc::new(Mutex::new(State::default()));
    let ask = sound::start(state.clone(), Default::default(), |calls| if !calls.is_empty() { println!("calls go {calls:?}") });
    let show = |what: &str| { sleep(Duration::from_millis(500)); println!("\n{what}\n{:#?}", state.lock().unwrap()) };
    show("at first");
    let first = state.lock().unwrap().clone();
    ask.send(Ask::Watch(true)).unwrap();
    show("while the popup is open");
    if let Some(app) = first.apps.iter().find(|app| app.playing) {
        ask.send(Ask::Volume(app.key.clone(), 37)).unwrap();
        ask.send(Ask::Mute(app.key.clone(), true)).unwrap();
        show("at 37 and muted");
        ask.send(Ask::Volume(app.key.clone(), app.volume)).unwrap();
        ask.send(Ask::Mute(app.key.clone(), app.muted)).unwrap();
        show("put back");
    }
    if std::env::args().any(|arg| arg == "switch") {
        for output in first.outputs.iter().filter(|output| !output.made_up) {
            ask.send(Ask::Output(output.id.clone())).unwrap();
            show(&format!("to {}", output.name));
        }
        ask.send(Ask::Output(first.current.clone().unwrap())).unwrap();
        show("back again");
    }
}
