//! Settings > System > Backup: the whole library to one zip, and back from one. The zip
//! and the swap are `quill_core::backup`; this is the dialogs, the confirmation and
//! making the app show the restored library.

use std::path::PathBuf;

use quill_core::backup::{self, Counts, Manifest};
use quill_core::{providers, settings};
use rune::{El, FileDialogOptions, FileDialogResult, Tx, col, row, text};

use crate::app::{App, Screen, Writing};
use crate::dialogs::Dialog;
use crate::settings::{card, settings_row};
use crate::theme::Theme;
use crate::ui;

/// A backup chosen to restore, read but not yet applied.
pub struct Pending {
    path: PathBuf,
    manifest: Manifest,
}

#[derive(Default)]
pub struct Backup {
    pub pending: Option<Pending>,
    /// An export or a restore is running.
    pub busy: bool,
}

fn noun(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn describe(c: &Counts) -> String {
    [
        noun(c.documents, "document", "documents"),
        noun(c.tags, "tag", "tags"),
        noun(c.links, "link", "links"),
        noun(c.knowledge, "knowledge item", "knowledge items"),
        noun(c.maps, "mind map", "mind maps"),
    ]
    .join(", ")
}

fn made_on(manifest: &Manifest) -> String {
    chrono::DateTime::parse_from_rfc3339(&manifest.created_at)
        .map(|t| t.with_timezone(&chrono::Local).format("%b %-d, %Y, %I:%M %p").to_string())
        .unwrap_or_else(|_| manifest.created_at.clone())
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

pub fn choose_export(_: &mut App, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Export a backup".into(),
        file_name: Some(format!("kahku-backup-{}.zip", chrono::Local::now().format("%Y-%m-%d"))),
        ..Default::default()
    }
    .filter("Backups", &["zip"]);
    tx.save_file(options, |app: &mut App, answer: FileDialogResult, _| match answer {
        Ok(Some(path)) => export_to(app, path.with_extension("zip")),
        Ok(None) => {}
        Err(e) => app.toast(format!("No file chooser is available: {e}"), true),
    });
}

fn export_to(app: &mut App, path: PathBuf) {
    let Some(dir) = app.data_dir.clone() else {
        app.toast("The library is not open, so there is nothing to back up", true);
        return;
    };
    app.settings.backup.busy = true;
    app.run(move |ctx| {
        let done = ctx.block(backup::export(&ctx.pool, &dir, &path));
        Box::new(move |app: &mut App| {
            app.settings.backup.busy = false;
            match done {
                Ok(m) => app.toast(format!("Saved {}: {}", file_name(&path), describe(&m.counts)), false),
                Err(e) => app.toast(format!("The backup failed: {e}"), true),
            }
        })
    });
}

pub fn choose_restore(_: &mut App, tx: &mut Tx) {
    let options =
        FileDialogOptions { title: "Restore from a backup".into(), ..Default::default() }.filter("Backups", &["zip"]);
    tx.open_file(options, |app: &mut App, answer: FileDialogResult, _| match answer {
        Ok(Some(path)) => read_backup(app, path),
        Ok(None) => {}
        Err(e) => app.toast(format!("No file chooser is available: {e}"), true),
    });
}

/// Reads what the chosen backup holds, without changing anything.
fn read_backup(app: &mut App, path: PathBuf) {
    app.run(move |_| {
        let read = backup::inspect(&path);
        Box::new(move |app: &mut App| match read {
            Ok(manifest) => app.settings.backup.pending = Some(Pending { path, manifest }),
            Err(e) => {
                app.settings.backup.pending = None;
                app.toast(e.to_string(), true);
            }
        })
    });
}

fn confirm_restore(app: &mut App, tx: &mut Tx) {
    let (Some(pending), Some(dir)) = (app.settings.backup.pending.take(), app.data_dir.clone()) else { return };
    // What is open is saved to the library about to be replaced (and so into its safety
    // backup), then let go, so nothing of it is written over the restored library.
    crate::editor::flush(app);
    app.editor = None;
    app.board = None;
    app.map_editor = None;
    app.source = None;
    app.linked_file = None;
    app.card_form = None;
    app.doc_view = Default::default();
    app.dialog = Dialog::None;
    app.screen = Screen::Library;
    tx.set_title("kahku");
    app.settings.backup.busy = true;
    app.run(move |ctx| {
        let done = ctx.block(backup::restore(&pending.path, &dir));
        Box::new(move |app: &mut App| {
            app.settings.backup.busy = false;
            match done {
                Ok(r) => {
                    reload(app);
                    app.toast(
                        format!(
                            "Restored {}. The library you had is saved as {} in the backups folder",
                            describe(&r.manifest.counts),
                            file_name(&r.safety_backup)
                        ),
                        false,
                    );
                }
                Err(e) => {
                    crate::library::refresh(app);
                    app.toast(format!("The restore failed and your library was left as it was: {e}"), true);
                }
            }
        })
    });
}

/// Shows the restored library everywhere the app keeps a copy of it, as the start does.
fn reload(app: &mut App) {
    app.library.selecting = false;
    app.library.selected.clear();
    app.library.menu = None;
    app.settings.endpoint_for = None;
    crate::library::refresh(app);
    crate::collect::reload(app);
    crate::styles::reload(app);
    crate::settings::reload(app);
    app.run(|ctx| {
        let looks = crate::theme::load(ctx);
        let loaded = ctx.block(settings::load(&ctx.pool)).ok();
        let active = ctx.block(providers::get_active(&ctx.pool));
        Box::new(move |app: &mut App| {
            app.looks = looks;
            app.theme = app.looks.resolve(app.system_dark.get());
            if let Some(s) = loaded {
                crate::i18n::apply(&s.language);
                app.writing = Writing::from(&s);
                app.library.compact = s.density == "compact";
            }
            match active {
                Ok(provider) => {
                    app.assistant.provider = provider;
                    app.assistant.provider_error = None;
                }
                Err(e) => app.assistant.provider_error = Some(e.to_string()),
            }
        })
    });
}

fn pending_view(t: &Theme, pending: &Pending) -> El {
    let m = &pending.manifest;
    col()
        .key("backup-pending")
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .child(text(file_name(&pending.path)).font(ui::LABEL).color(t.text1))
        .child(
            text(format!("Made {} with kahku {}. It holds {}.", made_on(m), m.app_version, describe(&m.counts)))
                .font(ui::SMALL)
                .color(t.text2)
                .wrap()
                .selectable(true),
        )
        .child(ui::notice_error(
            t,
            "Restoring replaces your whole library with this backup. The library you have now is saved first, \
             in the backups folder, so you can restore it again. API keys are not in a backup.",
        ))
        .child(
            row()
                .gap(8.0)
                .child(ui::danger(t, "backup-restore-confirm", "Replace my library", confirm_restore))
                .child(ui::button(t, "backup-restore-cancel", "Cancel", |app, _| app.settings.backup.pending = None)),
        )
}

pub fn panel(app: &App) -> El {
    let t = &app.theme;
    let state = &app.settings.backup;
    let action = |key: &str, label: &str, on: fn(&mut App, &mut Tx)| {
        if state.busy { ui::button(t, key, label, |_, _| {}) } else { ui::button(t, key, label, on) }
    };
    let mut rows = vec![
        settings_row(
            t,
            "Export a backup",
            "Saves your documents with their history, tags, links, knowledge, boards, mind maps, styles, settings and themes to one zip file.",
            action("backup-export", "Export a backup…", choose_export),
        ),
        settings_row(
            t,
            "Restore from a backup",
            "Brings back a library saved by kahku. It replaces the one you have now.",
            action("backup-restore", "Restore from a backup…", choose_restore),
        ),
    ];
    if let Some(pending) = &state.pending {
        rows.push(pending_view(t, pending));
    }
    col().gap(6.0).child(card(t, "system-backup", rows))
}
