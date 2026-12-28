//! Prints the clicks and the keys the recorder sees for ten seconds: does the
//! capture work in this environment?

use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

fn main() {
    let backend = ssr_core::input::select();
    println!("{}: click and type anywhere for 10 s", backend.name());
    let (tx, rx) = channel();
    let _listening = backend
        .start(tx, ssr_core::Lang::detect())
        .expect("listening");
    let end = Instant::now() + Duration::from_secs(10);
    let mut count = 0;
    while let Ok(event) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
        count += 1;
        println!("{event:?}");
    }
    println!("{count} events");
}
