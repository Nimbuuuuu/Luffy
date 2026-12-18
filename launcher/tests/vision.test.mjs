import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'

const read = name => readFileSync(new URL('../src/' + name, import.meta.url), 'utf8')
const compile = text => ts.transpileModule(text, {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
}).outputText

test('Vision is opt-in, applies custom capture settings, and requires separate image consent', async () => {
  const calls = []
  const fields = { 'vision-limit': '9', 'vision-key': 'F3', 'vision-interval': '0' }
  const status = {
    control: { enabled: false, interval_secs: 5, hotkey: 'F8', max_frames: 30 },
    directory: 'C:/Luffy/vision', count: 0,
  }
  const api = {
    esc: String,
    async invoke(name, { action }) {
      assert.equal(name, 'vision_action')
      calls.push(JSON.parse(JSON.stringify(action)))
      if (action.kind === 'configure') status.control = action.control
      return status
    },
  }
  const exports = {}
  runInNewContext(compile(read('vision.ts')), {
    exports, require: () => api,
    document: { getElementById: id => ({ reportValidity: () => true, value: fields[id] }) },
  })
  const act = kind => exports.runVision(kind, 'C:/Luffy/Luffy.exe', () => {})
  await act('status')
  assert.match(exports.renderVision(true), /Monitoring off/)
  assert.match(exports.renderVision(true), /value="5" selected/)
  await act('start')
  assert.deepEqual(calls.at(-1).control, { enabled: true, interval_secs: 0, max_frames: 9, hotkey: 'F3' })
  assert.match(exports.renderVision(false), /data-vision="capture"[^>]* disabled/)
  assert.doesNotMatch(exports.renderVision(true), /data-vision="capture"[^>]* disabled/)
  await act('connect')
  assert.deepEqual(calls.at(-1), { kind: 'connect', images: false })
  await act('images')
  assert.deepEqual(calls.at(-1), { kind: 'connect', images: true })
  await act('stop')
  assert.equal(calls.at(-1).control.enabled, false)
})

test('reference presets discard previous render scale, mip bias and sharpening overrides', () => {
  const source = ts.createSourceFile('main.ts', read('main.ts'), ts.ScriptTarget.Latest, true)
  const fn = source.statements.find(node => ts.isFunctionDeclaration(node) && node.name?.text === 'referencePicture')
  const launch = { mipBias: -1, colorSharpen: 0.75, useMfgUnlocker: true, language: 'en' }
  const settings = runInNewContext(compile(fn.getText() + '\nreferencePicture()'), {
    config: { launch }, boot: { defaultLaunch: { mipBias: null, colorSharpen: 0 } },
  })
  assert.equal(settings.scaling_mode, 'default')
  assert.equal(settings.upscaler, 'off')
  assert.equal(settings.frame_generation, 'off')
  assert.deepEqual(launch, { mipBias: null, colorSharpen: 0, useMfgUnlocker: false, language: 'en' })
})
