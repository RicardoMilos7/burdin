//! The build profile programs are compiled with (`spec/profiles.md`), as `build.profile` and `build.profile_name`
//! report it (`spec/const-eval.md`, CE4a). The driver records the profile's name here once it has resolved it, before
//! the front end starts, like the target (`crate::target`); a tool that never resolves one (the language server, the
//! REPL) sees `dev`, the default profile.

use std::sync::Mutex;

static NAME: Mutex<Option<&'static str>> = Mutex::new(None);

/// Records the name of the profile the program is compiled with.
pub fn set(name: &str) {
    let mut slot = NAME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if slot.is_some_and(|old| old == name) {
        return;
    }
    // A command resolves one profile, so leaking its short name once is cheaper than threading an owned string
    // through every stage that may evaluate a constant.
    *slot = Some(Box::leak(name.to_string().into_boxed_str()));
}

/// The name of the profile programs are compiled with now: `dev` until the driver records another.
pub fn name() -> &'static str {
    NAME.lock().unwrap_or_else(std::sync::PoisonError::into_inner).unwrap_or("dev")
}
