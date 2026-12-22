/**
 * Zotero connector descriptor and Tauri IPC wrapper.
 *
 * Auth model: Zotero's Web API v3 uses user-created API keys. Zotero supports
 * only OAuth 1.0a for third-party key exchange (which requires a registered
 * client key and secret), not OAuth 2.0 / PKCE, so this connector is honest
 * about being an API-key connection:
 *   1. The reader creates a key at https://www.zotero.org/settings/keys/new.
 *   2. The reader pastes it here; the Rust side validates it against
 *      `GET https://api.zotero.org/keys/current`, which also resolves the
 *      numeric userID and username.
 *   3. The key is stored in the OS keyring via `crate::secrets` under the
 *      `zotero` slot and is never returned to the frontend.
 *
 * Optional userID / library fields let the UI target a group library or
 * double-check the account; leaving userID blank auto-detects it from the key.
 */

export const id = "zotero";
export const name = "Zotero";
export const mark = "Z";
export const color = "#cc2936";
export const description = "Pull references and citations straight into the bibliography.";

export const setupUrl = "https://www.zotero.org/settings/keys/new";
export const accountUrl = "https://www.zotero.org/settings/keys";
export const apiDocsUrl = "https://www.zotero.org/support/dev/web_api/v3/basics";

export const auth = {
  method: "api-key",
  oauth: false,
  label: "API key",
  // Kept next to the descriptor so the Connectors UI cannot accidentally
  // describe this as an OAuth sign-in.
  note:
    "Zotero supports OAuth 1.0a only (requiring a registered client key and secret), not OAuth 2.0. kahku connects with a Zotero API key you create on zotero.org.",
  keyHeader: "Zotero-API-Key",
  apiVersion: "3",
  keyUrl: setupUrl,
};

/**
 * Plain-language field metadata for the Connectors UI.
 * The API key input must be `type="password"` and never persisted in webview
 * storage; the userID field is optional because `/keys/current` detects it.
 */
export const credentialFields = [
  {
    key: "apiKey",
    label: "Zotero API key",
    type: "password",
    required: true,
    autoComplete: "off",
    placeholder: "Paste your Zotero API key",
    help:
      "Create a key at zotero.org/settings/keys with library access. It is stored in the system credential vault and never shown again.",
    link: { label: "Create a Zotero API key", url: setupUrl },
  },
  {
    key: "userID",
    label: "User ID (optional)",
    type: "text",
    inputMode: "numeric",
    required: false,
    placeholder: "Detected from the key",
    help:
      "Leave blank to detect your numeric user ID from the key. Your user ID is shown on zotero.org/settings/keys.",
    link: { label: "Find your user ID", url: accountUrl },
  },
];

export const libraryTypeField = {
  key: "libraryType",
  label: "Library",
  type: "select",
  required: false,
  defaultValue: "user",
  options: [
    { value: "user", label: "Personal library" },
    { value: "group", label: "Group library" },
  ],
  help:
    "Connect your personal library by default, or choose a group library after entering its numeric group ID.",
};

const isTauri = typeof window !== "undefined" && window.__TAURI_INTERNALS__ !== undefined;

let invokeFn = null;

async function invoke(command, args) {
  if (!isTauri) {
    throw new Error("Zotero needs the kahku desktop app.");
  }
  if (!invokeFn) {
    const mod = await import("@tauri-apps/api/core");
    invokeFn = mod.invoke;
  }
  return invokeFn(command, args);
}

/**
 * Normalises the form input collected by the Connectors UI into the exact
 * argument shape `connector_zotero_connect` expects. Tauri maps camelCase IPC
 * keys (`apiKey`, `userId`, `libraryType`, `libraryId`) onto the Rust snake_case
 * command parameters.
 */
export function normalizeConnectInput(input = {}) {
  const apiKey = String(input.apiKey ?? input.api_key ?? input.key ?? "").trim();
  if (!apiKey) {
    throw new Error("Enter your Zotero API key.");
  }

  const rawUserId = input.userID ?? input.userId ?? input.user_id;
  let userId = null;
  if (rawUserId !== undefined && rawUserId !== null && String(rawUserId).trim() !== "") {
    const text = String(rawUserId).trim();
    if (!/^\d+$/.test(text) || Number(text) <= 0 || !Number.isSafeInteger(Number(text))) {
      throw new Error("The Zotero user ID must be a positive number.");
    }
    userId = Number(text);
  }

  const rawLibraryType = String(input.libraryType ?? input.library_type ?? "user")
    .trim()
    .toLowerCase();
  const libraryType = rawLibraryType === "personal" || rawLibraryType === "user"
    ? "user"
    : rawLibraryType === "group"
      ? "group"
      : null;
  if (!libraryType) {
    throw new Error("Choose the personal library or a group library.");
  }

  const rawLibraryId = input.libraryID ?? input.libraryId ?? input.library_id;
  let libraryId = null;
  if (libraryType === "group") {
    const text = String(rawLibraryId ?? "").trim();
    if (!/^\d+$/.test(text) || Number(text) <= 0 || !Number.isSafeInteger(Number(text))) {
      throw new Error("A Zotero group library needs a numeric group ID.");
    }
    libraryId = Number(text);
  } else if (rawLibraryId !== undefined && rawLibraryId !== null && String(rawLibraryId).trim() !== "") {
    const text = String(rawLibraryId).trim();
    if (!/^\d+$/.test(text) || Number(text) <= 0 || !Number.isSafeInteger(Number(text))) {
      throw new Error("The Zotero library ID must be a positive number.");
    }
    libraryId = Number(text);
  }

  return {
    apiKey,
    userId,
    libraryType,
    libraryId,
  };
}

/** Normalises status payloads across potential field-name spellings. */
export function normalizeStatus(value) {
  const status = value || {};
  const connected = Boolean(status.connected ?? status.hasCredential ?? false);
  return {
    connected,
    userID: status.userID ?? status.userId ?? status.user_id ?? null,
    username: status.username ?? null,
    libraryType: status.libraryType ?? status.library_type ?? null,
    libraryID: status.libraryID ?? status.libraryId ?? status.library_id ?? null,
    updatedAt: status.updatedAt ?? status.updated_at ?? null,
  };
}

/** Never returns the API key; only the stored connection summary. */
export async function status() {
  return normalizeStatus(await invoke("connector_zotero_status"));
}

/**
 * Connects with a Zotero API key. Collect `apiKey` (and optionally `userID`,
 * `libraryType`, `libraryID`) from `credentialFields` / `libraryTypeField`.
 * Returns the connection summary without the key.
 */
export async function connect(input = {}) {
  const args = normalizeConnectInput(input);
  const result = await invoke("connector_zotero_connect", args);
  return normalizeStatus(result);
}

export async function disconnect() {
  await invoke("connector_zotero_disconnect");
}

/** Re-validates stored credentials against Zotero and reports an honest result. */
export async function test() {
  return invoke("connector_zotero_test");
}

/** Lists top-level references in the connected library. */
export async function items({ limit, start, query } = {}) {
  const args = {};
  if (limit !== undefined) args.limit = limit;
  if (start !== undefined) args.start = start;
  if (query !== undefined && String(query).trim() !== "") args.query = String(query).trim();
  return invoke("connector_zotero_items", args);
}

/** Lists the personal and group libraries visible to the stored key. */
export async function libraries() {
  return invoke("connector_zotero_libraries");
}

const zotero = {
  id,
  name,
  mark,
  color,
  description,
  setupUrl,
  accountUrl,
  apiDocsUrl,
  auth,
  credentialFields,
  libraryTypeField,
  normalizeConnectInput,
  normalizeStatus,
  status,
  connect,
  disconnect,
  test,
  items,
  libraries,
};

export default zotero;
