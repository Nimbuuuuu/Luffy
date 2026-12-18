import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'

const read = name => readFileSync(new URL('../src/' + name, import.meta.url), 'utf8')
const compile = text => ts.transpileModule(text, {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
}).outputText

test('onboarding tutorial auto-opens once, advances across steps, and remembers completion', () => {
  const store = new Map()
  const storage = {
    getItem: key => (store.has(key) ? store.get(key) : null),
    setItem: (key, val) => store.set(key, String(val)),
  }
  const exports = {}
  runInNewContext(compile(read('tutorial.ts')), {
    exports,
    require: () => ({ esc: s => String(s) }),
    globalThis: { localStorage: storage },
  })

  assert.equal(exports.shouldAutoOpenTutorial(storage), true)
  assert.equal(exports.isTutorialOpen(), false)
  assert.equal(exports.renderTutorialModal(), '')

  exports.openTutorial(0)
  assert.equal(exports.isTutorialOpen(), true)
  assert.match(exports.renderTutorialModal(), /Welcome to Luffy v3/)

  exports.stepTutorial(1)
  assert.match(exports.renderTutorialModal(), /Set Your Game/)

  exports.setTutorialStep(exports.TUTORIAL_STEPS.length - 1)
  assert.match(exports.renderTutorialModal(), /Finish/)

  exports.stepTutorial(1)
  assert.equal(exports.isTutorialOpen(), false)
  assert.equal(exports.shouldAutoOpenTutorial(storage), false)
})
