// Display language, chosen in the settings panel and saved in config.toml.
use crate::state::{self,Key};
use std::sync::atomic::{AtomicBool,Ordering};

static THAI:AtomicBool=AtomicBool::new(false); // English unless chosen

pub fn load(){set(state::load(Key::Language)==Some(1));}
pub fn set(thai:bool){THAI.store(thai,Ordering::Relaxed);}
pub fn thai()->bool {THAI.load(Ordering::Relaxed)}
pub fn pick(english:&'static str,thai_text:&'static str)->&'static str {
    if thai() {thai_text} else {english}
}
