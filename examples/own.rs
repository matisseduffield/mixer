//! Tries giving a program its own output on this PC's real sound, with a program that's given: `own <player.exe> <words that make it play
//! and follow> -- <words that make it stay where it began>`. Only that program is touched, and it has nothing of its own afterwards.
use mixer::{mix::{self, App, State}, sound::{self, Ask, Rules}};
use std::{collections::BTreeMap, process::{Child, Command}, sync::{Arc, Mutex}, thread::sleep, time::Duration};

struct Player(Child);
impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let (path, rest) = words.split_first().expect("which program?");
    let (follows, stays) = rest.split_at(rest.iter().position(|word| word == "--").expect("-- between the two"));
    let start = |how: &[String]| Player(Command::new(path).args(how.iter().filter(|word| *word != "--")).spawn().unwrap());
    let key = mix::key(path);
    let state = Arc::new(Mutex::new(State::default()));
    let undone = Arc::new(Mutex::new(Vec::new()));
    let ask = {
        let (now, undone) = (state.clone(), undone.clone());
        sound::start(state.clone(), Default::default(), move |_| undone.lock().unwrap().extend(now.lock().unwrap().undone.clone()))
    };
    let tell = |what: Ask| ask.send(what).unwrap();
    let rules = |own: bool, given: &[(&str, &str)]| Ask::Rules(Rules { own, given: given.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<BTreeMap<_, _>>(), ..Default::default() });
    let row = || -> Option<App> { state.lock().unwrap().apps.iter().find(|app| app.key == key).cloned() };
    let name = |id: &str| state.lock().unwrap().output(id).map_or(id.to_owned(), |o| o.name.clone());
    let show = |what: &str| match row() {
        Some(app) => println!("{what}: own {:?}, plays {}, late {}, volume {}, refused {}", app.own.as_deref().map(name), app.elsewhere.clone().unwrap_or_else(|| "with the rest".into()), app.late, app.volume, state.lock().unwrap().refused),
        None => println!("{what}: not there"),
    };
    tell(rules(true, &[]));
    let first = state.lock().unwrap().clone();
    let outputs: Vec<_> = first.outputs.iter().filter(|o| !o.off).cloned().collect();
    println!("the rest plays on {:?}", first.current.as_deref().map(name));

    println!("\nONE THAT FOLLOWS");
    let player = start(follows);
    sleep(Duration::from_secs(2));
    tell(Ask::Volume(key.clone(), 37));
    sleep(Duration::from_millis(500));
    show("at first");
    for output in &outputs {
        tell(Ask::Own(key.clone(), Some(output.id.clone())));
        sleep(Duration::from_secs(4));
        show(&format!("given {}", output.name));
    }
    tell(Ask::Own(key.clone(), None));
    sleep(Duration::from_secs(4));
    show("given back");
    drop(player);
    sleep(Duration::from_secs(1));

    println!("\nONE THAT STAYS");
    let to = outputs.iter().find(|o| Some(&o.id) != first.current.as_ref()).expect("a second output");
    let player = start(stays);
    sleep(Duration::from_secs(2));
    show("at first");
    tell(Ask::Own(key.clone(), Some(to.id.clone())));
    sleep(Duration::from_secs(1));
    show("a second later");
    sleep(Duration::from_secs(3));
    show("a while later");
    drop(player);
    sleep(Duration::from_secs(1));
    let player = start(stays);
    sleep(Duration::from_secs(3));
    show("started again");
    drop(player);
    sleep(Duration::from_secs(1));

    println!("\nSWITCHED OFF WHILE IT DOESN'T RUN");
    tell(rules(false, &[(&key, &to.id)]));
    sleep(Duration::from_secs(1));
    println!("undone {:?}", undone.lock().unwrap());
    let player = start(follows);
    sleep(Duration::from_secs(4));
    show("started again");
    println!("undone {:?}", undone.lock().unwrap());
    tell(rules(true, &[]));
    sleep(Duration::from_secs(1));
    show("switched on");
    // Whatever happened, nothing stays behind.
    tell(Ask::Own(key.clone(), None));
    sleep(Duration::from_secs(1));
    show("at the end");
    drop(player);
}
