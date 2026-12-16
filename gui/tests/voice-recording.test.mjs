/**
 * The voice-note fallback path in the real composer: WebKitGTK can define
 * MediaRecorder while start() throws NotSupportedError, so the app must fall
 * back to PCM/WAV and upload a WAV the provider can transcribe.
 */
import test from 'node:test'
import assert from 'node:assert/strict'

import {
  awaitBoot,
  clickAndSettle,
  dom,
  handlers,
  mockFramerMotion,
  root,
  tick,
} from './support/dom-harness.mjs'

mockFramerMotion()

await import('../src/main.jsx')
await awaitBoot()

const { window } = dom
window.HTMLMediaElement.prototype.play = () => Promise.resolve()

let transcribeArgs = null
const previousTranscribe = handlers.api_transcribe
handlers.api_transcribe = (args) => {
  transcribeArgs = args
  return { text: 'spoken words' }
}

const fakeTrack = { stop() {}, addEventListener() {} }
const fakeStream = { getAudioTracks: () => [fakeTrack] }
const previousMediaDevices = window.navigator.mediaDevices
Object.defineProperty(window.navigator, 'mediaDevices', {
  configurable: true,
  value: { getUserMedia: async () => fakeStream },
})
const previousMediaRecorder = window.MediaRecorder
window.MediaRecorder = class {
  static isTypeSupported() { return false }
  state = 'inactive'
  start() {
    const error = new Error('The MediaRecorder is unsupported on this platform')
    error.name = 'NotSupportedError'
    throw error
  }
}
let audioProcess = null
const previousAudioContext = window.AudioContext
window.AudioContext = class {
  sampleRate = 16000
  state = 'suspended'
  createMediaStreamSource() { return { connect() {}, disconnect() {} } }
  createScriptProcessor() {
    audioProcess = { connect() {}, disconnect() {}, onaudioprocess: null }
    return audioProcess
  }
  get destination() { return {} }
  resume() { this.state = 'running'; return Promise.resolve() }
  close() { return Promise.resolve() }
}

test('voice notes fall back to WAV when WebKitGTK MediaRecorder fails to start', async () => {
  const tile = root.querySelector('.document-tile:not(.new-document-tile)')
  await clickAndSettle(tile)
  await tick(100)

  const mic = root.querySelector('.chat-voice')
  assert.ok(mic, 'the composer has a voice button')
  await clickAndSettle(mic)
  await tick(50)
  assert.match(root.querySelector('.chat-voice-status')?.textContent || '', /Listening/, 'the fallback enters the recording state')

  assert.ok(audioProcess?.onaudioprocess, 'the WAV capture processor was created')
  audioProcess.onaudioprocess({ inputBuffer: { getChannelData: () => new Float32Array([0.25, -0.25]) } })
  await clickAndSettle(root.querySelector('.chat-voice'))
  await tick(150)

  assert.ok(transcribeArgs, 'stopping the recording sends the capture for transcription')
  assert.equal(transcribeArgs.mime, 'audio/wav', 'the fallback uploads WAV, not webm')
  assert.equal(transcribeArgs.filename, 'quill-voice.wav', 'the filename matches the blob')
  assert.match(transcribeArgs.audio, /^UklGR/, 'the upload carries a RIFF/WAV header')
  assert.match(root.querySelector('.chat-box textarea')?.value || '', /spoken words/, 'the transcript lands in the composer')

  handlers.api_transcribe = previousTranscribe
  Object.defineProperty(window.navigator, 'mediaDevices', { configurable: true, value: previousMediaDevices })
  window.MediaRecorder = previousMediaRecorder
  window.AudioContext = previousAudioContext
})
