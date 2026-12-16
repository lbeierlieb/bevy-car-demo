//! The web's audio side: the AudioWorklet (`web/audio.js`) runs the game's own module
//! (no game started in it) and only this, the mixer (`mixer::Mixer`), through the
//! exports in `main.rs`. The messages come from the page, the game's (`output::send`).

use std::cell::RefCell;

use super::mixer::Mixer;

thread_local! {
    /// Boxed: where its blocks are stays put for the worklet's view of them.
    static MIXER: RefCell<Option<Box<Mixer>>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Mixer) -> T) -> T {
    MIXER.with(|mixer| f(mixer.borrow_mut().get_or_insert_with(Box::default)))
}

/// Takes a message from the game.
pub fn message(words: &[u32]) {
    with(|mixer| mixer.take(words));
}

/// Mixes the next `frames` (at most `mixer::QUANTUM`): where they are, left then right,
/// `QUANTUM` floats each.
pub fn render(frames: usize) -> *const f32 {
    with(|mixer| {
        mixer.render(frames);
        mixer.out()
    })
}
