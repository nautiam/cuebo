//! Keeps the machine awake while the music plays.

use std::any::Any;

/// Asks the system to stay awake until the returned value is dropped.
pub type Request = Box<dyn FnMut() -> Result<Box<dyn Any + Send>, String> + Send>;

pub struct Awake {
    request: Request,
    held: Option<Box<dyn Any + Send>>,
    refused: bool,
}

impl Awake {
    pub fn new(request: Request) -> Awake {
        Awake {
            request,
            held: None,
            refused: false,
        }
    }

    /// The display and idle sleep, through `keepawake`.
    pub fn system() -> Awake {
        Awake::new(Box::new(|| {
            keepawake::Builder::default()
                .display(true)
                .idle(true)
                .reason("Playing")
                .app_name("Cuebo")
                .app_reverse_domain("io.github.nautiam.cuebo")
                .create()
                .map(|held| Box::new(held) as Box<dyn Any + Send>)
                .map_err(|error| error.to_string())
        }))
    }

    pub fn update(&mut self, playing: bool) {
        if !playing {
            self.held = None;
            self.refused = false;
            return;
        }
        if self.held.is_some() || self.refused {
            return;
        }
        // Refused: the machine may sleep, and the music plays on.
        match (self.request)() {
            Ok(held) => self.held = Some(held),
            Err(_) => self.refused = true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    struct Hold(Arc<AtomicUsize>);

    impl Drop for Hold {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }

    #[test]
    fn the_machine_is_kept_awake_only_while_playing() {
        let held = Arc::new(AtomicUsize::new(0));
        let count = held.clone();
        let mut awake = Awake::new(Box::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(Hold(count.clone())) as Box<dyn Any + Send>)
        }));
        awake.update(true);
        awake.update(true);
        assert_eq!(held.load(Ordering::SeqCst), 1);
        awake.update(false);
        assert_eq!(held.load(Ordering::SeqCst), 0);
        awake.update(true);
        assert_eq!(held.load(Ordering::SeqCst), 1);
        drop(awake);
        assert_eq!(held.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn a_refused_request_is_not_an_error_and_not_asked_again_while_playing() {
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        let mut awake = Awake::new(Box::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            Err("no session bus".to_string())
        }));
        for _ in 0..10 {
            awake.update(true);
        }
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        awake.update(false);
        awake.update(true);
        assert_eq!(asked.load(Ordering::SeqCst), 2);
    }
}
