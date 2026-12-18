import { createHash, createPrivateKey, createPublicKey, sign } from 'node:crypto'
import { readFileSync, readdirSync, lstatSync } from 'node:fs'
import { join, sep } from 'node:path'

const [root, version, channel, commit, base, notes] = process.argv.slice(2)
if (!root || !/^\d+\.\d+\.\d+(-[\w.-]+)?$/.test(version) || !/^[a-f\d]{40}$/i.test(commit)
  || !['stable', 'rc', 'dev'].includes(channel) || (channel === 'stable') !== !version.includes('-')
  || (channel === 'rc' && !/-rc(\.|$)/.test(version)) || !base?.startsWith('https://') || !base.endsWith('/')) {
  throw Error('Expected packageDir version channel gitCommit httpsBaseWithTrailingSlash [notesFile]')
}
const key = createPrivateKey(readFileSync(process.env.LUFFY_SIGNING_KEY_PATH))
if (key.asymmetricKeyType !== 'ed25519') throw Error('Expected Ed25519 key')
const pub = Buffer.from(createPublicKey(key).export({ format: 'jwk' }).x, 'base64url').toString('hex')
if (pub !== process.env.LUFFY_UPDATE_KEY_HEX) throw Error('Signing key differs from launcher pin')

const names = new Set(['Luffy.exe', 'Luffy.Dev.exe', 'Luffy.Launcher.exe', 'luffy-vision.exe', 'luffy-validator.exe',
  'luffy-gpu-check.exe', 'LICENSE', 'THIRD_PARTY_NOTICES.md', 'BUILD_GUIDE.md', 'BUILD_INFO.txt', 'README.md',
  'KNOWN_ISSUES.md', 'Z3_VISION_ARCHITECTURE.md', 'Z3_MCP_SETUP.md', 'CHECKSUMS.sha256', 'CHANGELOG.md'])
const shader = /^shader-replace\/(?:[0-9a-f]{16}\.(?:compute|pixel|vertex|mesh)\.(?:dxil|views|interface)|nvidia-od\/191ecaed66eea3b1\.compute\.dxil)$/
const files = []
let total = 0
for (const rel of readdirSync(root, { recursive: true }).sort()) {
  const path = rel.split(sep).join('/')
  if (!names.has(path) && !shader.test(path)) continue
  const file = join(root, rel)
  const stat = lstatSync(file)
  total += stat.size
  if (!stat.isFile() || !stat.size || stat.size > 128 * 1024 ** 2 || total > 256 * 1024 ** 2) throw Error('Invalid release member ' + path)
  const sha256 = createHash('sha256').update(readFileSync(file)).digest('hex')
  files.push({ path, size: stat.size, sha256, url: new URL(path, base).href })
}
for (const name of ['Luffy.exe', 'Luffy.Launcher.exe', 'CHECKSUMS.sha256']) {
  if (!files.some(f => f.path === name)) throw Error('Missing ' + name)
}
const payload = JSON.stringify({ schemaVersion: 1, version, channel, commit, notes: notes ? readFileSync(notes, 'utf8') : '', files })
const envelope = JSON.stringify({ payload, signature: sign(null, Buffer.from(payload), key).toString('hex') })
if (Buffer.byteLength(envelope) > 1024 * 1024) throw Error('Manifest exceeds launcher size limit')
process.stdout.write(envelope)
