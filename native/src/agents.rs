//! Settings > System > Agents: how an outside AI agent connects to kahku over MCP, either
//! by starting `quill-native mcp` itself or through the local HTTP server switched on here.
//! The HTTP server lives for this session only, with a fresh token each time it starts.

use rune::{El, Tx, col, row, text};

use crate::app::App;
use crate::theme::Theme;
use crate::ui::{self, Pressable};

pub struct Server {
    pub handle: crate::mcp::HttpHandle,
    pub token: String,
}

fn token() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    getrandom::getrandom(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn toggle(app: &mut App) {
    if app.mcp_server.take().is_some() {
        app.toast("Agent server stopped", false);
        return;
    }
    let Some(dir) = app.data_dir.clone() else {
        app.toast("The library is not open, so there is nothing to serve", true);
        return;
    };
    app.run(move |ctx| {
        let started = token().and_then(|token| {
            crate::mcp::start_http(ctx.pool.clone(), dir, 0, token.clone()).map(|handle| Server { handle, token })
        });
        Box::new(move |app: &mut App| match started {
            Ok(server) => {
                app.mcp_server = Some(server);
                app.toast("Agent server running", false);
            }
            Err(e) => app.toast(format!("Could not start the agent server: {e}"), true),
        })
    });
}

fn code_block(t: &Theme, key: &str, body: String) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .padding(12.0)
        .radius(6.0)
        .fill(t.hover)
        .child(text(body).font(ui::MONO).color(t.text1).wrap().selectable(true))
}

fn copy_button(t: &Theme, key: &str, label: &str, value: String, done: &'static str) -> El {
    ui::button(t, key, label, move |app, tx: &mut Tx| {
        tx.copy(value.clone());
        app.toast(done, false);
    })
}

fn line(t: &Theme, title: &str, body: &str) -> El {
    col()
        .gap(2.0)
        .min_w(0.0)
        .grow(1.0)
        .child(text(title.to_string()).font(ui::LABEL).color(t.text1))
        .child(text(body.to_string()).font(ui::SMALL).color(t.text3).wrap())
}

pub fn rows(app: &App) -> Vec<El> {
    let t = &app.theme;
    let binary = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "quill-native".into());
    let dir = app.data_dir.as_ref().map(|d| d.display().to_string()).unwrap_or_default();
    let config = crate::mcp::client_config_json(&binary, &dir);
    let stdio = col()
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(line(
                    t,
                    "Let an agent start kahku",
                    "Paste this into Claude Desktop, Claude Code or Cursor. The agent reads and writes your library; kahku needs no AI key for it.",
                ))
                .child(copy_button(t, "mcp-copy-config", "Copy", config.clone(), "Config copied")),
        )
        .child(code_block(t, "mcp-config", config));
    let on = app.mcp_server.is_some();
    let mut http = col().w_full().padding(16.0).gap(10.0).child(
        row()
            .key("mcp-http")
            .role("switch")
            .label("Local agent server")
            .checked(on)
            .focusable(true)
            .w_full()
            .gap(12.0)
            .center_y()
            .focus_ring(2.0, 1.0, t.focus)
            .pressable_app(toggle)
            .child(line(
                t,
                "Local agent server",
                "Serves the same tools over HTTP on this computer only, behind a token. It stops when you quit.",
            ))
            .child(ui::switch(t, on)),
    );
    if let Some(server) = &app.mcp_server {
        let url = crate::mcp::http_url(server.handle.port());
        http = http
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(col().grow(1.0).min_w(0.0).child(code_block(t, "mcp-url", url.clone())))
                    .child(copy_button(t, "mcp-copy-url", "Copy address", url, "Address copied")),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .center_y()
                    .child(col().grow(1.0).min_w(0.0).child(code_block(
                        t,
                        "mcp-token",
                        format!("Bearer {}…", &server.token[..8]),
                    )))
                    .child(copy_button(t, "mcp-copy-token", "Copy token", server.token.clone(), "Token copied")),
            );
    }
    vec![stdio, http]
}
