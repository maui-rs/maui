// Run against the exported counter, including the generated page and its WXML.
// Test tools live outside the application and never enter its package.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const root = path.resolve(process.argv[2])
const moduleBytes = require('./wasm.cjs')(root)
const binary = new WebAssembly.Module(moduleBytes)
const form = process.argv[3] === 'form'
function checkCompilers() {
  const { execFileSync } = require('node:child_process')
  const { MAUI_WXML_COMPILER, MAUI_WXSS_COMPILER } = process.env
  if (!MAUI_WXML_COMPILER || !MAUI_WXSS_COMPILER) return
  const files = (ext) =>
    fs
      .readdirSync(root, { recursive: true })
      .filter((f) => f.endsWith(ext))
      .map((f) => './' + f)
  const options = { cwd: root, encoding: 'utf8', maxBuffer: 8 * 1024 * 1024 }
  assert(execFileSync(MAUI_WXML_COMPILER, files('.wxml'), options).length > 0)
  for (const style of files('.wxss')) {
    // Only custom components have selector restrictions. A page may style page itself.
    const config = JSON.parse(fs.readFileSync(path.join(root, style.replace(/\.wxss$/, '.json')), 'utf8'))
    const args = config.component ? ['-pc', '1', style] : [style]
    const output = execFileSync(MAUI_WXSS_COMPILER, args, options)
    assert(output.length > 0)
    assert(!output.includes('Some selectors are not allowed'), 'invalid selectors in ' + style)
  }
}

async function run() {
  checkCompilers()
  let spec, wasm, navigation, host
  global.Page = (page) => {
    spec = page
  }
  global.wx = {
    getAppBaseInfo: () => ({ SDKVersion: '3.7.1' }),
    getWindowInfo: () => ({ windowWidth: 360, windowHeight: 640, pixelRatio: 2 }),
    getRandomValues: ({ length, success }) =>
      success({ randomValues: require('node:crypto').randomBytes(length) }),
    navigateTo(options) {
      navigation = options.url
      options.success()
    },
    navigateBack(options) {
      navigation = 'back'
      options.success()
    },
  }
  const listeners = new Map()
  for (const name of ['AppShow', 'AppHide', 'ThemeChange', 'KeyboardHeightChange', 'MemoryWarning']) {
    wx['on' + name] = (fn) => listeners.set(name, fn)
    wx['off' + name] = (fn) => { assert.equal(fn, listeners.get(name)); listeners.delete(name) }
  }
  global.WXWebAssembly = {
    async instantiate(file, imports) {
      assert.deepEqual(require('./wasm.cjs')(root, file), moduleBytes)
      const instance = new WebAssembly.Instance(binary, imports)
      host = imports.maui
      wasm = instance.exports
      return { instance }
    },
  }
  require(path.join(root, 'pages/index/index.js'))
  const page = {
    ...spec,
    data: { ...spec.data },
    setData(patch, done) {
      Object.assign(this.data, patch)
      done?.()
    },
  }
  const label = () => {
    assert(!page.data.mauiError, page.data.mauiError)
    const f = new Float32Array(wasm.memory.buffer, wasm.maui_instances(), wasm.maui_count() * 16)
    let s = ''
    for (let i = 8; i < f.length; i += 16) if (f[i] >= 0) s += String.fromCodePoint(f[i])
    return s
  }
  function tap(clientX, clientY) {
    const touch = { identifier: 1, clientX, clientY }
    page.onMauiStart({ touches: [touch] })
    page.onMauiEnd({ changedTouches: [touch] })
  }
  await page.onLoad({})
  assert.equal(listeners.size, 5)

  // The host reads a UTF-16 family name and a separate byte slice from Wasm.
  const ptr = wasm.maui_input(6)
  new Uint16Array(wasm.memory.buffer, ptr, 4).set([77, 65, 85, 73])
  new Uint8Array(wasm.memory.buffer, ptr + 8, 4).set([0, 1, 0, 0])
  assert.equal(host.install_font(ptr, 4, ptr + 8, 4, 400, 0), 0)
  wx.arrayBufferToBase64 = (buffer) => Buffer.from(buffer).toString('base64')
  let font
  wx.loadFontFace = (options) => { font = options }
  assert.equal(host.install_font(ptr, 4, ptr + 8, 4, 700, 1), 1)
  assert.equal(font.family, 'MAUI')
  assert.equal(font.source, 'url("data:font/ttf;base64,AAEAAA==")')
  assert.deepEqual(font.desc, { weight: '700', style: 'italic' })
  assert.deepEqual(font.scopes, ['native', 'webview'])
  font.success()
  await new Promise(setImmediate)
  delete wx.loadFontFace
  delete wx.arrayBufferToBase64

  listeners.get('AppHide')()
  listeners.get('AppShow')()
  listeners.get('MemoryWarning')()
  listeners.get('ThemeChange')({ theme: 'dark' })
  listeners.get('KeyboardHeightChange')({ height: 0 })
  if (form) {
    assert.match(label(), /NameOffDetails/)
    tap(36, 24)
    assert.equal(page.data.editors[0].text, '')
    const currentTarget = { dataset: { session: page.data.editors[0].session } }
    page.onMauiEdit({ currentTarget, detail: { value: '中文🐬' } })
    assert.match(label(), /中文🐬/)
    page.onMauiEdit({ currentTarget, detail: { value: '中🐬文', cursor: 3 } })
    assert.match(label(), /中🐬文/)
    assert.equal(page.data.editors[0].start, 3)
    page.onMauiBlur({ currentTarget })
    assert.deepEqual(page.data.editors, [])
    page.onMauiEdit({ currentTarget, detail: { value: 'late' } })
    assert.match(label(), /中🐬文/)
    tap(36, 72)
    assert.match(label(), /OnDetails/)
    tap(36, 120)
    await new Promise(setImmediate)
    assert.equal(navigation, '/catalog/detail/index?name=MAUI')
    assert.match(label(), /truetrue/)
    assert(label().includes('Related0') && !label().includes('Related9999'))
    page.onUnload()
    page.route = 'catalog/detail/index'
    await page.onLoad({ name: 'MAUI' })
    assert.match(label(), /MAUIOffBack/)
    tap(36, 120)
    await new Promise(setImmediate)
    assert.equal(navigation, 'back')
  } else {
    assert.equal(label(), 'MAUI+0')
    tap(5, 6)
    assert.equal(label(), 'MAUI+0')
    tap(180, 320)
    assert.equal(label(), 'MAUI+1')
    page.onResize({ size: { windowWidth: 640, windowHeight: 360 } })
    tap(320, 180)
    assert.equal(label(), 'MAUI+2')
    const button = page.data.semantics.find((node) => node.role === 'button')
    assert(button && button.click && button.label.includes('2'))
    page.onMauiAction({ currentTarget: { dataset: { node: button.id } } })
    assert.equal(label(), 'MAUI+3')
  }
  page.onUnload()
  assert.equal(listeners.size, 0)
  console.log('passed', form ? 'form / keyboard / virtual list / navigation' : 'counter / resize / touch')
}
run().catch((error) => {
  console.error(error)
  process.exitCode = 1
})
