use crate::ui::Pressable;
use quill_core::documents::slugify;
use quill_core::export::{self, ExportFormat, ExportFormatInfo, ExportRequest};
use quill_core::import::read_text_file;
use rune::{El, FileDialogOptions, FileDialogResult, Tx, col, row, text};

use crate::app::App;
use crate::dialogs::Dialog;
use crate::doc::markdown;
use crate::editor::Body;
use crate::import;
use crate::theme::Theme;
use crate::ui;

const IMPORTABLE: [&str; 8] = ["md", "markdown", "txt", "text", "pdf", "html", "htm", "docx"];

pub fn choose_import(_: &mut App, tx: &mut Tx) {
    let options =
        FileDialogOptions { title: "Open a file".into(), ..Default::default() }.filter("Documents", &IMPORTABLE);
    tx.open_file(options, |app: &mut App, answer: FileDialogResult, tx| match answer {
        Ok(Some(path)) => import_path(app, path.to_string_lossy().into_owned(), tx),
        Ok(None) => {}
        Err(e) => app.toast(format!("No file chooser is available: {e}"), true),
    });
}

pub fn import_path(app: &mut App, path: String, tx: &mut Tx) {
    tx.instant();
    app.run(move |_| {
        let read = read_text_file(&path).map_err(|e| e.to_string());
        let markdown = std::path::Path::new(&path)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"));
        Box::new(move |app: &mut App| match read.map(|file| import::to_document(&file)) {
            Ok(doc) => app.create_with_file(doc, markdown.then_some(path)),
            Err(e) => app.toast(format!("The file could not be read: {e}"), true),
        })
    });
}

fn body_json(app: &App, id: &str) -> Option<serde_json::Value> {
    match app.editor.as_ref().filter(|e| e.id == id).map(|e| &e.body) {
        Some(Body::Editable { ydoc, .. }) => Some(ydoc.to_prosemirror()),
        _ => None,
    }
}

fn choose_path(app: &mut App, id: String, format: ExportFormat, tx: &mut Tx) {
    let title = app.document(&id).map(|d| d.title.clone()).unwrap_or_default();
    app.dialog = Dialog::None;
    let options = FileDialogOptions {
        title: "Export".into(),
        file_name: Some(format!("{}.{}", slugify(&title), format.extension())),
        ..Default::default()
    }
    .filter(ExportFormatInfo::from(format).label, &[format.extension()]);
    tx.save_file(options, move |app: &mut App, answer: FileDialogResult, _| match answer {
        Ok(Some(path)) => export_to(app, &id, format, path.to_string_lossy().into_owned()),
        Ok(None) => {}
        Err(e) => app.toast(format!("No file chooser is available: {e}"), true),
    });
}

pub fn export_to(app: &mut App, id: &str, format: ExportFormat, path: String) {
    let Some(document) = body_json(app, id) else {
        app.toast("Open the document to export it", true);
        return;
    };
    let title = app.document(id).map(|d| d.title.clone()).unwrap_or_default();
    let markdown = (format == ExportFormat::Markdown).then(|| markdown::to_markdown(&document));
    let request = ExportRequest { path, document: Some(document), markdown, format, title, author: None };
    app.run(move |_| {
        let done = export::export(&request);
        Box::new(move |app: &mut App| match done {
            Ok(outcome) => {
                let mut note = format!("Exported {} ({} bytes)", outcome.path, outcome.bytes);
                if !outcome.warnings.is_empty() {
                    note.push_str(&format!(". Not carried over: {}", outcome.warnings.join("; ")));
                }
                app.toast(note, !outcome.warnings.is_empty());
            }
            Err(e) => app.toast(format!("The export failed: {e}"), true),
        })
    });
}

pub fn export_view(t: &Theme, id: &str) -> El {
    let mut list = col().key("export-formats").role("listbox").label("Format").gap(6.0).w_full().focus_group();
    for format in ExportFormat::all() {
        let info = ExportFormatInfo::from(format);
        let doc = id.to_string();
        list = list.child(
            row()
                .key(format!("export-{}", info.extension))
                .role("option")
                .label(info.label)
                .focusable(true)
                .w_full()
                .px(12.0)
                .py(10.0)
                .gap(12.0)
                .radius(3.0)
                .border(1.0, t.border)
                .hover(t.hover)
                .press(t.active)
                .focus_ring(2.0, 1.0, t.focus)
                .pressable(move |app: &mut App, tx| choose_path(app, doc.clone(), format, tx))
                .child(text(info.label).font(ui::LABEL).color(t.text1).w(140.0).a11y_hidden())
                .child(text(info.description).font(ui::SMALL).color(t.text3).a11y_hidden()),
        );
    }
    list
}
