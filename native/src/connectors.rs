//! Settings, Connectors: the Library and research cards of `ConnectorsPanel` in
//! SettingsPage.jsx over the shared `quill_core` connectors, so the native and
//! Tauri apps read and write the same keyring entries and metadata rows. Tokens
//! and keys never come back from the core; only public status does.

use std::future::Future;

use quill_core::connectors_dropbox::{self as dropbox, DropboxStatus};
use quill_core::connectors_orcid::{self as orcid, ConnectorStatus};
use quill_core::connectors_zotero::{self as zotero, ZoteroStatus};
use quill_core::error::AppResult;
use rune::{El, TextEdit, Tx, col, row, text};
use rune_kit::{Kit, TextInput};
use sqlx::SqlitePool;

use crate::app::App;
use crate::backend::Outbox;
use crate::theme::Theme;
use crate::ui::{self, Pressable};

/// `LIBRARY_CONNECTOR_COUNT`: Google Drive, Dropbox, Zotero and ORCID.
const AVAILABLE: usize = 4;

#[derive(Clone, Debug)]
pub struct Card<S> {
    pub status: Option<S>,
    /// "waiting" (a sign-in, test or disconnect) or "connecting" (checking a Zotero key).
    pub busy: Option<&'static str>,
    pub error: Option<String>,
    /// A test's outcome and message.
    pub result: Option<(bool, String)>,
}

impl<S> Default for Card<S> {
    fn default() -> Self {
        Card { status: None, busy: None, error: None, result: None }
    }
}

impl<S> Card<S> {
    fn start(&mut self, busy: &'static str) {
        self.busy = Some(busy);
        self.error = None;
        self.result = None;
    }
}

#[derive(Default)]
pub struct Connectors {
    pub dropbox: Card<DropboxStatus>,
    pub orcid: Card<ConnectorStatus>,
    pub zotero: Card<ZoteroStatus>,
    pub zotero_key: TextEdit,
    pub zotero_user: TextEdit,
    pub zotero_group: bool,
    pub zotero_group_id: TextEdit,
    /// The OpenRouter card's Test connection in progress, its outcome, and the
    /// disconnect question it is asking (the web's `window.confirm`).
    pub openrouter_testing: bool,
    pub openrouter_result: Option<(bool, String)>,
    pub openrouter_confirm: bool,
    /// The service being connected in the guided modal, and its step.
    pub flow: Option<(Which, usize)>,
}

/// The saved provider with an OpenRouter endpoint and whether its key is stored.
fn openrouter(app: &App) -> Option<(&quill_core::providers::Provider, bool)> {
    app.settings
        .providers
        .iter()
        .find(|(p, _)| p.base_url.to_lowercase().contains("openrouter.ai"))
        .map(|(p, k)| (p, *k))
}

/// The saved provider with Puter's endpoint and whether its token is stored.
fn puter(app: &App) -> Option<(&quill_core::providers::Provider, bool)> {
    app.settings
        .providers
        .iter()
        .find(|(p, _)| p.base_url.contains("api.puter.com/puterai/openai/v1"))
        .map(|(p, k)| (p, *k))
}

/// The web's `test` on the OpenRouter card: a stored key, then the model list read with it.
fn test_openrouter(app: &mut App) {
    let Some(id) = openrouter(app).map(|(p, _)| p.id.clone()) else { return };
    app.connectors.openrouter_testing = true;
    app.connectors.openrouter_result = None;
    spawn(
        app,
        move |pool, _| async move {
            let stored = quill_core::secrets::status(&pool, &id).await.map_err(|e| e.to_string())?;
            if !stored.has_credential {
                return Ok((false, t!("connectors.no_key_is_stored_connect").to_string()));
            }
            let models = quill_core::model_catalog::list(&pool, &id).await.map_err(|e| e.to_string())?;
            Ok::<_, String>((true, tp!("connectors.ok_models", models.len())))
        },
        |app: &mut App, got| {
            app.connectors.openrouter_testing = false;
            app.connectors.openrouter_result = Some(got.unwrap_or_else(|e| (false, e)));
        },
    );
}

fn disconnect_openrouter(app: &mut App) {
    app.connectors.openrouter_confirm = false;
    app.connectors.openrouter_result = None;
    spawn(
        app,
        |pool, _| async move { quill_core::openrouter::disconnect(&pool).await.map_err(|e| e.to_string()) },
        |app: &mut App, got| {
            if let Err(e) = got {
                app.toast(t!("connectors.openrouter_disconnect_failed", error = e), true);
            }
            crate::settings::reload(app);
        },
    );
}

/// `setupPuter`: the saved Puter provider made active, else the row the web creates; then Assistant.
fn setup_puter(app: &mut App) {
    app.settings.tab = crate::settings::Tab::Assistant;
    match puter(app).map(|(p, _)| p.id.clone()) {
        Some(id) => crate::settings::activate(app, id),
        None => crate::provider_setup::start(app, "puter"),
    }
}

fn openrouter_card(app: &App) -> El {
    let t = &app.theme;
    let c = &app.connectors;
    let connected = openrouter(app).is_some_and(|(_, key)| key);
    let waiting = app.settings.openrouter == crate::settings::SignIn::Waiting;
    let mut card = shell(t, "connector-openrouter", connected)
        .child(header(
            t,
            Head {
                key: "connector-openrouter",
                name: "OpenRouter",
                description: t!("connectors.use_your_own_openrouter_account"),
                pill: (if connected { t!("connectors.connected") } else { t!("connectors.not_connected") }, connected),
                link: Some((t!("connectors.account_settings"), "https://openrouter.ai/keys".into())),
            },
        ))
        .child(meta(
            t,
            if connected {
                t!("connectors.last_checked_just_now").into()
            } else {
                t!("connectors.connect_to_write_with_your").into()
            },
            t!("connectors.key_stored_in_the_system").into(),
        ));
    if !connected {
        card = card.child(
            row()
                .gap(6.0)
                .center_y()
                .flex_wrap()
                .child(text(t!("connectors.openrouter_issues_keys_only_to")).font(ui::SMALL).color(t.text2))
                .child(link(
                    t,
                    "openrouter-signup",
                    t!("connectors.create_an_openrouter_account"),
                    "https://openrouter.ai/sign-up".into(),
                ))
                .child(text(t!("connectors.first_then_connect")).font(ui::SMALL).color(t.text2)),
        );
    }
    let mut actions = row().gap(6.0).child(link(
        t,
        "openrouter-manage",
        t!("connectors.manage_access"),
        "https://openrouter.ai/keys".into(),
    ));
    if connected {
        actions = actions
            .child(ui::button(
                t,
                "openrouter-test",
                if c.openrouter_testing { t!("connectors.testing") } else { t!("connectors.test_connection") },
                |app, _| {
                    if !app.connectors.openrouter_testing {
                        test_openrouter(app)
                    }
                },
            ))
            .child(ui::button(t, "openrouter-disconnect", t!("connectors.disconnect"), |app, _| {
                app.connectors.openrouter_confirm = true
            }));
    }
    card = card.child(
        row()
            .w_full()
            .center_y()
            .justify_between()
            .child(
                text(if connected { t!("connectors.enabled") } else { t!("connectors.disabled") })
                    .font(ui::SMALL)
                    .color(t.text3),
            )
            .child(actions),
    );
    if c.openrouter_confirm {
        card = card.child(
            row()
                .key("openrouter-confirm")
                .role("alert")
                .gap(8.0)
                .center_y()
                .child(
                    text(t!("connectors.disconnect_openrouter_the_key_will")).font(ui::SMALL).color(t.text1).grow(1.0),
                )
                .child(ui::button(t, "openrouter-keep", t!("connectors.keep"), |app, _| {
                    app.connectors.openrouter_confirm = false
                }))
                .child(ui::danger(t, "openrouter-disconnect-confirm", t!("connectors.disconnect"), |app, _| {
                    disconnect_openrouter(app)
                })),
        );
    }
    if !connected {
        card = card.child(row().child(if waiting {
            ui::button(t, "openrouter-connect-cta", t!("connectors.waiting_for_your_browser"), |_, _| {})
        } else {
            ui::primary(t, "openrouter-connect-cta", t!("connectors.connect_with_openrouter"), |app, _| {
                crate::settings::connect_openrouter(app)
            })
        }));
    }
    if let Some((ok, message)) = &c.openrouter_result {
        card = card.child(
            text(message.clone())
                .key("openrouter-result")
                .role("status")
                .font(ui::SMALL)
                .color(if *ok { t.publish } else { t.text2 })
                .wrap(),
        );
    }
    card
}

fn puter_card(app: &App) -> El {
    let t = &app.theme;
    let saved = puter(app);
    let connected = saved.is_some_and(|(_, key)| key);
    let mut card = shell(t, "connector-puter", connected)
        .child(header(
            t,
            Head {
                key: "connector-puter",
                name: "Puter",
                description: t!("connectors.use_500_models_through_your"),
                pill: (if connected { t!("connectors.connected") } else { t!("connectors.not_connected") }, connected),
                link: Some((t!("connectors.userpays_model"), "https://docs.puter.com/user-pays-model/".into())),
            },
        ))
        .child(meta(
            t,
            if connected {
                t!("connectors.token_stored_in_the_system").into()
            } else {
                t!("connectors.create_a_puter_auth_token").into()
            },
            t!("connectors.no_developer_key").into(),
        ));
    if !connected {
        card =
            card.child(text(t!("connectors.puters_userpays_model_means_each")).font(ui::SMALL).color(t.text2).wrap());
    }
    card.child(
        row()
            .w_full()
            .center_y()
            .justify_between()
            .child(
                text(if saved.is_some() { t!("connectors.provider_added") } else { t!("connectors.openaicompatible") })
                    .font(ui::SMALL)
                    .color(t.text3),
            )
            .child(
                row()
                    .gap(6.0)
                    .child(link(
                        t,
                        "puter-token",
                        t!("connectors.create_token"),
                        "https://puter.com/dashboard#account".into(),
                    ))
                    .child(ui::button(
                        t,
                        "puter-setup",
                        if saved.is_some() {
                            t!("connectors.manage_in_assistant")
                        } else {
                            t!("connectors.set_up_puter")
                        },
                        |app, _| setup_puter(app),
                    )),
            ),
    )
}

impl Connectors {}

/// Runs `work` on the backend runtime, not its worker: a sign-in waits on the browser.
pub(crate) fn spawn<F, T>(
    app: &App,
    work: impl FnOnce(SqlitePool, Outbox) -> F + Send + 'static,
    land: impl FnOnce(&mut App, T) + Send + 'static,
) where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    app.run(move |ctx| {
        let (pool, outbox) = (ctx.pool.clone(), ctx.outbox.clone());
        let job = work(pool, outbox.clone());
        ctx.rt.spawn(async move {
            let got = job.await;
            outbox.post(Box::new(move |app: &mut App| land(app, got)));
        });
        Box::new(|_: &mut App| {})
    });
}

/// The browser hand-off for a sign-in: the page opens on the UI thread, which owns `Tx::open_url`.
pub(crate) fn opener(outbox: Outbox) -> impl FnOnce(&str) -> Result<(), String> {
    move |url: &str| {
        let url = url.to_string();
        outbox.post(Box::new(move |app: &mut App| app.open_urls.push(url)));
        Ok(())
    }
}

fn reason<T>(got: AppResult<T>) -> Result<T, String> {
    got.map_err(|e| e.to_string())
}

/// Each card's status, as the cards read it when the panel mounts. A failure leaves
/// the card disconnected, as the web's `.catch(() => {})` does.
pub fn load(app: &mut App) {
    spawn(
        app,
        |pool, _| async move {
            (dropbox::status(&pool).await.ok(), orcid::status(&pool).await.ok(), zotero::status(&pool).await.ok())
        },
        |app, (d, o, z)| {
            let c = &mut app.connectors;
            c.dropbox.status = d.or(c.dropbox.status.take());
            c.orcid.status = o.or(c.orcid.status.take());
            c.zotero.status = z.or(c.zotero.status.take());
        },
    );
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    Dropbox,
    Orcid,
    Zotero,
}

fn card_start(app: &mut App, which: Which, busy: &'static str) {
    let c = &mut app.connectors;
    match which {
        Which::Dropbox => c.dropbox.start(busy),
        Which::Orcid => c.orcid.start(busy),
        Which::Zotero => c.zotero.start(busy),
    }
}

fn sign_in(app: &mut App, which: Which) {
    card_start(app, which, "waiting");
    match which {
        Which::Dropbox => spawn(
            app,
            |pool, outbox| async move { reason(dropbox::connect(&pool, opener(outbox)).await) },
            |app, got| {
                let card = &mut app.connectors.dropbox;
                card.busy = None;
                match got {
                    Ok(status) => card.status = Some(DropboxStatus { connected: true, ..status }),
                    Err(e) => card.error = Some(e),
                }
            },
        ),
        Which::Orcid => spawn(
            app,
            |pool, outbox| async move { reason(orcid::connect(&pool, opener(outbox)).await) },
            |app, got| {
                let card = &mut app.connectors.orcid;
                card.busy = None;
                match got {
                    Ok(status) => card.status = Some(status),
                    Err(e) => card.error = Some(e),
                }
            },
        ),
        Which::Zotero => {}
    }
}

/// `normalizeConnectInput`: the form as `connector_zotero_connect` takes it, or the reason not.
pub fn zotero_input(
    key: &str,
    user: &str,
    group: bool,
    group_id: &str,
) -> Result<(String, Option<i64>, Option<i64>), String> {
    let key = key.trim();
    if key.is_empty() {
        return Err(t!("connectors.enter_your_zotero_api_key").into());
    }
    let positive = |text: &str| {
        text.chars()
            .all(|c| c.is_ascii_digit())
            .then(|| text.parse::<i64>().ok())
            .flatten()
            .filter(|n| *n > 0 && *n <= 9_007_199_254_740_991)
    };
    let user = user.trim();
    let user_id =
        if user.is_empty() { None } else { Some(positive(user).ok_or(t!("connectors.the_zotero_user_id_must"))?) };
    let library_id = if group {
        Some(positive(group_id.trim()).ok_or(t!("connectors.a_zotero_group_library_needs"))?)
    } else {
        None
    };
    Ok((key.to_string(), user_id, library_id))
}

fn connect_zotero(app: &mut App) {
    let c = &app.connectors;
    let input = zotero_input(&c.zotero_key.text, &c.zotero_user.text, c.zotero_group, &c.zotero_group_id.text);
    let group = c.zotero_group;
    let (key, user_id, library_id) = match input {
        Ok(input) => input,
        Err(e) => {
            app.connectors.zotero.error = Some(e);
            return;
        }
    };
    card_start(app, Which::Zotero, "connecting");
    let library_type = Some(if group { "group" } else { "user" }.to_string());
    spawn(
        app,
        move |pool, _| async move { reason(zotero::connect(&pool, key, user_id, library_type, library_id).await) },
        |app, got| {
            let c = &mut app.connectors;
            c.zotero.busy = None;
            match got {
                Ok(status) => {
                    c.zotero.status = Some(status);
                    c.zotero_key.clear();
                    c.zotero_user.clear();
                    c.zotero_group_id.clear();
                }
                Err(e) => c.zotero.error = Some(e),
            }
        },
    );
}

fn disconnect(app: &mut App, which: Which) {
    card_start(app, which, "waiting");
    spawn(
        app,
        move |pool, _| async move {
            reason(match which {
                Which::Dropbox => dropbox::disconnect(&pool).await,
                Which::Orcid => orcid::disconnect(&pool).await,
                Which::Zotero => zotero::disconnect(&pool).await,
            })
        },
        move |app, got| {
            let c = &mut app.connectors;
            let (busy, error) = match which {
                Which::Dropbox => (&mut c.dropbox.busy, &mut c.dropbox.error),
                Which::Orcid => (&mut c.orcid.busy, &mut c.orcid.error),
                Which::Zotero => (&mut c.zotero.busy, &mut c.zotero.error),
            };
            *busy = None;
            match got {
                Err(e) => *error = Some(e),
                Ok(()) => match which {
                    Which::Dropbox => c.dropbox.status = Some(DropboxStatus::default()),
                    Which::Orcid => c.orcid.status = None,
                    Which::Zotero => c.zotero.status = None,
                },
            }
        },
    );
}

fn test(app: &mut App, which: Which) {
    card_start(app, which, "waiting");
    spawn(
        app,
        move |pool, _| async move {
            match which {
                Which::Dropbox => reason(dropbox::test_connection(&pool).await).map(|r| {
                    (
                        r.ok,
                        if r.message.is_empty() { fallback(which, r.ok) } else { r.message },
                        r.account_name,
                        r.email,
                    )
                }),
                Which::Orcid => reason(orcid::test_connection(&pool).await).map(|r| {
                    (r.ok, if r.message.trim().is_empty() { fallback(which, r.ok) } else { r.message }, None, None)
                }),
                Which::Zotero => reason(zotero::test_connection().await)
                    .map(|r| (r.ok, if r.message.is_empty() { fallback(which, r.ok) } else { r.message }, None, None)),
            }
        },
        move |app, got| {
            let c = &mut app.connectors;
            match which {
                Which::Dropbox => {
                    c.dropbox.busy = None;
                    match got {
                        Ok((ok, message, name, email)) => {
                            if ok && let Some(s) = c.dropbox.status.as_mut() {
                                s.connected = true;
                                s.account_name = name.or(s.account_name.take());
                                s.email = email.or(s.email.take());
                            }
                            c.dropbox.result = Some((ok, message));
                        }
                        Err(e) => c.dropbox.error = Some(e),
                    }
                }
                Which::Orcid => {
                    c.orcid.busy = None;
                    match got {
                        Ok((ok, message, ..)) => c.orcid.result = Some((ok, message)),
                        Err(e) => c.orcid.error = Some(e),
                    }
                }
                Which::Zotero => {
                    c.zotero.busy = None;
                    match got {
                        Ok((ok, message, ..)) => c.zotero.result = Some((ok, message)),
                        Err(e) => c.zotero.error = Some(e),
                    }
                }
            }
        },
    );
}

fn fallback(which: Which, ok: bool) -> String {
    let name = match which {
        Which::Dropbox => "Dropbox",
        Which::Orcid => "ORCID",
        Which::Zotero => "Zotero",
    };
    if ok { t!("connectors.test_ok", name = name) } else { t!("connectors.test_failed", name = name) }
}

/// `describeOrcidStatus`.
pub fn describe_orcid(status: &ConnectorStatus) -> String {
    let who = status.display_name.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("ORCID iD");
    match status.orcid.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => format!("{who} · {}", id.to_uppercase()),
        None => who.to_string(),
    }
}

/// `orcidProfileUrl`: the record for a well-formed iD, else the ORCID site.
pub fn orcid_url(id: Option<&str>) -> String {
    let id = id.unwrap_or_default().trim().to_uppercase();
    let parts: Vec<&str> = id.split('-').collect();
    let shaped = parts.len() == 4
        && parts.iter().enumerate().all(|(i, p)| {
            p.len() == 4 && p.chars().enumerate().all(|(j, c)| c.is_ascii_digit() || (i == 3 && j == 3 && c == 'X'))
        });
    if shaped { format!("https://orcid.org/{id}") } else { "https://orcid.org/".into() }
}

fn link(t: &Theme, key: &str, label: &str, url: String) -> El {
    ui::button(t, key, &format!("{label} ↗"), move |app: &mut App, tx: &mut Tx| open(app, tx, &url))
}

fn open(app: &mut App, tx: &mut Tx, url: &str) {
    if let Err(e) = tx.open_url(url) {
        app.toast(t!("connectors.open_failed", url = url, error = e), true);
    }
}

struct Head<'a> {
    key: &'a str,
    name: &'a str,
    description: &'a str,
    pill: (&'a str, bool),
    link: Option<(&'a str, String)>,
}

fn header(t: &Theme, h: Head) -> El {
    let mut title = row().gap(8.0).center_y().child(text(h.name.to_string()).font(ui::LABEL).color(t.text1));
    if let Some((label, url)) = h.link {
        title = title.child(link(t, &format!("{}-link", h.key), label, url));
    }
    row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(crate::brands::mark(t, crate::brands::which(h.key), h.name, 36.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(title)
                .child(text(h.description.to_string()).font(ui::SMALL).color(t.text2).wrap()),
        )
        .child(ui::pill(t, &format!("{}-pill", h.key), h.pill.0, h.pill.1.then_some(true)))
}

fn meta(t: &Theme, a: String, b: String) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(text(a).font(ui::SMALL).color(t.text2).wrap_anywhere())
        .child(text(b).font(ui::SMALL).color(t.text3).wrap_anywhere())
}

fn shell(t: &Theme, key: &str, connected: bool) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .gap(10.0)
        .padding(14.0)
        .radius(8.0)
        .border(1.0, if connected { t.publish } else { t.border })
}

fn outcome<S>(t: &Theme, key: &str, card: &Card<S>) -> El {
    let mut c = col().gap(4.0);
    if let Some(e) = &card.error {
        c = c.child(text(e.clone()).key(format!("{key}-error")).role("alert").font(ui::SMALL).color(t.danger).wrap());
    }
    if let Some((ok, message)) = &card.result {
        c = c.child(
            text(message.clone())
                .key(format!("{key}-result"))
                .role("status")
                .font(ui::SMALL)
                .color(if *ok { t.publish } else { t.text2 })
                .wrap(),
        );
    }
    c
}

/// The connected card's Test, extras and Disconnect, or the sign-in call to action.
fn footer(
    t: &Theme,
    key: &str,
    connected: bool,
    busy: Option<&str>,
    which: Which,
    extra: Option<El>,
    cta: Option<El>,
) -> Option<El> {
    let mut actions = row().gap(6.0);
    if connected {
        actions = actions.child(ui::button(
            t,
            &format!("{key}-test"),
            if busy == Some("waiting") { t!("connectors.testing") } else { t!("connectors.test_connection") },
            move |app, _| {
                if app.connectors_busy(which).is_none() {
                    test(app, which)
                }
            },
        ));
        if let Some(extra) = extra {
            actions = actions.child(extra);
        }
        actions =
            actions.child(ui::button(t, &format!("{key}-disconnect"), t!("connectors.disconnect"), move |app, _| {
                if app.connectors_busy(which).is_none() {
                    disconnect(app, which)
                }
            }));
    } else {
        actions = actions.child(cta?);
    }
    Some(row().w_full().center_y().justify_end().child(actions))
}

fn cta(t: &Theme, key: &str, busy: Option<&str>, label: &str, which: Which) -> El {
    let label = if busy.is_some() { t!("connectors.waiting_for_your_browser") } else { label };
    ui::primary(t, key, label, move |app, _| {
        if app.connectors_busy(which).is_none() {
            sign_in(app, which)
        }
    })
}

fn dropbox_card(t: &Theme, c: &Card<DropboxStatus>) -> El {
    let s = c.status.clone().unwrap_or_default();
    let busy = c.busy;
    shell(t, "connector-dropbox", s.connected)
        .child(header(
            t,
            Head {
                key: "connector-dropbox",
                name: "Dropbox",
                description: t!("connectors.back_up_the_library_and"),
                pill: (
                    if s.connected { t!("connectors.connected") } else { t!("connectors.not_connected") },
                    s.connected,
                ),
                link: Some((t!("connectors.dropbox_console"), "https://www.dropbox.com/home".into())),
            },
        ))
        .child(meta(
            t,
            if s.connected {
                crate::connectors::signed_in(
                    s.account_name.as_deref().unwrap_or(t!("connectors.dropbox_account")),
                    s.email.as_deref().map(|e| format!(" · {e}")).unwrap_or_default(),
                )
            } else {
                t!("connectors.oauth_2_with_pkce_register").into()
            },
            if s.connected {
                t!("connectors.token_stored_in_the_system").into()
            } else {
                t!("connectors.needs_quilldropboxappkey").into()
            },
        ))
        .children(footer(
            t,
            "dropbox",
            s.connected,
            busy,
            Which::Dropbox,
            None,
            Some(cta(t, "dropbox-connect", busy, t!("connectors.connect_with_dropbox"), Which::Dropbox)),
        ))
        .child(outcome(t, "dropbox", c))
}

fn orcid_card(t: &Theme, c: &Card<ConnectorStatus>) -> El {
    let connected = c.status.as_ref().is_some_and(|s| s.connected);
    let id = c.status.as_ref().and_then(|s| s.orcid.clone());
    let record = orcid_url(id.as_deref());
    let busy = c.busy;
    let mut card = shell(t, "connector-orcid", connected)
        .child(header(
            t,
            Head {
                key: "connector-orcid",
                name: "ORCID",
                description: t!("connectors.link_your_author_identity_and"),
                pill: (if connected { t!("connectors.connected") } else { t!("connectors.not_connected") }, connected),
                link: Some((t!("connectors.orcid_record"), record.clone())),
            },
        ))
        .child(meta(
            t,
            match &c.status {
                Some(s) if s.connected => describe_orcid(s),
                _ => t!("connectors.oauth_signin_in_your_browser").into(),
            },
            if connected {
                t!("connectors.token_stored_in_the_system").into()
            } else {
                t!("connectors.needs_quillorcidclientid_and_quillorcidclientsecret").into()
            },
        ));
    if !connected {
        card = card.child(
            row()
                .gap(6.0)
                .center_y()
                .child(text(t!("connectors.connect_your_orcid_id_and")).font(ui::SMALL).color(t.text2).wrap().grow(1.0))
                .child(link(
                    t,
                    "orcid-guide",
                    t!("connectors.orcid_signin_guide"),
                    "https://info.orcid.org/documentation/integration-guide/orcid-oauth-sign-in-guidelines/".into(),
                )),
        );
    }
    let extra = ui::button(t, "orcid-open", t!("connectors.open_record"), move |app, tx| open(app, tx, &record));
    card.children(footer(
        t,
        "orcid",
        connected,
        busy,
        Which::Orcid,
        Some(extra),
        Some(cta(t, "orcid-connect", busy, t!("connectors.connect_with_orcid"), Which::Orcid)),
    ))
    .child(outcome(t, "orcid", c))
}

fn zotero_card(t: &Theme, k: &Kit, c: &Connectors) -> El {
    let card = &c.zotero;
    let s = card.status.as_ref();
    let connected = s.is_some_and(|s| s.connected);
    let mut el = shell(t, "connector-zotero", connected).child(header(
        t,
        Head {
            key: "connector-zotero",
            name: "Zotero",
            description: t!("connectors.pull_references_and_citations_straight"),
            pill: (if connected { t!("connectors.connected") } else { t!("connectors.not_connected") }, connected),
            link: Some((t!("connectors.create_api_key"), "https://www.zotero.org/settings/keys/new".into())),
        },
    ));
    let library = match s {
        Some(s) if s.library_type.as_deref() == Some("group") && s.library_id.is_some() => {
            t!("connectors.group_library", id = s.library_id.unwrap_or_default())
        }
        _ => t!("connectors.personal_library").into(),
    };
    el = el.child(meta(
        t,
        match s {
            Some(s) if s.connected => crate::connectors::signed_in(
                s.username.clone().unwrap_or_else(|| format!("user {}", s.user_id.unwrap_or_default())),
                s.user_id.map(|id| format!(" · {id}")).unwrap_or_default(),
            ),
            _ => t!("connectors.api_key_connection_zotero_offers").into(),
        },
        if connected {
            t!("connectors.zotero_key_stored", library = library)
        } else {
            t!("connectors.key_is_stored_in_the").into()
        },
    ));
    if !connected {
        let field = |key: &str, label: &str, input: El| {
            col()
                .key(key.to_string())
                .gap(4.0)
                .grow(1.0)
                .min_w(0.0)
                .child(text(label.to_string()).font(ui::SMALL).color(t.text2))
                .child(input)
        };
        let library = ui::segmented(
            t,
            "zotero-library",
            t!("connectors.library"),
            [
                ui::segment(
                    t,
                    "zotero-library",
                    "zotero-personal",
                    t!("connectors.personal_library"),
                    !c.zotero_group,
                    |app, _| app.connectors.zotero_group = false,
                ),
                ui::segment(
                    t,
                    "zotero-library",
                    "zotero-group",
                    t!("connectors.group_library_choice"),
                    c.zotero_group,
                    |app, _| app.connectors.zotero_group = true,
                ),
            ],
        );
        let mut second = row()
            .w_full()
            .gap(10.0)
            .child(field(
                "zotero-user-field",
                t!("connectors.user_id_optional"),
                TextInput::new(&c.zotero_user)
                    .placeholder(t!("connectors.detected_from_the_key"))
                    .label(t!("connectors.user_id_optional"))
                    .width(None)
                    .on_edit(|app: &mut App| &mut app.connectors.zotero_user)
                    .build(k)
                    .key("zotero-user"),
            ))
            .child(
                col()
                    .key("zotero-library-field")
                    .gap(4.0)
                    .child(text(t!("connectors.library")).font(ui::SMALL).color(t.text2))
                    .child(library),
            );
        if c.zotero_group {
            second = second.child(field(
                "zotero-group-field",
                t!("connectors.group_id"),
                TextInput::new(&c.zotero_group_id)
                    .placeholder(t!("connectors.numeric_group_id"))
                    .label(t!("connectors.group_id"))
                    .width(None)
                    .on_edit(|app: &mut App| &mut app.connectors.zotero_group_id)
                    .build(k)
                    .key("zotero-group-id"),
            ));
        }
        let grid = col()
            .w_full()
            .gap(10.0)
            .child(field(
                "zotero-key-field",
                t!("connectors.zotero_api_key"),
                TextInput::new(&c.zotero_key)
                    .secure()
                    .placeholder(t!("connectors.paste_your_zotero_api_key"))
                    .label(t!("connectors.zotero_api_key"))
                    .width(None)
                    .on_edit(|app: &mut App| &mut app.connectors.zotero_key)
                    .on_submit(|app: &mut App, _| connect_zotero(app))
                    .build(k)
                    .key("zotero-key"),
            ))
            .child(second);
        el = el.child(col().key("zotero-form").w_full().gap(10.0).child(grid).child(row().child(ui::primary(
            t,
            "zotero-connect",
            if card.busy == Some("connecting") {
                t!("connectors.checking_key")
            } else {
                t!("connectors.connect_zotero")
            },
            |app, _| {
                if app.connectors.zotero.busy.is_none() {
                    connect_zotero(app)
                }
            },
        ))));
    }
    let extra = link(t, "zotero-manage", t!("connectors.manage_keys"), "https://www.zotero.org/settings/keys".into());
    el.children(footer(t, "zotero", connected, card.busy, Which::Zotero, Some(extra), None))
        .child(outcome(t, "zotero", card))
}

fn is_connected(app: &App, which: Which) -> bool {
    let c = &app.connectors;
    match which {
        Which::Dropbox => c.dropbox.status.as_ref().is_some_and(|s| s.connected),
        Which::Orcid => c.orcid.status.as_ref().is_some_and(|s| s.connected),
        Which::Zotero => c.zotero.status.as_ref().is_some_and(|s| s.connected),
    }
}

fn about(which: Which) -> (&'static str, &'static str, &'static str, [&'static str; 3]) {
    match which {
        Which::Dropbox => (
            "Dropbox",
            "dropbox",
            "Back up your library to your own Dropbox.",
            [
                "kahku asks Dropbox for access to one app folder, nothing else.",
                "You sign in on Dropbox's own page in your browser.",
                "The token stays in the system keychain on this computer.",
            ],
        ),
        Which::Orcid => (
            "ORCID",
            "orcid",
            "Link your author identity and cite your own work.",
            [
                "kahku reads your public ORCID record: your name, iD and works.",
                "You sign in on ORCID's page in your browser.",
                "The token stays in the system keychain on this computer.",
            ],
        ),
        Which::Zotero => (
            "Zotero",
            "zotero",
            "Search your Zotero library and cite from it while you write.",
            [
                "kahku reads your library's items and collections. It does not change them.",
                "You need a Zotero API key, made on zotero.org under Settings, Security.",
                "The key stays in the system keychain on this computer.",
            ],
        ),
    }
}

fn open_flow(app: &mut App, which: Which) {
    let step = if is_connected(app, which) { 2 } else { 0 };
    app.connectors.flow = Some((which, step));
}

fn flow_close(app: &mut App) {
    app.connectors.flow = None;
}

fn flow_back(app: &mut App) {
    if let Some((_, step)) = app.connectors.flow.as_mut() {
        *step = step.saturating_sub(1);
    }
}

fn flow_goto(app: &mut App, i: usize) {
    let Some((which, _)) = app.connectors.flow else { return };
    let i = if i == 2 && !is_connected(app, which) { 1 } else { i };
    app.connectors.flow = Some((which, i.min(2)));
}

fn flow_next(app: &mut App) {
    let Some((which, step)) = app.connectors.flow else { return };
    match step {
        0 => app.connectors.flow = Some((which, 1)),
        1 if !is_connected(app, which) => app.toast("Connect it first, or press Cancel to leave it for now.", true),
        1 => app.connectors.flow = Some((which, 2)),
        _ => app.connectors.flow = None,
    }
}

/// Connecting a service, step by step: what it is for, connecting it, then its status.
pub fn modal(app: &App, k: &Kit) -> Option<El> {
    let (which, step) = app.connectors.flow?;
    let t = &app.theme;
    let c = &app.connectors;
    let (name, brand, blurb, points) = about(which);
    let card = || match which {
        Which::Dropbox => dropbox_card(t, &c.dropbox),
        Which::Orcid => orcid_card(t, &c.orcid),
        Which::Zotero => zotero_card(t, k, c),
    };
    let body = match step {
        0 => {
            let mut list = col().key("connector-flow-about").w_full().gap(10.0);
            for p in points {
                list = list.child(
                    row()
                        .w_full()
                        .gap(10.0)
                        .child(rune::icon(&crate::icons::CHECK, 15.0).color(t.publish).a11y_hidden())
                        .child(text(p).font(ui::BODY).color(t.text2).wrap().grow(1.0).min_w(0.0)),
                );
            }
            list
        }
        1 => card(),
        _ => col()
            .w_full()
            .gap(12.0)
            .child(
                row()
                    .gap(10.0)
                    .center_y()
                    .child(rune::icon(&crate::icons::CHECK, 18.0).color(t.publish).a11y_hidden())
                    .child(text(format!("{name} is connected")).font(ui::LABEL).color(t.text1)),
            )
            .child(card()),
    };
    Some(crate::guided::view(
        t,
        crate::guided::Wizard {
            key: "connector-flow",
            title: name.into(),
            subtitle: blurb.into(),
            mark: crate::brands::mark(t, Some(brand), name, 44.0),
            steps: &["About", "Connect", "Done"],
            at: step,
            busy: false,
            finish: "Done",
            free: is_connected(app, which),
            width: 600.0,
        },
        body,
        None,
        crate::guided::Actions { back: flow_back, next: flow_next, close: flow_close, goto: flow_goto },
    ))
}

type Service = (Which, &'static str, &'static str, fn(&mut App));

fn add_tile(t: &Theme, key: &str, brand: &'static str, name: &str, note: &str, open: Option<fn(&mut App)>) -> El {
    let mut tile = row()
        .key(key.to_string())
        .role("button")
        .label(format!("Connect {name}"))
        .w(232.0)
        .min_h(64.0)
        .padding(12.0)
        .gap(12.0)
        .center_y()
        .radius(12.0)
        .fill(t.main)
        .border(1.0, t.border)
        .child(crate::brands::mark(t, Some(brand), name, 36.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .a11y_hidden()
                .child(text(name.to_string()).font(ui::LABEL).color(t.text1).truncate())
                .child(text(note.to_string()).font(ui::SMALL).color(t.text3).truncate()),
        );
    if let Some(open) = open {
        tile = tile
            .focusable(true)
            .hover_border(t.border_strong)
            .hover_scale(1.02)
            .press_scale(0.98)
            .focus_ring(2.0, 1.0, t.focus)
            .pressable_app(move |app: &mut App| open(app))
            .child(rune::icon(&crate::icons::PLUS, 14.0).color(t.text3).a11y_hidden());
    } else {
        tile = tile.disabled(true).opacity(0.6);
    }
    tile
}

pub fn tab(app: &App, k: &Kit) -> El {
    let t = &app.theme;
    let c = &app.connectors;
    let openrouter_on = openrouter(app).is_some_and(|(_, k)| k);
    let puter_on = puter(app).is_some_and(|(_, k)| k);
    let mut connected = col().key("connectors-connected").w_full().gap(12.0);
    let mut count = 0;
    if openrouter_on {
        connected = connected.child(openrouter_card(app));
        count += 1;
    }
    if puter_on {
        connected = connected.child(puter_card(app));
        count += 1;
    }
    for which in [Which::Dropbox, Which::Zotero, Which::Orcid] {
        if is_connected(app, which) {
            count += 1;
            connected = connected.child(match which {
                Which::Dropbox => dropbox_card(t, &c.dropbox),
                Which::Orcid => orcid_card(t, &c.orcid),
                Which::Zotero => zotero_card(t, k, c),
            });
        }
    }
    let mut tiles = row().key("connector-tiles").role("group").label("Add a connector").w_full().gap(10.0).flex_wrap();
    if !openrouter_on {
        tiles = tiles.child(add_tile(
            t,
            "connector-add-openrouter",
            "openrouter",
            "OpenRouter",
            "Hundreds of models, one account",
            Some(|app: &mut App| {
                app.settings.tab = crate::settings::Tab::Assistant;
                crate::provider_setup::start(app, "openrouter");
            }),
        ));
    }
    if !puter_on {
        tiles = tiles.child(add_tile(
            t,
            "connector-add-puter",
            "puter",
            "Puter",
            "Models through your Puter account",
            Some(setup_puter),
        ));
    }
    let services: [Service; 3] = [
        (Which::Dropbox, "connector-add-dropbox", "Back up your library", |app| open_flow(app, Which::Dropbox)),
        (Which::Zotero, "connector-add-zotero", "Cite from your library", |app| open_flow(app, Which::Zotero)),
        (Which::Orcid, "connector-add-orcid", "Your author identity", |app| open_flow(app, Which::Orcid)),
    ];
    for (which, key, note, open) in services {
        if !is_connected(app, which) {
            let (name, brand, ..) = about(which);
            tiles = tiles.child(add_tile(t, key, brand, name, note, Some(open)));
        }
    }
    tiles = tiles.child(add_tile(t, "connector-add-drive", "drive", "Google Drive", "Coming soon", None));
    let mut page = col().key("connectors").w_full().gap(24.0).child(
        row()
            .key("connector-summary")
            .gap(6.0)
            .child(text(tp!("connectors.connected", count)).font(ui::LABEL).color(t.text1))
            .child(text(t!("connectors.available", n = AVAILABLE)).font(ui::SMALL).color(t.text3)),
    );
    if count > 0 {
        page = page.child(crate::settings::section(t, "Connected", connected));
    }
    page.child(crate::settings::section(
        t,
        "Add a connector",
        col()
            .w_full()
            .gap(8.0)
            .child(
                text("Each one walks you through connecting it. Keys and tokens stay in the system keychain.")
                    .font(ui::SMALL)
                    .color(t.text3)
                    .wrap(),
            )
            .child(tiles),
    ))
}

impl App {
    fn connectors_busy(&self, which: Which) -> Option<&'static str> {
        match which {
            Which::Dropbox => self.connectors.dropbox.busy,
            Which::Orcid => self.connectors.orcid.busy,
            Which::Zotero => self.connectors.zotero.busy,
        }
    }
}

/// "Signed in as <who><detail>", in the interface's language.
pub(crate) fn signed_in(who: impl std::fmt::Display, detail: String) -> String {
    t!("connectors.signed_in", who = who, detail = detail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_zotero_form_reads_as_normalize_connect_input_does() {
        assert_eq!(zotero_input("  ", "", false, ""), Err("Enter your Zotero API key.".into()));
        assert_eq!(zotero_input(" abc ", "", false, ""), Ok(("abc".into(), None, None)));
        assert_eq!(zotero_input("abc", " 42 ", false, ""), Ok(("abc".into(), Some(42), None)));
        assert_eq!(zotero_input("abc", "4x", false, ""), Err("The Zotero user ID must be a positive number.".into()));
        assert_eq!(zotero_input("abc", "0", false, ""), Err("The Zotero user ID must be a positive number.".into()));
        assert_eq!(zotero_input("abc", "", true, ""), Err(t!("connectors.a_zotero_group_library_needs").into()));
        assert_eq!(zotero_input("abc", "", true, "7"), Ok(("abc".into(), None, Some(7))));
    }

    #[test]
    fn orcid_reads_as_the_web_describes_and_links_it() {
        let status = |orcid: Option<&str>, name: Option<&str>| ConnectorStatus {
            connected: true,
            orcid: orcid.map(Into::into),
            display_name: name.map(Into::into),
            updated_at: None,
            scope: None,
            expires_at: None,
        };
        assert_eq!(describe_orcid(&status(Some("0000-0002-1825-009x"), Some(" Ada "))), "Ada · 0000-0002-1825-009X");
        assert_eq!(describe_orcid(&status(None, None)), "ORCID iD");
        assert_eq!(orcid_url(Some("0000-0002-1825-009x")), "https://orcid.org/0000-0002-1825-009X");
        assert_eq!(orcid_url(Some("0000-0002-1825")), "https://orcid.org/");
        assert_eq!(orcid_url(None), "https://orcid.org/");
    }
}
