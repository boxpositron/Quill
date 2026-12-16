/**
 * Dropbox connector descriptor and command forwarding.
 *
 * The backend owns OAuth, token storage and refresh; the frontend module must
 * only name the connector and map each action to the matching Tauri command.
 */

import test from 'node:test'
import assert from 'node:assert/strict'

import dropboxConnector, {
  APP_KEY_ENV,
  APP_SECRET_ENV,
  DEFAULT_REDIRECT_URI,
  REDIRECT_URI_ENV,
  commands,
  connect,
  createDropboxApi,
  description,
  disconnect,
  getStatus,
  icon,
  id,
  name,
  testConnection,
} from '../src/library/connectors/dropbox.js'

test('descriptor carries the supplied Dropbox connector identity', () => {
  assert.equal(id, 'dropbox')
  assert.equal(name, 'Dropbox')
  assert.equal(icon, 'dropbox')
  assert.match(description, /library|document/i)
  assert.equal(dropboxConnector.id, id)
  assert.equal(dropboxConnector.commands.status, 'connector_dropbox_status')
})

test('configuration constants match the Rust module defaults', () => {
  assert.equal(APP_KEY_ENV, 'QUILL_DROPBOX_APP_KEY')
  assert.equal(APP_SECRET_ENV, 'QUILL_DROPBOX_APP_SECRET')
  assert.equal(REDIRECT_URI_ENV, 'QUILL_DROPBOX_REDIRECT_URI')
  assert.equal(DEFAULT_REDIRECT_URI, 'http://127.0.0.1:53682/dropbox/callback')
})

test('api wrapper invokes the four connector commands with no secret arguments', async () => {
  const calls = []
  const api = createDropboxApi(async (...args) => {
    calls.push(args)
    return { ok: true }
  })

  await api.getStatus()
  await api.connect()
  await api.disconnect()
  await api.testConnection()

  assert.deepEqual(calls, [
    [commands.status],
    [commands.connect],
    [commands.disconnect],
    [commands.test],
  ])
  assert.deepEqual(calls.map(([command]) => command), [
    'connector_dropbox_status',
    'connector_dropbox_connect',
    'connector_dropbox_disconnect',
    'connector_dropbox_test',
  ])
})

test('api wrapper rejects a non-function invoke rather than faking success', () => {
  assert.throws(() => createDropboxApi(null), /invoke function/)
  assert.throws(() => createDropboxApi({}), /invoke function/)
})

test('browser runtime fails honestly instead of pretending Dropbox is connected', async () => {
  for (const call of [getStatus, connect, disconnect, testConnection]) {
    await assert.rejects(() => call(), /desktop app/)
  }
})
