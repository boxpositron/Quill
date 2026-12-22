//! The window reopens where it was (Tauri's `plugin-window-state` in the web
//! app): its frame and whether it was maximized or full screen, saved when it
//! closes or the app quits and applied before the window first opens. The file
//! is `window-state.json` in the app's data folder.

use std::cell::RefCell;
use std::path::Path;

use rune::{WindowHandle, WindowOptions, WindowPlacement};
use serde::{Deserialize, Serialize};

const FILE: &str = "window-state.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    /// The frame's top-left and the content's size, in physical desktop pixels.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
    pub full_screen: bool,
}

thread_local! {
    static WINDOW: RefCell<Option<WindowHandle>> = const { RefCell::new(None) };
}

pub fn load(dir: &Path) -> Option<Saved> {
    let saved: Saved = serde_json::from_str(&std::fs::read_to_string(dir.join(FILE)).ok()?).ok()?;
    (saved.width >= 200 && saved.height >= 150).then_some(saved)
}

/// What to keep from `placement`, given what was saved before. A minimized window
/// keeps the last frame; a maximized or full-screen one keeps the frame it
/// restores to, which the system reports on Windows and the last save holds elsewhere.
pub fn merge(previous: Option<Saved>, placement: &WindowPlacement) -> Option<Saved> {
    if placement.minimized {
        return previous;
    }
    let spanning = placement.maximized || placement.full_screen;
    let frame = match (spanning, placement.restore, previous) {
        (false, _, _) => (placement.position, placement.content_size),
        (true, Some(restore), _) => restore,
        (true, None, Some(p)) => ((p.x, p.y), (p.width, p.height)),
        (true, None, None) => (placement.position, placement.content_size),
    };
    Some(Saved {
        x: frame.0.0,
        y: frame.0.1,
        width: frame.1.0,
        height: frame.1.1,
        maximized: placement.maximized,
        full_screen: placement.full_screen,
    })
}

/// Opens the window at the saved frame; the size in `AppSpec` stays the default.
pub fn apply<S: 'static>(app: rune::App<S>, saved: Option<Saved>) -> rune::App<S> {
    let Some(saved) = saved else { return app };
    let mut options = WindowOptions::default();
    options.position = Some((saved.x, saved.y));
    options.physical_size = Some((saved.width, saved.height));
    app.window_options(options).maximized(saved.maximized).full_screen(saved.full_screen)
}

/// `App::on_window`: the handle the save reads from.
pub fn remember(handle: &WindowHandle) {
    WINDOW.with(|w| *w.borrow_mut() = Some(handle.clone()));
}

/// `App::on_ready`: a frame saved on a display that is gone opens centred instead.
pub fn keep_on_screen(handle: &WindowHandle) {
    if handle.placement().is_some_and(|p| p.display.is_none()) {
        handle.center();
    }
}

/// Written on close and quit (`app::exit`), while the window still exists.
pub fn save(app: &mut crate::app::App, _: &mut rune::Tx) {
    let Some(dir) = app.data_dir.clone() else { return };
    let Some(placement) = WINDOW.with(|w| w.borrow().as_ref().and_then(WindowHandle::placement)) else { return };
    let Some(saved) = merge(load(&dir), &placement) else { return };
    let written = serde_json::to_vec_pretty(&saved).map_err(std::io::Error::other).and_then(|bytes| {
        let tmp = dir.join(format!("{FILE}.tmp"));
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(tmp, dir.join(FILE))
    });
    if let Err(e) = written {
        eprintln!("quill-native: the window's place was not saved: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placement(position: (i32, i32), size: (u32, u32)) -> WindowPlacement {
        WindowPlacement { position, content_size: size, scale: 1.0, ..Default::default() }
    }

    #[test]
    fn a_normal_window_is_saved_as_it_stands() {
        let p = placement((40, 60), (1100, 700));
        assert_eq!(
            merge(None, &p),
            Some(Saved { x: 40, y: 60, width: 1100, height: 700, maximized: false, full_screen: false })
        );
    }

    #[test]
    fn maximized_and_minimized_windows_keep_the_frame_they_return_to() {
        let frame = Saved { x: 40, y: 60, width: 1100, height: 700, maximized: false, full_screen: false };
        let before = Some(frame);
        let maximized = WindowPlacement { maximized: true, ..placement((0, 0), (1920, 1040)) };
        assert_eq!(merge(before, &maximized), Some(Saved { maximized: true, ..frame }));
        let reported = WindowPlacement { restore: Some(((5, 6), (900, 650))), ..maximized };
        assert_eq!(
            merge(before, &reported),
            Some(Saved { x: 5, y: 6, width: 900, height: 650, maximized: true, full_screen: false })
        );
        let minimized = WindowPlacement { minimized: true, ..placement((-32000, -32000), (0, 0)) };
        assert_eq!(merge(before, &minimized), before);
        assert_eq!(merge(None, &minimized), None);
    }

    #[test]
    fn an_unreadable_or_tiny_saved_window_is_ignored() {
        let dir = tempfile::tempdir().expect("dir");
        assert_eq!(load(dir.path()), None);
        std::fs::write(dir.path().join(FILE), "{").expect("write");
        assert_eq!(load(dir.path()), None);
        std::fs::write(
            dir.path().join(FILE),
            r#"{"x":0,"y":0,"width":10,"height":10,"maximized":false,"full_screen":false}"#,
        )
        .expect("write");
        assert_eq!(load(dir.path()), None);
        std::fs::write(
            dir.path().join(FILE),
            r#"{"x":-5,"y":9,"width":1000,"height":700,"maximized":true,"full_screen":false}"#,
        )
        .expect("write");
        assert_eq!(load(dir.path()).map(|s| (s.x, s.maximized)), Some((-5, true)));
    }
}
