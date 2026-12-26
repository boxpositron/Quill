//! Everything that touches SQLite, the keyring or the network runs here, on
//! one worker thread with its own Tokio runtime, never on the UI thread. A job
//! returns a closure that applies its result to the app state; the waker asks
//! the window to run `poll`, which applies the finished ones in order.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

use quill_core::db;
use quill_core::sidecar::{self, Supervisor};
use rune::Waker;
use sqlx::SqlitePool;

use crate::app::App;

pub type Apply = Box<dyn FnOnce(&mut App) + Send>;
type Job = Box<dyn FnOnce(&Ctx) -> Apply + Send>;

pub struct Ctx {
    pub pool: SqlitePool,
    pub rt: tokio::runtime::Runtime,
    pub outbox: Outbox,
    /// The pipeline sidecar this app starts when a call needs it, as the Tauri app
    /// does; `None` in tests, which talk to mock sidecars and must never launch one.
    sidecar: Option<std::sync::Arc<Supervisor>>,
    data_dir: PathBuf,
    /// What turns embed with: the bundled MiniLM, as the sidecar's fastembed does.
    pub embed: &'static dyn quill_core::embed::Embed,
}

/// Where work that outlives a job (a streaming assistant turn on the runtime)
/// posts its results; the same queue and waker the worker uses.
#[derive(Clone, Default)]
pub struct Outbox {
    done: Arc<Mutex<Vec<Apply>>>,
    waker: Arc<Mutex<Option<Waker>>>,
}

impl Outbox {
    pub fn post(&self, apply: Apply) {
        if let Ok(mut queue) = self.done.lock() {
            queue.push(apply);
        }
        if let Some(w) = self.waker.lock().ok().and_then(|w| w.clone()) {
            w();
        }
    }
}

/// What a test's turns embed with: fixed vectors, since no model is installed where the tests run.
#[cfg(test)]
pub(crate) static TEST_EMBED: std::sync::OnceLock<&'static dyn quill_core::embed::Embed> = std::sync::OnceLock::new();

/// What turns embed with: the bundled MiniLM.
fn embedder() -> &'static dyn quill_core::embed::Embed {
    #[cfg(test)]
    if let Some(embed) = TEST_EMBED.get() {
        return *embed;
    }
    crate::embed::local()
}

impl Ctx {
    pub fn open(data_dir: &Path, sidecar: bool) -> Result<Ctx, String> {
        std::fs::create_dir_all(data_dir).map_err(|e| format!("could not create {}: {e}", data_dir.display()))?;
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| format!("could not start the background runtime: {e}"))?;
        let pool = rt.block_on(db::init_pool_at(&data_dir.join("quill.db"))).map_err(|e| e.to_string())?;
        rt.block_on(quill_core::workspace::ensure_schema(&pool)).map_err(|e| e.to_string())?;
        if sidecar {
            // The search server research uses, started off the UI thread as the Tauri
            // app starts it: the bundled binary, else Docker, else research's scrapers.
            let dir = data_dir.to_path_buf();
            rt.spawn(async move {
                if let Err(reason) = quill_core::search::ensure(&dir).await {
                    eprintln!("quill-native: local search was not started ({reason}); research keeps its scrapers");
                }
            });
        }
        let sidecar = sidecar.then(|| std::sync::Arc::new(Supervisor::default()));
        Ok(Ctx { pool, rt, outbox: Outbox::default(), sidecar, data_dir: data_dir.to_path_buf(), embed: embedder() })
    }

    /// Starts the sidecar unless something already answers, as the Tauri app's
    /// `ensure_started` does before each call that needs it. A call goes ahead either
    /// way, to its own fallback or error; only a voice note reports the reason.
    /// `pipeline_status`: what this app's sidecar is doing now; stopped when it started none.
    pub fn sidecar_status(&self) -> sidecar::PipelineStatus {
        match &self.sidecar {
            Some(supervisor) => self.block(sidecar::status(supervisor)),
            None => sidecar::stopped(),
        }
    }

    /// `pipeline_start`: configures a packaged run, then starts the sidecar (or keeps the
    /// live child) and waits for it to answer.
    pub fn restart_sidecar(&self) -> Result<(), String> {
        let Some(supervisor) = &self.sidecar else { return Err("the pipeline is not managed by this window".into()) };
        sidecar::configure_bundled(&self.data_dir).map_err(|e| e.to_string())?;
        self.block(supervisor.start(&quill_core::chat::base_url()))
    }

    pub fn ensure_sidecar(&self) -> Result<(), String> {
        match &self.sidecar {
            Some(supervisor) => self.block(sidecar::ensure_started(supervisor, &self.data_dir)),
            None => Ok(()),
        }
    }

    pub fn block<F: std::future::Future>(&self, f: F) -> F::Output {
        self.rt.block_on(f)
    }
}

pub struct Backend {
    jobs: Sender<Job>,
    outbox: Outbox,
}

impl Backend {
    pub fn start(mut ctx: Ctx) -> Backend {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let outbox = Outbox::default();
        ctx.outbox = outbox.clone();
        let spawned = std::thread::Builder::new().name("quill-backend".into()).spawn(move || {
            for job in inbox {
                let apply = job(&ctx);
                ctx.outbox.post(apply);
            }
        });
        if let Err(e) = spawned {
            eprintln!("quill-native: could not start the backend thread: {e}");
        }
        Backend { jobs, outbox }
    }

    pub fn set_waker(&self, waker: Waker) {
        if let Ok(mut slot) = self.outbox.waker.lock() {
            *slot = Some(waker);
        }
    }

    pub fn run(&self, job: impl FnOnce(&Ctx) -> Apply + Send + 'static) {
        if self.jobs.send(Box::new(job)).is_err() {
            eprintln!("quill-native: the backend thread has stopped; a request was dropped");
        }
    }

    /// Work that needs no database or sidecar and would hold up the queue (drawing
    /// textures), on a thread of its own; its result is applied like a job's.
    pub fn spawn(&self, name: &str, work: impl FnOnce() -> Apply + Send + 'static) {
        let outbox = self.outbox.clone();
        if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(move || outbox.post(work())) {
            eprintln!("quill-native: could not start {name}: {e}");
        }
    }

    /// Stops the sidecar and the search server this app started, as the Tauri app does
    /// on exit: waits for the worker to kill and reap them, for at most a few seconds.
    pub fn stop_sidecar(&self) {
        let (done, stopped) = mpsc::channel();
        self.run(move |ctx| {
            if let Some(supervisor) = &ctx.sidecar {
                ctx.block(supervisor.shutdown());
                quill_core::search::stop();
            }
            let _ = done.send(());
            Box::new(|_: &mut App| {})
        });
        let _ = stopped.recv_timeout(std::time::Duration::from_secs(5));
    }

    pub fn finished(&self) -> Vec<Apply> {
        self.outbox.done.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
    }
}

/// `QUILL_DATA_DIR` or `--data-dir` picks the folder holding `quill.db`;
/// otherwise the Tauri app's own folder, so both apps share one library.
pub fn data_dir(args: &[String]) -> Result<PathBuf, String> {
    let flag = args.iter().position(|a| a == "--data-dir").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    if let Some(dir) = flag.or_else(|| std::env::var_os("QUILL_DATA_DIR").map(PathBuf::from)) {
        return Ok(dir);
    }
    db::database_path()
        .map_err(|e| e.to_string())?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "no data directory".into())
}
