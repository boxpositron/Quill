/**
 * Dropbox connector descriptor and thin Tauri command wrapper.
 *
 * The Rust module `connectors_dropbox` owns the OAuth PKCE flow, token
 * refresh, OS-keyring storage and account verification. This file only names
 * the connector and forwards calls to those commands; it never sees tokens.
 */

export const id = 'dropbox'
export const name = 'Dropbox'
export const icon = 'dropbox'
export const description = 'Back up the library and restore older versions.'
export const setup = 'https://www.dropbox.com/home'

export const commands = Object.freeze({
  status: 'connector_dropbox_status',
  connect: 'connector_dropbox_connect',
  disconnect: 'connector_dropbox_disconnect',
  test: 'connector_dropbox_test',
})

/** Must match the Rust defaults; documented here for the settings UI. */
export const APP_KEY_ENV = 'QUILL_DROPBOX_APP_KEY'
export const APP_SECRET_ENV = 'QUILL_DROPBOX_APP_SECRET'
export const REDIRECT_URI_ENV = 'QUILL_DROPBOX_REDIRECT_URI'
export const DEFAULT_REDIRECT_URI = 'http://127.0.0.1:53682/dropbox/callback'

async function tauriInvoke() {
  if (typeof window === 'undefined' || window.__TAURI_INTERNALS__ === undefined) {
    throw new Error('Dropbox connection needs the Quill desktop app.')
  }
  const { invoke } = await import('@tauri-apps/api/core')
  return invoke
}

/**
 * Builds the connector API over a supplied `invoke` function.
 * Kept injectable so the command mapping can be tested without Tauri.
 */
export function createDropboxApi(invoke) {
  if (typeof invoke !== 'function') {
    throw new TypeError('createDropboxApi expects an invoke function')
  }
  return {
    getStatus: () => invoke(commands.status),
    connect: () => invoke(commands.connect),
    disconnect: () => invoke(commands.disconnect),
    testConnection: () => invoke(commands.test),
  }
}

/** Public connection summary: connected, account display name/email, updatedAt. */
export async function getStatus() {
  return (await tauriInvoke())(commands.status)
}

/** Runs the browser OAuth PKCE flow and stores the token in the OS vault. */
export async function connect() {
  return (await tauriInvoke())(commands.connect)
}

/** Removes the stored Dropbox credential from the OS vault. */
export async function disconnect() {
  await (await tauriInvoke())(commands.disconnect)
}

/** Validates the stored token against Dropbox, refreshing it if expired. */
export async function testConnection() {
  return (await tauriInvoke())(commands.test)
}

export const dropboxConnector = Object.freeze({
  id,
  name,
  icon,
  description,
  setup,
  commands,
  getStatus,
  connect,
  disconnect,
  testConnection,
})

export default dropboxConnector
