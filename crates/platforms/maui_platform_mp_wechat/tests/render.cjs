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
  let spec, wasm, navigation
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
  global.WXWebAssembly = {
    async instantiate(file, imports) {
      assert.deepEqual(require('./wasm.cjs')(root, file), moduleBytes)
      const instance = new WebAssembly.Instance(binary, imports)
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
  if (form) {
    assert.match(label(), /NameOffDetails/)
    tap(36, 24)
    assert.equal(page.data.keyboard, '')
    page.onMauiEdit({ detail: { value: '中文🐬' } })
    assert.match(label(), /中文🐬/)
    page.onMauiBlur()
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
  }
  page.onUnload()
  console.log('passed', form ? 'form / keyboard / virtual list / navigation' : 'counter / resize / touch')
}
run().catch((error) => {
  console.error(error)
  process.exitCode = 1
})
