/**
 * Zotero connector contract.
 *
 * Zotero has no OAuth 2.0 / PKCE flow for third-party apps, so the connector
 * must describe itself honestly as an API-key connection and validate/collect
 * the key plus optional numeric userID. These tests pin the descriptor and the
 * argument normalisation without touching Tauri or the network.
 */

import test from 'node:test'
import assert from 'node:assert/strict'

import zotero, {
  id,
  name,
  mark,
  color,
  description,
  setupUrl,
  auth,
  credentialFields,
  libraryTypeField,
  normalizeConnectInput,
  normalizeStatus,
  status,
} from '../src/library/connectors/zotero.js'

test('descriptor keeps the existing Zotero card identity', () => {
  assert.equal(id, 'zotero')
  assert.equal(name, 'Zotero')
  assert.equal(mark, 'Z')
  assert.equal(color, '#cc2936')
  assert.match(description, /references|citations/i)
  assert.equal(setupUrl, 'https://www.zotero.org/settings/keys/new')
  assert.equal(zotero.id, 'zotero')
})

test('descriptor is honest that Zotero uses an API key, not OAuth 2', () => {
  assert.equal(auth.method, 'api-key')
  assert.equal(auth.oauth, false)
  assert.match(auth.note, /OAuth 1\.0a/)
  assert.match(auth.note, /not OAuth 2\.0/)
  assert.equal(auth.keyHeader, 'Zotero-API-Key')
  assert.equal(auth.apiVersion, '3')
})

test('credential fields collect a secret key and an optional numeric user ID', () => {
  const apiKey = credentialFields.find((field) => field.key === 'apiKey')
  const userID = credentialFields.find((field) => field.key === 'userID')
  assert.ok(apiKey)
  assert.equal(apiKey.type, 'password')
  assert.equal(apiKey.required, true)
  assert.match(apiKey.link.url, /zotero\.org\/settings\/keys/)
  assert.ok(userID)
  assert.equal(userID.required, false)
  assert.equal(userID.inputMode, 'numeric')
  assert.equal(libraryTypeField.defaultValue, 'user')
  assert.deepEqual(
    libraryTypeField.options.map((option) => option.value),
    ['user', 'group'],
  )
})

test('connect normalisation trims the key and auto-detects the user ID', () => {
  assert.deepEqual(normalizeConnectInput({ apiKey: '  P9NiFoyLeZu2bZNvvuQPDWsd  ' }), {
    apiKey: 'P9NiFoyLeZu2bZNvvuQPDWsd',
    userId: null,
    libraryType: 'user',
    libraryId: null,
  })
})

test('connect normalisation accepts optional numeric userID and group library', () => {
  assert.deepEqual(
    normalizeConnectInput({
      apiKey: 'ABC123',
      userID: '123456',
      libraryType: 'group',
      libraryID: '789',
    }),
    {
      apiKey: 'ABC123',
      userId: 123456,
      libraryType: 'group',
      libraryId: 789,
    },
  )
  assert.deepEqual(
    normalizeConnectInput({ apiKey: 'ABC123', libraryType: 'group', libraryID: 789 }),
    {
      apiKey: 'ABC123',
      userId: null,
      libraryType: 'group',
      libraryId: 789,
    },
  )
})

test('connect normalisation rejects missing keys and bad IDs', () => {
  assert.throws(() => normalizeConnectInput({ apiKey: '   ' }), /API key/i)
  assert.throws(() => normalizeConnectInput({ apiKey: 'ABC123', userID: 'abc' }), /positive number/i)
  assert.throws(() => normalizeConnectInput({ apiKey: 'ABC123', userID: '0' }), /positive number/i)
  assert.throws(
    () => normalizeConnectInput({ apiKey: 'ABC123', libraryType: 'group' }),
    /group ID/i,
  )
  assert.throws(
    () => normalizeConnectInput({ apiKey: 'ABC123', libraryType: 'team' }),
    /personal library|group library/i,
  )
})

test('status normalisation never carries a key and tolerates field spellings', () => {
  const normalised = normalizeStatus({
    connected: true,
    userID: 123456,
    username: 'zuser',
    libraryType: 'user',
    libraryID: 123456,
    updatedAt: '2026-01-01T00:00:00Z',
    apiKey: 'SHOULD_NOT_LEAK',
  })
  assert.deepEqual(normalised, {
    connected: true,
    userID: 123456,
    username: 'zuser',
    libraryType: 'user',
    libraryID: 123456,
    updatedAt: '2026-01-01T00:00:00Z',
  })
  assert.equal('apiKey' in normalised, false)
})

test('status without a Tauri runtime fails honestly instead of faking connection', async () => {
  await assert.rejects(() => status(), /desktop app/i)
})
