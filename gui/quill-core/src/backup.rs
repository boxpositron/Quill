//! Whole-library backup: one zip that holds everything a writer keeps, and a restore
//! that puts it back.
//!
//! # The zip
//!
//! * `manifest.json`: the format name (`kahku-backup`), the format version, the app
//!   version, when it was made and counts of what it holds.
//! * `library.db`: a consistent snapshot of the database taken with `VACUUM INTO`, so the
//!   app can keep running while it is made. It holds documents with their Yjs update logs
//!   and snapshots, settings, the providers list, custom themes, tags with colours, links,
//!   knowledge, boards, mind maps and writing styles. Tables that only describe this
//!   device (the signed-in account mirror, credential metadata, sync state and queues,
//!   job logs, linked file paths, presence, first-run state) are emptied in the snapshot,
//!   so no account detail travels in the file and a restore never touches them.
//! * `files/...`: every other file of the library in the data folder (document versions,
//!   comments, chats). Left out: the live database and its `-wal`/`-shm` files, `backups/`
//!   (earlier safety backups), the sidecar's `database/` and model caches, updater state,
//!   logs, lock and temporary files, `window-state.json`, `layout.json`, and anything whose
//!   name suggests a secret. API keys live in the system keychain; this module never reads
//!   or writes it, so a restored library has to be given its keys again.
//!
//! # How restore swaps the library in
//!
//! The native app holds one pool on `quill.db` for its whole life, and clones of it live in
//! long-running parts (the agent server, collaboration, connectors) that cannot be handed a
//! new pool. A `pending-restore` marker applied when the pool next opens would also need an
//! app restart before anything shows. So restore never replaces `quill.db`. It copies the
//! backup's rows into the live file in one SQLite transaction (`ATTACH` the staged
//! `library.db`, clear the library tables, copy the backup's rows in, check foreign keys,
//! commit), through a short-lived pool of its own. Every connection of the app sees the
//! restored data from its next statement, and nothing needs closing or reopening.
//!
//! The order is chosen so that a failure leaves the current library intact:
//!
//! 1. the backup is validated and unpacked into a staging folder inside the data folder;
//! 2. its database is opened in the staging folder and migrated like the app's own;
//! 3. the current library is saved as `backups/before-restore-<timestamp>.zip`;
//! 4. the current library files are moved aside and the staged ones renamed into place;
//! 5. the database transaction runs. If it fails the transaction rolls back and the files
//!    are moved back, so the current library is as it was.
//!
//! The caller must still refresh whatever it holds in memory (open documents, lists).

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Connection, Row, SqliteConnection, SqlitePool};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::db;
use crate::error::{AppError, AppResult};
use crate::workspace;

/// The `format` field of a manifest.
pub const FORMAT: &str = "kahku-backup";
/// The newest format this build writes and reads.
pub const FORMAT_VERSION: u32 = 1;

const MANIFEST: &str = "manifest.json";
const DATABASE: &str = "library.db";
const FILES: &str = "files/";
const LIVE_DATABASE: &str = "quill.db";
const MAX_MANIFEST: u64 = 1 << 20;
/// The most a backup may unpack to.
const MAX_UNCOMPRESSED: u64 = 4 * 1024 * 1024 * 1024;

/// The tables a backup carries, parents before the tables that refer to them.
const LIBRARY_TABLES: [&str; 11] = [
    "documents",
    "ydoc_updates",
    "settings",
    "custom_themes",
    "providers",
    "workspace_tags",
    "workspace_links",
    "workspace_boards",
    "workspace_knowledge",
    "workspace_maps",
    "workspace_styles",
];

/// Top-level names in the data folder that are not part of the library.
const NOT_LIBRARY: [&str; 15] = [
    LIVE_DATABASE,
    "quill.db-wal",
    "quill.db-shm",
    "quill.db-journal",
    "backups",
    "logs",
    "log",
    "cache",
    "caches",
    "database",
    "fastembed",
    ".venv",
    "native-updates",
    "window-state.json",
    "layout.json",
];

/// File name endings that are never library content: logs, locks, scratch and key files,
/// and zips (a backup saved inside the data folder must not travel inside the next one).
const NOT_LIBRARY_ENDINGS: [&str; 10] = [
    ".lock", ".log", ".tmp", ".pid", ".sock", ".pem", ".key", "-wal", "-shm", ".zip",
];

/// File names that suggest a secret.
const SECRET_WORDS: [&str; 4] = ["secret", "token", "credential", "password"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// Documents that are not in the trash.
    pub documents: u64,
    pub tags: u64,
    pub links: u64,
    pub knowledge: u64,
    pub maps: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub format_version: u32,
    pub app_version: String,
    /// RFC 3339, UTC.
    pub created_at: String,
    pub counts: Counts,
}

#[derive(Clone, Debug)]
pub struct Restored {
    pub manifest: Manifest,
    /// The zip holding the library as it was just before the restore.
    pub safety_backup: PathBuf,
    /// How many library files were put back.
    pub files: usize,
}

fn fail<E: std::fmt::Display>(what: &str) -> impl Fn(E) -> AppError + '_ {
    move |e| AppError::Other(format!("{what}: {e}"))
}

fn refuse(why: &str) -> AppError {
    AppError::Validation(why.to_string())
}

/// Whether the file or folder at `rel`, relative to the data folder, belongs to the library.
fn is_library_path(rel: &Path) -> bool {
    let names: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();
    let Some(first) = names.first() else {
        return false;
    };
    if NOT_LIBRARY.contains(&first.as_str()) || first.starts_with(".restore-") {
        return false;
    }
    !names.iter().any(|name| {
        name.starts_with(".kahku-backup-")
            || NOT_LIBRARY_ENDINGS.iter().any(|end| name.ends_with(end))
            || name == "lockfile"
            || name == ".env"
            || name.starts_with(".env.")
            || SECRET_WORDS.iter().any(|word| name.contains(word))
    })
}

/// Every library file under `root`, as (absolute path, zip name), in a stable order.
fn library_files(root: &Path) -> AppResult<Vec<(PathBuf, String)>> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, String)>) -> io::Result<()> {
        let mut entries = fs::read_dir(dir)?.collect::<io::Result<Vec<_>>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let kind = entry.file_type()?;
            let path = entry.path();
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            if kind.is_symlink() || !is_library_path(rel) {
                continue;
            }
            if kind.is_dir() {
                walk(root, &path, out)?;
            } else if kind.is_file() {
                let name: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                out.push((path.clone(), format!("{FILES}{}", name.join("/"))));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, root, &mut out).map_err(fail("could not read the data folder"))?;
    Ok(out)
}

async fn count(pool: &SqlitePool, sql: &str) -> AppResult<u64> {
    let n: i64 = sqlx::query_scalar(sql).fetch_one(pool).await?;
    Ok(n.max(0) as u64)
}

/// Opens a database file that is not the live one, migrated like the app's own. One
/// connection only, so that changing its journal mode or vacuuming it never meets another.
async fn open_alone(path: &Path) -> AppResult<SqlitePool> {
    let options = SqliteConnectOptions::new().filename(path);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;
    db::apply_migrations(&pool).await?;
    workspace::ensure_schema(&pool).await?;
    Ok(pool)
}

/// Opens the snapshot as its own database, drops what only describes this device and
/// counts what is left.
async fn prepare_snapshot(path: &Path) -> AppResult<Counts> {
    let pool = open_alone(path).await?;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table'
         AND name NOT LIKE 'sqlite_%' AND name <> '_sqlx_migrations'",
    )
    .fetch_all(&pool)
    .await?;
    for table in tables
        .iter()
        .filter(|t| !LIBRARY_TABLES.contains(&t.as_str()))
    {
        sqlx::query(&format!("DELETE FROM \"{table}\""))
            .execute(&pool)
            .await?;
    }
    let counts = Counts {
        documents: count(
            &pool,
            "SELECT COUNT(*) FROM documents WHERE deleted_at IS NULL",
        )
        .await?,
        tags: count(&pool, "SELECT COUNT(*) FROM workspace_tags").await?,
        links: count(&pool, "SELECT COUNT(*) FROM workspace_links").await?,
        knowledge: count(&pool, "SELECT COUNT(*) FROM workspace_knowledge").await?,
        maps: count(&pool, "SELECT COUNT(*) FROM workspace_maps").await?,
    };
    // Rewrite the file so the rows just dropped leave no trace in its free pages, and
    // leave it in one piece without a write-ahead log.
    sqlx::query("PRAGMA journal_mode = DELETE")
        .execute(&pool)
        .await?;
    sqlx::query("VACUUM").execute(&pool).await?;
    pool.close().await;
    Ok(counts)
}

fn add_file<W: io::Write + io::Seek>(
    zip: &mut ZipWriter<W>,
    name: &str,
    path: &Path,
) -> AppResult<()> {
    let mut file = File::open(path).map_err(fail(&format!("could not read {}", path.display())))?;
    let length = file
        .metadata()
        .map_err(fail("could not read the file size"))?
        .len();
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(length >= u64::from(u32::MAX));
    zip.start_file(name, options)
        .map_err(fail("could not write the backup"))?;
    io::copy(&mut file, zip).map_err(fail("could not write the backup"))?;
    Ok(())
}

/// Writes the whole library to the zip at `out`: a consistent snapshot of the database
/// (the app may keep running) and the library files of `data_dir`. The zip is written
/// beside `out` and renamed into place only when complete.
pub async fn export(pool: &SqlitePool, data_dir: &Path, out: &Path) -> AppResult<Manifest> {
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(fail("could not create the backup folder"))?;
    let scratch = tempfile::Builder::new()
        .prefix(".kahku-backup-")
        .tempdir_in(parent)
        .map_err(fail("could not create a temporary folder"))?;

    let snapshot = scratch.path().join(DATABASE);
    let target = snapshot
        .to_str()
        .ok_or_else(|| refuse("The backup path is not valid text."))?;
    sqlx::query("VACUUM INTO ?1")
        .bind(target)
        .execute(pool)
        .await?;
    let counts = prepare_snapshot(&snapshot).await?;

    let manifest = Manifest {
        format: FORMAT.into(),
        format_version: FORMAT_VERSION,
        app_version: env!("CARGO_PKG_VERSION").into(),
        created_at: chrono::Utc::now().to_rfc3339(),
        counts,
    };

    let mut staged = tempfile::Builder::new()
        .prefix(".kahku-backup-")
        .suffix(".zip.tmp")
        .tempfile_in(parent)
        .map_err(fail("could not create the backup file"))?;
    {
        let mut zip = ZipWriter::new(staged.as_file_mut());
        let plain = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file(MANIFEST, plain)
            .map_err(fail("could not write the backup"))?;
        serde_json::to_writer_pretty(&mut zip, &manifest)
            .map_err(fail("could not write the manifest"))?;
        add_file(&mut zip, DATABASE, &snapshot)?;
        for (path, name) in library_files(data_dir)? {
            add_file(&mut zip, &name, &path)?;
        }
        zip.finish().map_err(fail("could not finish the backup"))?;
    }
    staged
        .as_file()
        .sync_all()
        .map_err(fail("could not save the backup"))?;
    staged
        .persist(out)
        .map_err(|e| AppError::Other(format!("could not save the backup: {}", e.error)))?;
    Ok(manifest)
}

fn check_name(name: &str) -> AppResult<()> {
    let unsafe_name = name.is_empty()
        || name.starts_with('/')
        || name.starts_with('\\')
        || name.contains('\0')
        || name.as_bytes().get(1) == Some(&b':')
        || name.split(['/', '\\']).any(|part| part == "..");
    if unsafe_name {
        return Err(refuse(
            "This backup holds a file outside the library folder, so it was not opened.",
        ));
    }
    Ok(())
}

fn open_archive(zip: &Path) -> AppResult<ZipArchive<File>> {
    let file = File::open(zip).map_err(fail(&format!("could not open {}", zip.display())))?;
    ZipArchive::new(file).map_err(|_| refuse("This file is not a zip archive."))
}

/// Reads and checks a backup without changing anything: the manifest is the right format
/// and not newer than this build, `library.db` is there, no entry points outside the
/// library folder, and it does not unpack to more than 4 GB.
pub fn inspect(zip: &Path) -> AppResult<Manifest> {
    let mut archive = open_archive(zip)?;
    let mut total = 0u64;
    let mut database = false;
    for i in 0..archive.len() {
        let entry = archive
            .by_index_raw(i)
            .map_err(|_| refuse("This backup has an entry that cannot be read."))?;
        let name = entry.name().to_string();
        check_name(&name)?;
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(refuse("This backup holds a link, so it was not opened."));
        }
        total = total.saturating_add(entry.size());
        if total > MAX_UNCOMPRESSED {
            return Err(refuse(
                "This backup is larger than 4 GB when unpacked, so it was not opened.",
            ));
        }
        match name.as_str() {
            DATABASE => database = true,
            MANIFEST => {}
            other if other.starts_with(FILES) => {}
            _ => return Err(refuse("This file is not a kahku backup.")),
        }
    }
    let mut raw = String::new();
    archive
        .by_name(MANIFEST)
        .map_err(|_| refuse("This file is not a kahku backup: it has no manifest."))?
        .take(MAX_MANIFEST)
        .read_to_string(&mut raw)
        .map_err(|_| refuse("This backup's manifest cannot be read."))?;
    let manifest: Manifest =
        serde_json::from_str(&raw).map_err(|_| refuse("This backup's manifest cannot be read."))?;
    if manifest.format != FORMAT {
        return Err(refuse("This file is not a kahku backup."));
    }
    if manifest.format_version > FORMAT_VERSION {
        return Err(refuse(
            "This backup was made by a newer version of kahku. Update kahku to restore it.",
        ));
    }
    if manifest.format_version == 0 || !database {
        return Err(refuse("This backup has no library in it."));
    }
    Ok(manifest)
}

/// Unpacks `zip` into `staging`: the database as `library.db` and the library files under
/// `files/`. Returns how many files were unpacked.
fn unpack(zip: &Path, staging: &Path) -> AppResult<usize> {
    let mut archive = open_archive(zip)?;
    let mut budget = MAX_UNCOMPRESSED;
    let mut files = 0;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|_| refuse("This backup has an entry that cannot be read."))?;
        let name = entry.name().to_string();
        let dest = if name == DATABASE {
            staging.join(DATABASE)
        } else if let Some(rel) = name.strip_prefix(FILES) {
            let rel = Path::new(rel);
            if entry.is_dir() || rel.as_os_str().is_empty() || !is_library_path(rel) {
                continue;
            }
            if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
                return Err(refuse(
                    "This backup holds a file outside the library folder, so it was not opened.",
                ));
            }
            files += 1;
            staging.join("files").join(rel)
        } else {
            continue;
        };
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir).map_err(fail("could not unpack the backup"))?;
        }
        let mut out = File::create(&dest).map_err(fail("could not unpack the backup"))?;
        let written = io::copy(&mut (&mut entry).take(budget.saturating_add(1)), &mut out)
            .map_err(fail("could not unpack the backup"))?;
        if written > budget {
            return Err(refuse(
                "This backup is larger than 4 GB when unpacked, so it was not opened.",
            ));
        }
        budget -= written;
    }
    Ok(files)
}

/// Confirms the staged database is a SQLite file this build can open and migrate.
async fn check_database(path: &Path) -> AppResult<()> {
    let unreadable = || refuse("The library in this backup is not a database kahku can read.");
    let mut header = [0u8; 16];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut header))
        .map_err(|_| unreadable())?;
    if &header != b"SQLite format 3\0" {
        return Err(unreadable());
    }
    let pool = open_alone(path).await.map_err(|e| {
        AppError::Validation(format!("The library in this backup cannot be opened: {e}"))
    })?;
    let verdict: String = sqlx::query_scalar("PRAGMA quick_check")
        .fetch_one(&pool)
        .await?;
    pool.close().await;
    if verdict != "ok" {
        return Err(unreadable());
    }
    Ok(())
}

/// The library files of the data folder moved aside, and the staged ones moved in.
#[derive(Default)]
struct Swap {
    /// (where it was, where it is now) for each current entry moved aside.
    aside: Vec<(PathBuf, PathBuf)>,
    /// Where each staged entry now stands.
    placed: Vec<PathBuf>,
}

impl Swap {
    fn run(&mut self, data_dir: &Path, staged: &Path, old: &Path) -> io::Result<()> {
        fs::create_dir_all(old)?;
        let mut current = fs::read_dir(data_dir)?.collect::<io::Result<Vec<_>>>()?;
        current.sort_by_key(|e| e.file_name());
        for entry in current {
            if entry.file_type()?.is_symlink() || !is_library_path(Path::new(&entry.file_name())) {
                continue;
            }
            let moved = old.join(entry.file_name());
            fs::rename(entry.path(), &moved)?;
            self.aside.push((entry.path(), moved));
        }
        if staged.exists() {
            for entry in fs::read_dir(staged)? {
                let entry = entry?;
                let dest = data_dir.join(entry.file_name());
                fs::rename(entry.path(), &dest)?;
                self.placed.push(dest);
            }
        }
        Ok(())
    }

    /// Puts the current library files back where they were.
    fn undo(&self) -> io::Result<()> {
        for dest in self.placed.iter().rev() {
            if dest.is_dir() {
                fs::remove_dir_all(dest)?;
            } else {
                fs::remove_file(dest)?;
            }
        }
        for (home, moved) in self.aside.iter().rev() {
            fs::rename(moved, home)?;
        }
        Ok(())
    }
}

async fn copy_rows(conn: &mut SqliteConnection) -> AppResult<()> {
    sqlx::query("PRAGMA defer_foreign_keys = ON")
        .execute(&mut *conn)
        .await?;
    for table in LIBRARY_TABLES.iter().rev() {
        sqlx::query(&format!("DELETE FROM main.\"{table}\""))
            .execute(&mut *conn)
            .await?;
    }
    for table in LIBRARY_TABLES {
        let columns = |schema: &'static str| {
            sqlx::query("SELECT name FROM pragma_table_info(?1, ?2)")
                .bind(table)
                .bind(schema)
        };
        let live: Vec<String> = columns("main")
            .fetch_all(&mut *conn)
            .await?
            .iter()
            .map(|r| r.get("name"))
            .collect();
        let backup: Vec<String> = columns("backup")
            .fetch_all(&mut *conn)
            .await?
            .iter()
            .map(|r| r.get("name"))
            .collect();
        let shared = live
            .iter()
            .filter(|c| backup.contains(c))
            .map(|c| format!("\"{c}\""))
            .collect::<Vec<_>>()
            .join(", ");
        sqlx::query(&format!(
            "INSERT INTO main.\"{table}\" ({shared}) SELECT {shared} FROM backup.\"{table}\""
        ))
        .execute(&mut *conn)
        .await?;
    }
    let orphans = sqlx::query("PRAGMA main.foreign_key_check")
        .fetch_all(&mut *conn)
        .await?;
    if !orphans.is_empty() {
        return Err(refuse(
            "The library in this backup is inconsistent, so it was not restored.",
        ));
    }
    Ok(())
}

/// Replaces the library tables of the live database with the staged backup's, or changes
/// nothing.
async fn replace_tables(live: &SqlitePool, staged_db: &Path) -> AppResult<()> {
    let path = staged_db
        .to_str()
        .ok_or_else(|| refuse("The backup path is not valid text."))?;
    let mut conn = live.acquire().await?;
    sqlx::query("ATTACH DATABASE ?1 AS backup")
        .bind(path)
        .execute(&mut *conn)
        .await?;
    sqlx::query("BEGIN IMMEDIATE").execute(&mut *conn).await?;
    let mut outcome = copy_rows(&mut conn).await;
    if outcome.is_ok() {
        outcome = sqlx::query("COMMIT")
            .execute(&mut *conn)
            .await
            .map(|_| ())
            .map_err(AppError::from);
    }
    if outcome.is_err() {
        // Nothing to do when COMMIT already ended the transaction.
        let _ = sqlx::query("ROLLBACK").execute(&mut *conn).await;
    }
    if sqlx::query("DETACH DATABASE backup")
        .execute(&mut *conn)
        .await
        .is_err()
    {
        // A connection that still has the backup attached must not go back to the pool.
        let _ = conn.detach().close().await;
    }
    outcome
}

fn safety_path(data_dir: &Path) -> AppResult<PathBuf> {
    let dir = data_dir.join("backups");
    fs::create_dir_all(&dir).map_err(fail("could not create the backups folder"))?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let mut path = dir.join(format!("before-restore-{stamp}.zip"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("before-restore-{stamp}-{n}.zip"));
        n += 1;
    }
    Ok(path)
}

/// Replaces the library in `data_dir` with the one in the backup `zip`.
///
/// The backup is validated first and nothing changes if it is refused. The current
/// library is then saved to `backups/before-restore-<timestamp>.zip`, and the swap is
/// all or nothing (see the module notes). Open pools on the live database stay valid.
pub async fn restore(zip: &Path, data_dir: &Path) -> AppResult<Restored> {
    let manifest = inspect(zip)?;
    fs::create_dir_all(data_dir).map_err(fail("could not create the data folder"))?;
    // Removed with everything left in it when this function returns.
    let staging = tempfile::Builder::new()
        .prefix(".restore-")
        .tempdir_in(data_dir)
        .map_err(fail("could not create a staging folder"))?;
    let files = unpack(zip, staging.path())?;
    let staged_db = staging.path().join(DATABASE);
    check_database(&staged_db).await?;

    let live = db::init_pool_at(&data_dir.join(LIVE_DATABASE)).await?;
    let result = async {
        workspace::ensure_schema(&live).await?;
        let safety_backup = safety_path(data_dir)?;
        export(&live, data_dir, &safety_backup).await?;

        let mut swap = Swap::default();
        if let Err(e) = swap.run(
            data_dir,
            &staging.path().join("files"),
            &staging.path().join("old"),
        ) {
            let _ = swap.undo();
            return Err(AppError::Other(format!(
                "could not put the backup's files in place: {e}"
            )));
        }
        if let Err(e) = replace_tables(&live, &staged_db).await {
            swap.undo().map_err(fail(
                "the restore failed and the files could not be put back",
            ))?;
            return Err(e);
        }
        Ok(safety_backup)
    }
    .await;
    live.close().await;
    Ok(Restored {
        manifest,
        safety_backup: result?,
        files,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io::Write;

    use base64::engine::general_purpose::STANDARD as BASE64;
    use base64::Engine;

    use super::*;
    use crate::documents::{self, NewDocument};
    use crate::workspace::{Board, Knowledge, Link, MindMap, Scope, WritingStyle};
    use crate::ydoc;

    async fn open(dir: &Path) -> SqlitePool {
        let pool = db::init_pool_at(&dir.join(LIVE_DATABASE))
            .await
            .expect("pool");
        workspace::ensure_schema(&pool).await.expect("schema");
        pool
    }

    fn write(dir: &Path, rel: &str, body: &str) {
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(path, body).expect("write");
    }

    /// A library with one of everything, plus files that must and must not travel.
    async fn seed(pool: &SqlitePool, dir: &Path, title: &str) -> String {
        let doc = documents::create(
            pool,
            NewDocument {
                title: title.into(),
                ..Default::default()
            },
        )
        .await
        .expect("document");
        for update in [[1u8, 2, 3], [4, 5, 6]] {
            ydoc::append_update(pool, &doc.id, &BASE64.encode(update), "client")
                .await
                .expect("update");
        }
        let gone = documents::create(
            pool,
            NewDocument {
                title: format!("{title} (trashed)"),
                ..Default::default()
            },
        )
        .await
        .expect("document");
        documents::soft_delete(pool, &gone.id).await.expect("trash");
        workspace::save_tag(pool, "essays", Some("#ff8800"))
            .await
            .expect("tag");
        workspace::save_link(
            pool,
            Link {
                url: "https://example.org/a".into(),
                title: "A".into(),
                tags: vec!["essays".into()],
                ..Default::default()
            },
        )
        .await
        .expect("link");
        workspace::save_knowledge(
            pool,
            Knowledge {
                kind: "note".into(),
                title: "Fact".into(),
                body: "Water is wet".into(),
                global: true,
                ..Default::default()
            },
        )
        .await
        .expect("knowledge");
        let mut board = Board::starter();
        board.add_card(0, "Card one", "note");
        workspace::save_board(pool, &doc.id, &board)
            .await
            .expect("board");
        workspace::save_map(pool, MindMap::starter("Map one", Some(doc.id.clone())))
            .await
            .expect("map");
        workspace::save_style(
            pool,
            WritingStyle {
                name: "Plain".into(),
                profile: serde_json::json!({"voice": "plain"}),
                ..Default::default()
            },
        )
        .await
        .expect("style");
        sqlx::query("INSERT INTO settings (key, value) VALUES ('density', 'compact')")
            .execute(pool)
            .await
            .expect("setting");
        sqlx::query("INSERT INTO custom_themes (theme_id, name, tokens_json, mode) VALUES ('mine', 'Mine', '{}', 'dark')")
            .execute(pool)
            .await
            .expect("theme");
        sqlx::query(
            "INSERT INTO account (id, email, name) VALUES ('a1', 'someone@example.org', 'Someone')",
        )
        .execute(pool)
        .await
        .expect("account");
        write(dir, "versions/d1.json", &format!("[\"{title}\"]"));
        write(dir, "comments/d1.json", "[]");
        write(dir, "window-state.json", "{}");
        write(dir, "layout.json", "{}");
        write(dir, "logs/app.log", "log");
        write(dir, "debug.log", "log");
        write(dir, "versions/d1.lock", "lock");
        write(dir, "auth-token.txt", "secret");
        write(dir, "native-updates/state.json", "{}");
        write(dir, "database/quill.db", "usage");
        doc.id
    }

    /// Everything the library holds, in a form two libraries can be compared by.
    async fn snapshot(pool: &SqlitePool, dir: &Path) -> serde_json::Value {
        let docs = documents::list(pool, true).await.expect("documents");
        let mut updates = BTreeMap::new();
        for doc in &docs {
            let rows: Vec<Vec<u8>> = sqlx::query_scalar(
                "SELECT update_blob FROM ydoc_updates WHERE document_id = ?1 ORDER BY update_id",
            )
            .bind(&doc.id)
            .fetch_all(pool)
            .await
            .expect("updates");
            updates.insert(doc.id.clone(), rows);
        }
        let board = workspace::get_board(pool, &docs[0].id)
            .await
            .expect("board");
        let tags: Vec<(String, Option<String>)> = workspace::list_tags(pool)
            .await
            .expect("tags")
            .into_iter()
            .map(|t| (t.name, t.color))
            .collect();
        let themes: Vec<String> =
            sqlx::query_scalar("SELECT theme_id FROM custom_themes ORDER BY theme_id")
                .fetch_all(pool)
                .await
                .expect("themes");
        let density: Option<String> =
            sqlx::query_scalar("SELECT value FROM settings WHERE key = 'density'")
                .fetch_optional(pool)
                .await
                .expect("settings");
        let mut files = BTreeMap::new();
        for (path, name) in library_files(dir).expect("files") {
            files.insert(name, fs::read_to_string(path).expect("read"));
        }
        serde_json::json!({
            "documents": docs,
            "updates": updates,
            "tags": tags,
            "links": workspace::list_links(pool, None, "").await.expect("links"),
            "knowledge": workspace::list_knowledge(pool, Scope::All, "").await.expect("knowledge"),
            "board": serde_json::to_value(&board).expect("board json"),
            "maps": workspace::list_maps(pool, None).await.expect("maps"),
            "styles": workspace::list_styles(pool).await.expect("styles"),
            "themes": themes,
            "density": density,
            "files": files,
        })
    }

    /// A zip with the given entries, for the refused cases.
    fn zip_of(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = ZipWriter::new(File::create(path).expect("zip file"));
        for (name, body) in entries {
            zip.start_file(*name, SimpleFileOptions::default())
                .expect("entry");
            zip.write_all(body).expect("body");
        }
        zip.finish().expect("finish");
    }

    fn manifest_json(format: &str, version: u32) -> Vec<u8> {
        serde_json::to_vec(&Manifest {
            format: format.into(),
            format_version: version,
            app_version: "0".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            counts: Counts::default(),
        })
        .expect("manifest")
    }

    fn entries_of(zip: &Path) -> Vec<(String, Vec<u8>)> {
        let mut archive = ZipArchive::new(File::open(zip).expect("open")).expect("archive");
        (0..archive.len())
            .map(|i| {
                let mut entry = archive.by_index(i).expect("entry");
                let mut body = Vec::new();
                entry.read_to_end(&mut body).expect("read");
                (entry.name().to_string(), body)
            })
            .collect()
    }

    fn rewrite(src: &Path, dst: &Path, change: impl Fn(&str, Vec<u8>) -> Vec<u8>) {
        let entries = entries_of(src);
        let borrowed: Vec<(&str, Vec<u8>)> = entries
            .iter()
            .map(|(n, b)| (n.as_str(), change(n, b.clone())))
            .collect();
        let refs: Vec<(&str, &[u8])> = borrowed.iter().map(|(n, b)| (*n, b.as_slice())).collect();
        zip_of(dst, &refs);
    }

    #[tokio::test]
    async fn a_backup_restores_into_an_empty_folder() {
        let source = tempfile::tempdir().expect("source");
        let pool = open(source.path()).await;
        seed(&pool, source.path(), "First").await;
        let before = snapshot(&pool, source.path()).await;
        let out = source.path().join("out").join("lib.zip");
        let manifest = export(&pool, source.path(), &out).await.expect("export");
        pool.close().await;

        assert_eq!(manifest.format, FORMAT);
        assert_eq!(manifest.format_version, FORMAT_VERSION);
        assert_eq!(manifest.app_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(
            manifest.counts,
            Counts {
                documents: 1,
                tags: 1,
                links: 1,
                knowledge: 1,
                maps: 1
            }
        );
        assert_eq!(inspect(&out).expect("inspect"), manifest);

        let names: Vec<String> = entries_of(&out).into_iter().map(|(n, _)| n).collect();
        let mut expected = vec![
            "manifest.json",
            "library.db",
            "files/comments/d1.json",
            "files/versions/d1.json",
        ];
        let mut got: Vec<&str> = names.iter().map(String::as_str).collect();
        expected.sort_unstable();
        got.sort_unstable();
        assert_eq!(got, expected, "only the library travels");

        let snapshot_dir = tempfile::tempdir().expect("snapshot dir");
        let db_bytes = entries_of(&out)
            .into_iter()
            .find(|(n, _)| n == DATABASE)
            .expect("database")
            .1;
        fs::write(snapshot_dir.path().join(DATABASE), db_bytes).expect("db");
        let inside = db::init_pool_at(&snapshot_dir.path().join(DATABASE))
            .await
            .expect("snapshot pool");
        assert_eq!(
            count(&inside, "SELECT COUNT(*) FROM account")
                .await
                .expect("count"),
            0,
            "no account detail"
        );
        inside.close().await;

        let target = tempfile::tempdir().expect("target");
        let restored = restore(&out, target.path()).await.expect("restore");
        assert_eq!(restored.manifest, manifest);
        assert_eq!(restored.files, 2);
        assert!(restored
            .safety_backup
            .starts_with(target.path().join("backups")));
        let pool = open(target.path()).await;
        let after = snapshot(&pool, target.path()).await;
        pool.close().await;
        assert_eq!(after, before);
        assert_eq!(
            after["updates"]
                .as_object()
                .expect("updates")
                .values()
                .filter(|u| u.as_array().is_some_and(|a| a.len() == 2))
                .count(),
            1
        );
        assert_eq!(after["tags"], serde_json::json!([["essays", "#ff8800"]]));
        for left_out in [
            "window-state.json",
            "layout.json",
            "debug.log",
            "auth-token.txt",
        ] {
            assert!(
                !target.path().join(left_out).exists(),
                "{left_out} stays out of a backup"
            );
        }
    }

    #[tokio::test]
    async fn a_refused_backup_changes_nothing() {
        let source = tempfile::tempdir().expect("source");
        let pool = open(source.path()).await;
        seed(&pool, source.path(), "First").await;
        let good = source.path().join("good.zip");
        export(&pool, source.path(), &good).await.expect("export");
        pool.close().await;

        let live = tempfile::tempdir().expect("live");
        let pool = open(live.path()).await;
        seed(&pool, live.path(), "Kept").await;
        let before = snapshot(&pool, live.path()).await;

        let zips = tempfile::tempdir().expect("zips");
        let manifest = manifest_json(FORMAT, FORMAT_VERSION);
        let database = entries_of(&good)
            .into_iter()
            .find(|(n, _)| n == DATABASE)
            .expect("database")
            .1;
        let escaping = zips.path().join("escaping.zip");
        zip_of(
            &escaping,
            &[
                (MANIFEST, &manifest),
                (DATABASE, &database),
                ("files/../../evil.txt", b"x"),
            ],
        );
        let absolute = zips.path().join("absolute.zip");
        zip_of(
            &absolute,
            &[
                (MANIFEST, &manifest),
                (DATABASE, &database),
                ("/etc/evil", b"x"),
            ],
        );
        let no_manifest = zips.path().join("no-manifest.zip");
        zip_of(&no_manifest, &[(DATABASE, &database)]);
        let wrong_format = zips.path().join("wrong-format.zip");
        zip_of(
            &wrong_format,
            &[
                (MANIFEST, &manifest_json("something-else", 1)),
                (DATABASE, &database),
            ],
        );
        let newer = zips.path().join("newer.zip");
        zip_of(
            &newer,
            &[
                (MANIFEST, &manifest_json(FORMAT, FORMAT_VERSION + 1)),
                (DATABASE, &database),
            ],
        );
        let no_database = zips.path().join("no-database.zip");
        zip_of(&no_database, &[(MANIFEST, &manifest)]);
        let not_a_database = zips.path().join("not-a-database.zip");
        zip_of(
            &not_a_database,
            &[
                (MANIFEST, &manifest),
                (DATABASE, b"this is not sqlite at all"),
            ],
        );
        let not_a_zip = zips.path().join("not-a-zip.zip");
        fs::write(&not_a_zip, "plain text").expect("text");

        for (name, path, inspect_refuses) in [
            ("escaping entry", &escaping, true),
            ("absolute entry", &absolute, true),
            ("missing manifest", &no_manifest, true),
            ("wrong format", &wrong_format, true),
            ("newer version", &newer, true),
            ("no library", &no_database, true),
            ("not a database", &not_a_database, false),
            ("not a zip", &not_a_zip, true),
        ] {
            assert_eq!(inspect(path).is_err(), inspect_refuses, "inspect: {name}");
            let err = restore(path, live.path()).await.expect_err(name);
            assert!(matches!(err, AppError::Validation(_)), "{name}: {err}");
            assert!(
                !live.path().join("backups").exists(),
                "{name} left a backup behind"
            );
            assert!(!live.path().join("evil.txt").exists());
            let entries: Vec<String> = fs::read_dir(live.path())
                .expect("dir")
                .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with(".restore-"))
                .collect();
            assert!(
                entries.is_empty(),
                "{name} left staging behind: {entries:?}"
            );
            assert_eq!(
                snapshot(&pool, live.path()).await,
                before,
                "{name} changed the library"
            );
        }
        pool.close().await;
    }

    #[tokio::test]
    async fn a_restore_saves_what_was_there_and_replaces_it() {
        let source = tempfile::tempdir().expect("source");
        let pool = open(source.path()).await;
        seed(&pool, source.path(), "From the backup").await;
        let zip = source.path().join("lib.zip");
        export(&pool, source.path(), &zip).await.expect("export");
        let wanted = snapshot(&pool, source.path()).await;
        pool.close().await;

        let live = tempfile::tempdir().expect("live");
        let pool = open(live.path()).await;
        seed(&pool, live.path(), "Replaced").await;
        write(live.path(), "chats/only-here.json", "{}");
        let kept_apart = pool.clone();

        let restored = restore(&zip, live.path()).await.expect("restore");
        // The pool the app already had sees the restored library.
        assert_eq!(snapshot(&kept_apart, live.path()).await, wanted);
        assert!(
            !live.path().join("chats").exists(),
            "files that were not in the backup are gone"
        );
        assert!(
            live.path().join("window-state.json").exists(),
            "device files are not touched"
        );
        assert!(live.path().join("native-updates/state.json").exists());

        let safety = inspect(&restored.safety_backup).expect("the safety backup is a backup");
        assert_eq!(safety.counts.documents, 1);
        let names: Vec<String> = entries_of(&restored.safety_backup)
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert!(
            names.iter().any(|n| n == "files/chats/only-here.json"),
            "{names:?}"
        );
        let old = entries_of(&restored.safety_backup)
            .into_iter()
            .find(|(n, _)| n == "files/versions/d1.json")
            .expect("old versions file");
        assert_eq!(String::from_utf8(old.1).expect("text"), "[\"Replaced\"]");
        kept_apart.close().await;
    }

    #[tokio::test]
    async fn a_restore_that_fails_late_puts_the_current_library_back() {
        let source = tempfile::tempdir().expect("source");
        let pool = open(source.path()).await;
        seed(&pool, source.path(), "From the backup").await;
        let zip = source.path().join("lib.zip");
        export(&pool, source.path(), &zip).await.expect("export");
        pool.close().await;

        // A library whose update log points at a document that is not there.
        let tampered = source.path().join("tampered.zip");
        let scratch = tempfile::tempdir().expect("scratch");
        let database = entries_of(&zip)
            .into_iter()
            .find(|(n, _)| n == DATABASE)
            .expect("database")
            .1;
        let path = scratch.path().join(DATABASE);
        fs::write(&path, database).expect("db");
        let mut conn = SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(&path))
            .await
            .expect("connect");
        sqlx::query("PRAGMA foreign_keys = OFF")
            .execute(&mut conn)
            .await
            .expect("pragma");
        sqlx::query("INSERT INTO ydoc_updates (update_id, document_id, update_blob, client_id) VALUES ('x', 'missing', x'01', 'c')")
            .execute(&mut conn)
            .await
            .expect("orphan");
        conn.close().await.expect("close");
        let tampered_db = fs::read(&path).expect("read db");
        rewrite(&zip, &tampered, |name, body| {
            if name == DATABASE {
                tampered_db.clone()
            } else {
                body
            }
        });

        let live = tempfile::tempdir().expect("live");
        let pool = open(live.path()).await;
        seed(&pool, live.path(), "Kept").await;
        let before = snapshot(&pool, live.path()).await;
        let err = restore(&tampered, live.path())
            .await
            .expect_err("the orphan is refused");
        assert!(matches!(err, AppError::Validation(_)), "{err}");
        assert_eq!(
            snapshot(&pool, live.path()).await,
            before,
            "database and files are as they were"
        );
        let leftovers: Vec<String> = fs::read_dir(live.path())
            .expect("dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".restore-"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        pool.close().await;
    }
}
