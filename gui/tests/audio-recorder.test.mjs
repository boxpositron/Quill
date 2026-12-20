import test from 'node:test'
import assert from 'node:assert/strict'
import {
  encodeWav,
  startMediaRecorder,
  startWavRecording,
  voiceFileFor,
} from '../src/library/audioRecorder.js'

test('the WAV fallback writes a valid mono 16-bit header and samples', async () => {
  const blob = encodeWav(new Float32Array([0, 0.5, -0.5]), 16000)
  const bytes = Buffer.from(await blob.arrayBuffer())
  assert.equal(bytes.toString('ascii', 0, 4), 'RIFF')
  assert.equal(bytes.toString('ascii', 8, 12), 'WAVE')
  assert.equal(bytes.readUInt16LE(20), 1, 'PCM format')
  assert.equal(bytes.readUInt16LE(22), 1, 'mono')
  assert.equal(bytes.readUInt32LE(24), 16000, 'sample rate')
  assert.equal(bytes.length, 44 + 3 * 2, 'header plus three 16-bit samples')
})

test('a MediaRecorder that throws from start() is reported unusable so the WAV fallback runs', () => {
  class UnsupportedRecorder {
    static isTypeSupported(type) { return type === 'audio/mp4' }
    state = 'inactive'
    start() {
      const error = new Error('The MediaRecorder is unsupported on this platform')
      error.name = 'NotSupportedError'
      throw error
    }
  }
  const stream = { getAudioTracks: () => [{ stop() {} }] }
  assert.equal(
    startMediaRecorder(stream, { MediaRecorderClass: UnsupportedRecorder }),
    null,
    'WebKitGTK can define MediaRecorder while start() fails; that must not escape',
  )
})

test('startMediaRecorder picks a supported container and reports the started recorder', () => {
  const calls = []
  class WorkingRecorder {
    static isTypeSupported(type) { return type === 'audio/mp4' }
    state = 'inactive'
    mimeType = ''
    constructor(stream, options) {
      this.mimeType = options?.mimeType || ''
      calls.push(['construct', this.mimeType])
    }
    start() {
      this.state = 'recording'
      calls.push(['start'])
    }
    stop() {
      this.state = 'inactive'
      calls.push(['stop'])
    }
  }
  const stream = { getAudioTracks: () => [{ stop() {} }] }
  const recorder = startMediaRecorder(stream, { MediaRecorderClass: WorkingRecorder })
  assert.ok(recorder, 'a working recorder is returned')
  assert.equal(recorder.mimeType, 'audio/mp4')
  assert.deepEqual(calls, [['construct', 'audio/mp4'], ['start']])
})

test('startWavRecording captures PCM from a ScriptProcessor and returns a WAV blob', async () => {
  let process = null
  let resumeCalled = false
  let closed = false
  const previousWindow = globalThis.window
  const previousBlob = globalThis.Blob
  globalThis.window = {
    AudioContext: class {
      sampleRate = 16000
      state = 'suspended'
      createMediaStreamSource() { return { connect() {}, disconnect() {} } }
      createScriptProcessor() {
        const node = {
          connect() {},
          disconnect() {},
          onaudioprocess: null,
        }
        process = node
        return node
      }
      get destination() { return {} }
      resume() { resumeCalled = true; this.state = 'running'; return Promise.resolve() }
      close() { closed = true; return Promise.resolve() }
    },
  }
  try {
    const recorder = startWavRecording({ getAudioTracks: () => [{ stop() {} }] })
    assert.ok(process, 'the processor was created')
    assert.equal(resumeCalled, true, 'the context is resumed')
    process.onaudioprocess({ inputBuffer: { getChannelData: () => new Float32Array([0.25, -0.25]) } })
    const blob = await recorder.stop()
    assert.equal(blob.type, 'audio/wav')
    const bytes = Buffer.from(await blob.arrayBuffer())
    assert.equal(bytes.toString('ascii', 0, 4), 'RIFF')
    assert.equal(bytes.length, 44 + 2 * 2)
    assert.equal(closed, true, 'the context is closed')
  } finally {
    if (previousWindow === undefined) delete globalThis.window
    else globalThis.window = previousWindow
    if (previousBlob === undefined) delete globalThis.Blob
    else globalThis.Blob = previousBlob
  }
})

test('voiceFileFor keeps the filename extension in step with the blob MIME type', () => {
  assert.deepEqual(voiceFileFor({ type: 'audio/webm' }), { mime: 'audio/webm', filename: 'kahku-voice.webm' })
  assert.deepEqual(voiceFileFor({ type: 'audio/ogg;codecs=opus' }), { mime: 'audio/ogg', filename: 'kahku-voice.ogg' })
  assert.deepEqual(voiceFileFor({ type: 'audio/mp4' }), { mime: 'audio/mp4', filename: 'kahku-voice.m4a' })
  assert.deepEqual(voiceFileFor({ type: 'audio/wav' }), { mime: 'audio/wav', filename: 'kahku-voice.wav' })
  assert.deepEqual(voiceFileFor({ type: 'audio/webm;codecs=opus' }), { mime: 'audio/webm', filename: 'kahku-voice.webm' })
  assert.deepEqual(voiceFileFor({ type: 'audio/mpeg' }), { mime: 'audio/mpeg', filename: 'kahku-voice.mp3' })
  assert.deepEqual(voiceFileFor(null), { mime: 'audio/webm', filename: 'kahku-voice.webm' })
})
