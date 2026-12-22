//! Automatic updates through `rune-update`: a signed manifest on GitHub Releases, staged in
//! the background and applied on restart (an AppImage on Linux, the `.app` on macOS, the
//! install folder on Windows).
//!
//! A build updates only when CI compiled in a feed and the key its manifests are signed
//! with (`QUILL_UPDATE_FEED`, `QUILL_UPDATE_PUBLIC_KEY`); a local build, a fork's build
//! without them, and the tests never reach the network.

use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine as _;
use rune::{Tx, Waker};
use rune_update::config::UpdaterConfig;
use rune_update::engine::UpdateEngine;
use rune_update::feed::StaticJsonFeed;
use rune_update::hooks::DefaultHooks;
use rune_update::machine::View;
use rune_update::model::BuildChannel;
use rune_update::platform::Platform;
use rune_update::service::{Answer, QuitDecision, QuitRequester, Ticket, UpdaterService};
use rune_update::store::{FileUpdateStore, UpdateStore};
use rune_update::transport::UreqTransport;
use rune_update::trust::{SignatureMode, TrustPolicy};

use crate::app::App;

/// The manifest's identity; `quill-release manifest` writes the same.
pub const APP: &str = "quill-native";
pub const ARTIFACT: &str = "desktop";
pub const CHANNEL: &str = "stable";

const FEED: Option<&str> = option_env!("QUILL_UPDATE_FEED");
const PUBLIC_KEY: Option<&str> = option_env!("QUILL_UPDATE_PUBLIC_KEY");

#[derive(Default)]
pub struct Updates {
    service: Option<UpdaterService>,
    pending: Vec<Ticket>,
}

/// The command-line steps the updater runs this binary for, before anything else opens:
/// `--apply-update` swaps a staged release in, and `--version` is how a staged AppImage
/// proves it starts and is the version the manifest promised (`<slug> <version> (<channel>)`).
pub fn handle_cli(args: &[String]) {
    if args.get(1).map(String::as_str) == Some("--version") {
        println!("{APP} {} ({})", env!("CARGO_PKG_VERSION"), BuildChannel::Stable.as_str());
        std::process::exit(0);
    }
    let dir = state_dir(args);
    rune_update::apply::run_if_asked(move || dir);
}

/// Where the updater keeps its state, beside the library and apart from the Tauri app's.
fn state_dir(args: &[String]) -> Option<PathBuf> {
    crate::backend::data_dir(args).ok().map(|d| d.join("native-updates"))
}

fn public_key() -> Option<[u8; 32]> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(PUBLIC_KEY?.trim()).ok()?;
    bytes.try_into().ok()
}

/// Starts the updater when this build has a feed and a key: it checks shortly after launch
/// and then on Rune's schedule, and downloads what it finds in the background.
pub fn start(app: &mut App, waker: Waker) {
    let (Some(feed), Some(key), Some(dir)) = (FEED, public_key(), app.data_dir.clone()) else { return };
    if !app.automatic || !allowed_here() {
        return;
    }
    let mut config = UpdaterConfig::new("kahku", env!("CARGO_PKG_VERSION"));
    config.build_channel = BuildChannel::Stable;
    config.app_slug = APP.to_string();
    config.bundle_id = "app.quill.native".to_string();
    config.auto_check = true;
    config.updates_dir = Some(dir.join("native-updates"));
    config.trust = TrustPolicy {
        ed25519_public_keys: vec![key],
        signature_mode: SignatureMode::Required,
        enforce_monotonic_sequence: true,
        ..TrustPolicy::default()
    };
    let store: Arc<dyn UpdateStore> = Arc::new(FileUpdateStore::new(dir.join("native-updates").join("state.json")));
    let engine = Arc::new(UpdateEngine::new(
        config.clone(),
        Arc::new(StaticJsonFeed::new(feed).with_expected_identity(APP, ARTIFACT, CHANNEL)),
        Arc::new(UreqTransport::new()),
        store.clone(),
    ));
    let platform_config = config.clone();
    // The user asked for the restart (Restart to update), and the document was saved when
    // they did, so the quit is approved at once.
    let approve: QuitRequester = Arc::new(|_, reply| reply(QuitDecision::Approved));
    app.updates.service = Some(UpdaterService::start(
        &config,
        Box::new(move || platform(platform_config, engine)),
        Some(store),
        None,
        Some(approve),
        Some(waker),
    ));
}

/// Rune's rule for when a self-updater may run: never headless (snapshots, scripted runs),
/// and under a scratch `RUNE_DIRS_ROOT` only with `RUNE_UPDATE_ALLOW_HARNESS=1`.
fn allowed_here() -> bool {
    use rune_update::policy::{StartInputs, decide, opt_in_active};
    let allow = std::env::var("RUNE_UPDATE_ALLOW_HARNESS").ok();
    decide(StartInputs {
        headless: rune::is_headless(),
        rooted: std::env::var_os("RUNE_DIRS_ROOT").is_some(),
        harness_writes: std::env::args().any(|a| a == "--harness-writes"),
        opt_in: opt_in_active(cfg!(debug_assertions), false, None, None, allow.as_deref()),
    })
    .allowed()
}

/// This install's updater, or `None` where it cannot update itself (a `.deb`, an
/// AppImage on a read-only mount, a build run from its target folder).
fn platform(config: UpdaterConfig, engine: Arc<UpdateEngine>) -> Option<Arc<dyn Platform>> {
    let exe = std::env::current_exe().ok()?;
    #[cfg(target_os = "linux")]
    {
        let linux = rune_update::linux::LinuxUpdateConfig::from_updater(&config);
        rune_update::linux::Linux::with_engine(&exe, linux, engine, Arc::new(DefaultHooks))
            .map(|p| Arc::new(p) as Arc<dyn Platform>)
    }
    #[cfg(target_os = "macos")]
    {
        let mac = rune_update::macos::MacUpdateConfig::default();
        rune_update::macos::MacPlatform::with_engine(&exe, config, mac, engine, Arc::new(DefaultHooks))
            .map(|p| Arc::new(p) as Arc<dyn Platform>)
    }
    #[cfg(windows)]
    {
        let _ = config;
        let options = rune_update::windows::WindowsOptions::default();
        rune_update::windows::WindowsPlatform::with_engine(&exe, engine, None, options).map(|p| p as Arc<dyn Platform>)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (exe, config, engine);
        None
    }
}

/// Carries the updater's answers into the app: a failed install becomes a toast, and a
/// staged update that is ready to swap in quits and relaunches the app.
pub fn poll(app: &mut App, tx: &mut Tx) -> bool {
    let Some(service) = app.updates.service.as_mut() else { return false };
    let mut changed = service.poll();
    let mut failed = None;
    app.updates.pending.retain(|&t| match service.take_answer(t) {
        Some(Answer::Installed(Err(e))) => {
            failed = Some(e);
            false
        }
        Some(_) => false,
        None => true,
    });
    if service.take_handoff_quit() {
        if service.relaunches() {
            tx.relaunch();
        } else {
            tx.quit();
        }
        changed = true;
    }
    if let Some(e) = failed {
        app.toast(format!("Could not install the update: {e}"), true);
        changed = true;
    }
    changed
}

pub fn check(app: &mut App) {
    if let Some(service) = app.updates.service.as_mut() {
        let ticket = service.check();
        app.updates.pending.push(ticket);
    }
}

/// Restart to update: the open document is saved first, then the staged release is
/// swapped in and the app relaunches.
pub fn restart(app: &mut App) {
    crate::editor::flush(app);
    if let Some(service) = app.updates.service.as_mut() {
        let ticket = service.install();
        app.updates.pending.push(ticket);
    }
}

/// What Settings shows: a line of status and the action it offers, if any.
pub enum Status {
    Off,
    Line(String),
    CanCheck(String),
    Ready(String),
}

pub fn status(app: &App) -> Status {
    let Some(service) = app.updates.service.as_ref() else { return Status::Off };
    let snap = service.snapshot();
    let current = &snap.version;
    match &snap.state {
        View::Starting => Status::Line("Checking this installation…".into()),
        View::Disabled => Status::Line(format!(
            "kahku {current}. This installation cannot update itself. Download new versions from the releases page."
        )),
        View::Idle => Status::CanCheck(format!("kahku {current}.")),
        View::UpToDate => Status::CanCheck(format!("kahku {current} is up to date.")),
        View::Checking => Status::Line("Checking for updates…".into()),
        View::Downloading(v) => Status::Line(match snap.progress {
            Some(p) if p.total > 0 => format!("Downloading {v}… {}%", p.downloaded * 100 / p.total),
            _ => format!("Downloading {v}…"),
        }),
        View::Ready(v) => Status::Ready(format!("kahku {v} is ready. Restart to finish updating.")),
        View::Installing(v) => Status::Line(format!("Installing {v}…")),
        View::Installed(v) => Status::CanCheck(format!("Updated to kahku {v}.")),
        View::DownloadRequired(v) => {
            Status::CanCheck(format!("kahku {v} is available. Download it from the releases page."))
        }
        View::Error(e) => Status::CanCheck(format!("Could not check for updates: {e}")),
    }
}
