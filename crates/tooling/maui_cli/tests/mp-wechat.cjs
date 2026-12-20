const assert = require('node:assert/strict')
const fs = require('node:fs')
assert.equal(require('./project.config.json').libVersion, '3.7.1')
const mod = new WebAssembly.Module(fs.readFileSync('maui/app.wasm'))
assert(
  WebAssembly.Module.imports(mod).every((i) => i.module === 'wasi_snapshot_preview1' || i.module === 'maui'),
)
assert(!WebAssembly.Module.exports(mod).some((x) => x.kind === 'global'))
const windows = []
global.WXWebAssembly = {
  async instantiate(path, imports) {
    assert.equal(path, 'maui/app.wasm')
    const instance = new WebAssembly.Instance(mod, imports)
    windows.push(instance.exports)
    return { instance }
  },
}
let spec
global.Page = (options) => {
  spec = options
}
let sdk = '3.7.0'
const downloads = []
const writes = []
const reads = []
global.wx = {
  setClipboardData(options) { writes.push(options) },
  getClipboardData(options) { reads.push(options) },
  request(options) {
    const task = { ...options, abort() { this.aborted = true }, onHeadersReceived(cb) { this.headers = cb } }
    downloads.push(task)
    return task
  },
  getRandomValues: ({ length, success }) =>
    success({ randomValues: require('node:crypto').randomBytes(length) }),
  getAppBaseInfo: () => ({ SDKVersion: sdk }),
  getWindowInfo: () => ({ windowWidth: 375, windowHeight: 680 }),
}
require('./pages/index/index')
function page() {
  return {
    ...spec,
    data: {},
    patches: [],
    setData(data, done) {
      this.patches.push(data)
      done?.()
    },
  }
}
;(async () => {
  const unsupported = page()
  await unsupported.onLoad({})
  assert.match(unsupported.patches[0].mauiError, /3[.]7[.]1/)
  sdk = '3.7.1'
  const exports = await require('./maui/wasi').instantiate('maui/app.wasm')
  const address = exports.maui_input(1)
  new Uint16Array(exports.memory.buffer, address, 1)[0] = 0x7b
  const diagnostic = exports.maui_event(1, 375, 680)
  assert(diagnostic < 0)
  assert.equal(
    String.fromCharCode(...new Uint16Array(exports.memory.buffer, exports.maui_output(), -diagnostic)),
    'invalid host JSON',
  )
  const first = page()
  const second = page()
  const stale = page()
  const pending = stale.onLoad({})
  stale.onUnload()
  await pending
  assert.deepEqual(stale.patches, [])
  await Promise.all([first.onLoad({}), second.onLoad({})])
  const [one, two] = windows.slice(-2)
  assert.equal(downloads.length, 2)
  assert.equal(downloads[0].url, 'https://images.example/remote.png')
  assert.equal(downloads[0].responseType, 'arraybuffer')
  assert.equal(downloads[0].timeout, 60000)
  // A binary image larger than the plugin channel's JSON limit must reach its own page.
  const bytes = new Uint8Array(1024 * 1024)
  bytes.set(fs.readFileSync('../../assets/icon.png'))
  const before = one.maui_frame()
  downloads[0].success({ data: bytes.buffer, statusCode: 200 })
  assert(one.maui_frame() > before)
  assert(one.maui_texture(0))
  assert.equal(two.maui_texture(0), 0)
  const text = (page) => {
    const wasm = page === first ? one : two
    const data = new Float32Array(wasm.memory.buffer, wasm.maui_instances(), wasm.maui_count() * 16)
    let label = ''
    for (let i = 8; i < data.length; i += 16) if (data[i] >= 0) label += String.fromCodePoint(data[i])
    return label
  }
  const tap = (page) => {
    const touch = { identifier: 1, clientX: 187, clientY: 340 }
    page.onMauiStart({ touches: [touch] })
    page.onMauiEnd({ changedTouches: [touch] })
  }
  assert.equal(text(first), '共享界面🐬0')
  tap(first)
  assert.equal(text(first), '共享界面🐬7')
  assert.equal(writes.length, 1)
  assert.equal(writes[0].data, 'MAUI 🐬')
  assert.equal(reads.length, 0)
  writes[0].success()
  await new Promise(setImmediate)
  assert.equal(reads.length, 1)
  reads[0].success({data: '粘贴 🐬'})
  await new Promise(setImmediate)
  assert.equal(text(first), '共享界面🐬70')
  tap(first)
  assert.equal(text(first), '共享界面🐬77')
  assert.equal(text(second), '共享界面🐬0')
  tap(second)
  assert.equal(text(second), '共享界面🐬7')
  first.onUnload()
  const count = first.patches.length
  tap(first)
  assert.equal(first.patches.length, count)
  assert.equal(writes.length, 2)
  second.onUnload()
  writes[1].success()
  await new Promise(setImmediate)
  assert.equal(reads.length, 1)
  assert(downloads[1].aborted)
  downloads[1].success({ data: bytes.buffer, statusCode: 200 })
  assert.equal(two.maui_texture(0), 0)
  const failed = page()
  await failed.onLoad({})
  downloads[2].fail({ errMsg: 'offline' })
  assert(!failed.patches.some(patch => patch.mauiError))
  failed.onUnload()
  const oversized = page()
  await oversized.onLoad({})
  downloads[3].headers({ header: { 'Content-Length': 40 * 1024 * 1024 } })
  assert(downloads[3].aborted)
  assert(!oversized.patches.some(patch => patch.mauiError))
  oversized.onUnload()
})().catch((error) => {
  console.error(error)
  process.exitCode = 1
})
