//! How the library's sidebar is laid out: in full, as a rail of icons, or chosen by the
//! window's width. The choice is kept in `layout.json` beside the window state, since it
//! belongs to this computer's screen rather than to the writer's library.

use serde::{Deserialize, Serialize};

const FILE: &str = "layout.json";

/// Below this width an automatic sidebar folds to its rail.
pub const RAIL_BELOW: f32 = 1000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sidebar {
    #[default]
    Auto,
    Expanded,
    Collapsed,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    sidebar: Sidebar,
}

pub fn load(dir: Option<&std::path::Path>) -> Sidebar {
    dir.and_then(|d| std::fs::read_to_string(d.join(FILE)).ok())
        .and_then(|s| serde_json::from_str::<Saved>(&s).ok())
        .map(|s| s.sidebar)
        .unwrap_or_default()
}

fn save(dir: Option<&std::path::Path>, sidebar: Sidebar) {
    let Some(dir) = dir else { return };
    if let Ok(json) = serde_json::to_string(&Saved { sidebar }) {
        let _ = std::fs::write(dir.join(FILE), json);
    }
}

pub fn rail(app: &crate::app::App) -> bool {
    match app.sidebar {
        Sidebar::Collapsed => true,
        Sidebar::Expanded => false,
        Sidebar::Auto => app.width < RAIL_BELOW,
    }
}

pub fn toggle(app: &mut crate::app::App) {
    app.sidebar = if rail(app) { Sidebar::Expanded } else { Sidebar::Collapsed };
    save(app.data_dir.as_deref(), app.sidebar);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_survives_a_restart_and_auto_follows_the_width() {
        let dir = tempfile::tempdir().expect("dir");
        assert_eq!(load(Some(dir.path())), Sidebar::Auto);
        save(Some(dir.path()), Sidebar::Collapsed);
        assert_eq!(load(Some(dir.path())), Sidebar::Collapsed);
        std::fs::write(dir.path().join(FILE), "not json").unwrap();
        assert_eq!(load(Some(dir.path())), Sidebar::Auto, "an unreadable file falls back");
    }
}
