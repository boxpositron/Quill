/**
 * ORCID connector descriptor and Tauri API wrapper.
 *
 * Backend commands (implemented in `gui/src-tauri/src/connectors_orcid.rs`):
 *
 *   connector_orcid_status     -> { connected, orcid, displayName, updatedAt, scope, expiresAt }
 *   connector_orcid_connect    -> same public status shape after OAuth sign-in
 *   connector_orcid_disconnect -> null (deletes the keyring credential)
 *   connector_orcid_test       -> { ok, orcid, displayName, checkedAt, message }
 *
 * Tokens never cross this boundary: the keyring credential is read only by the
 * Rust process. ORCID sign-in needs an ORCID API client configured through
 * QUILL_ORCID_CLIENT_ID / QUILL_ORCID_CLIENT_SECRET (see the Rust module docs).
 */

import { runtime } from "../../platform/store.js";

export const ORCID_SITE_URL = "https://orcid.org/";
export const ORCID_DEV_TOOLS_URL = "https://orcid.org/developer-tools";
export const ORCID_SANDBOX_DEV_TOOLS_URL = "https://sandbox.orcid.org/developer-tools";
export const ORCID_OAUTH_GUIDE_URL =
  "https://info.orcid.org/documentation/integration-guide/orcid-oauth-sign-in-guidelines/";

/**
 * Card descriptor for ConnectorsPanel.
 *
 * `color` matches the existing static ORCID card in SettingsPage.jsx; the
 * official ORCID green is #A6CE39, darkened here for legible white "iD" text.
 */
export const ORCID_CONNECTOR = {
  id: "orcid",
  name: "ORCID",
  mark: "iD",
  color: "#6f8f1f",
  description: "Link your author identity and publication record.",
  setup: ORCID_SITE_URL,
  docs: ORCID_OAUTH_GUIDE_URL,
  docsLabel: "ORCID sign-in guidelines",
};

export const orcidConnector = ORCID_CONNECTOR;

let invokeFn = null;

async function tauriInvoke(command, args) {
  if (!runtime.isTauri) throw new Error("Tauri IPC is unavailable in this runtime");
  if (!invokeFn) {
    const mod = await import("@tauri-apps/api/core");
    invokeFn = mod.invoke;
  }
  return invokeFn(command, args);
}

/** Trims and upper-cases the final X of an ORCID iD; returns "" when empty. */
export function normalizeOrcidId(value) {
  const text = String(value ?? "").trim();
  if (!text) return "";
  return text.toUpperCase();
}

/** Shape check only (four groups of four, last char digit or X). */
export function isValidOrcidId(value) {
  const id = normalizeOrcidId(value);
  return /^\d{4}-\d{4}-\d{4}-\d{3}[\dX]$/.test(id);
}

export function orcidProfileUrl(orcid) {
  const id = normalizeOrcidId(orcid);
  return isValidOrcidId(id) ? `https://orcid.org/${id}` : ORCID_SITE_URL;
}

/**
 * Reduces a backend status payload to the public fields the UI may hold.
 * Explicitly drops token/credential-shaped keys if a caller passes raw data.
 */
export function normalizeOrcidStatus(raw) {
  if (!raw || typeof raw !== "object") {
    return {
      connected: false,
      orcid: null,
      displayName: null,
      updatedAt: null,
      scope: null,
      expiresAt: null,
    };
  }
  const orcid = normalizeOrcidId(raw.orcid) || null;
  const displayName =
    typeof raw.displayName === "string" && raw.displayName.trim()
      ? raw.displayName.trim()
      : null;
  return {
    connected: raw.connected === true,
    orcid,
    displayName,
    updatedAt: typeof raw.updatedAt === "string" ? raw.updatedAt : null,
    scope: typeof raw.scope === "string" ? raw.scope : null,
    expiresAt: typeof raw.expiresAt === "string" ? raw.expiresAt : null,
  };
}

export function normalizeOrcidTestResult(raw) {
  const value = raw && typeof raw === "object" ? raw : {};
  return {
    ok: value.ok === true,
    orcid: normalizeOrcidId(value.orcid) || null,
    displayName:
      typeof value.displayName === "string" && value.displayName.trim()
        ? value.displayName.trim()
        : null,
    checkedAt: typeof value.checkedAt === "string" ? value.checkedAt : null,
    message:
      typeof value.message === "string" && value.message.trim()
        ? value.message.trim()
        : value.ok === true
          ? "ORCID connection OK"
          : "The ORCID connection test failed.",
  };
}

/** One-line UI summary for a connected/disconnected card. */
export function describeOrcidStatus(status) {
  const normalized = normalizeOrcidStatus(status);
  if (!normalized.connected) return "Not connected";
  const who = normalized.displayName || "ORCID iD";
  return normalized.orcid ? `${who} · ${normalized.orcid}` : who;
}

export async function getOrcidStatus() {
  if (!runtime.isTauri) return normalizeOrcidStatus({ connected: false });
  const raw = await tauriInvoke("connector_orcid_status");
  return normalizeOrcidStatus(raw);
}

export async function connectOrcid() {
  if (!runtime.isTauri) {
    throw new Error("ORCID sign-in needs the kahku desktop app.");
  }
  const raw = await tauriInvoke("connector_orcid_connect");
  return normalizeOrcidStatus(raw);
}

export async function disconnectOrcid() {
  if (!runtime.isTauri) return;
  await tauriInvoke("connector_orcid_disconnect");
}

export async function testOrcidConnection() {
  if (!runtime.isTauri) {
    return normalizeOrcidTestResult({
      ok: false,
      checkedAt: new Date().toISOString(),
      message: "ORCID connection checks need the kahku desktop app.",
    });
  }
  const raw = await tauriInvoke("connector_orcid_test");
  return normalizeOrcidTestResult(raw);
}

/** Thin grouped API for components that prefer one import. */
export const orcidApi = {
  status: getOrcidStatus,
  connect: connectOrcid,
  disconnect: disconnectOrcid,
  test: testOrcidConnection,
};

export default ORCID_CONNECTOR;
