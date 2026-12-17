//! One Freefall per Windows sign-in: the names the first instance holds, so a
//! second launch finds it, shows its window and exits.

/// The mutex the running app holds (Local\: this sign-in session only).
pub const MUTEX: &str = "Local\\Freefall.App.SingleInstance";
/// The main window's class, found by a second launch.
pub const WINDOW_CLASS: &str = "Freefall.App.Window";
/// The live session's floating drop.
pub const OVERLAY_CLASS: &str = "Freefall.App.Overlay";
/// The registered message a second launch posts: show the window.
pub const SHOW_MESSAGE: &str = "Freefall.App.Show";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_distinct_and_session_local() {
        assert!(MUTEX.starts_with("Local\\"));
        let all = [MUTEX, WINDOW_CLASS, OVERLAY_CLASS, SHOW_MESSAGE];
        for (i, a) in all.iter().enumerate() {
            assert!(a.len() < 256 && !a.is_empty());
            assert!(all[i + 1..].iter().all(|b| b != a));
        }
    }
}
