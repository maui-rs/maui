// CHROME_BINARY=... node webgl.cjs <export> [webgl2|webgl] [graphics]
// Run the generated app in a real WebGL context. The page lifecycle and
// canvas query stand in for WeChat, not the GL driver, font engine or Wasm.
const { spawnSync } = require('node:child_process')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const { pathToFileURL } = require('node:url')
const root = path.resolve(process.argv[2])
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'maui-gl-'))

async function exercise() {
  const check = (condition, message) => {
    if (!condition) throw new Error(message)
  }
  let page, metrics, canvas
  const patches = []
  globalThis.Page = (spec) => {
    page = {
      ...spec,
      setData(patch, done) {
        patches.push(patch)
        Object.assign(this.data, patch)
        if (done) done()
      },
    }
  }
  globalThis.wx = {
    getAppBaseInfo: () => ({ SDKVersion: '3.7.1' }),
    getWindowInfo: () => metrics,
    getRandomValues: ({ length, success }) =>
      success({ randomValues: crypto.getRandomValues(new Uint8Array(length)) }),
    createOffscreenCanvas: ({ width, height }) => new OffscreenCanvas(width, height),
  }
  const modules = {}
  function load(name) {
    if (modules[name]) return modules[name].exports
    const module = (modules[name] = { exports: {} })
    const require = (id) => load(id === '../../plugins/index' ? 'plugins' : id.split('/').pop())
    new Function('module', 'require', sources[name])(module, require)
    return module.exports
  }
  const binary = new WebAssembly.Module(Uint8Array.from(atob(wasm64), (c) => c.charCodeAt(0)))
  globalThis.WXWebAssembly = {
    instantiate: async (_, imports) => ({ instance: new WebAssembly.Instance(binary, imports) }),
  }
  load('index')
  page.createSelectorQuery = () => ({
    select(id) {
      check(id === '#maui-canvas' || id === '#maui-2d', id)
      this.id = id
      return this
    },
    node() {
      return this
    },
    exec(callback) {
      callback([{ node: this.id === '#maui-2d' ? backup : canvas }])
    },
  })
  metrics = { windowWidth: 320, windowHeight: 480, pixelRatio: 2 }
  canvas = document.createElement('canvas')
  const backup = document.createElement('canvas')
  const gl = canvas.getContext(mode)
  check(gl, 'WebGL required')
  let uploads = 0
  const upload = gl.texSubImage2D.bind(gl)
  gl.texSubImage2D = (...args) => {
    uploads++
    return upload(...args)
  }
  if (mode === 'webgl' && graphics) {
    const ext = gl.getExtension.bind(gl)
    gl.getExtension = (name) => (name === 'ANGLE_instanced_arrays' ? null : ext(name))
  }
  const loading = page.onLoad({})
  page.onReady()
  await loading
  // Only accessibility peers cross setData. Pixels stay on the GPU.
  function checkCanvas(count) {
    check(uploads > 0 && !page.data.canvas2d && !page.data.mauiError, 'did not use WebGL')
    check(patches.every((p) => Object.keys(p).length === 1 && Array.isArray(p.semantics)),
      'unexpected canvas update ' + JSON.stringify(patches))
    if (!graphics) {
      const button = page.data.semantics.find((node) => node.role === 'button')
      check(button && button.label === 'MAUI + ' + count, 'stale button semantics')
    }
  }
  checkCanvas(0)
  const first = uploads
  check(canvas.width === 640 && canvas.height === 960, 'pixel ratio')
  const pixels = new Uint8Array(canvas.width * canvas.height * 4)
  gl.readPixels(0, 0, canvas.width, canvas.height, gl.RGBA, gl.UNSIGNED_BYTE, pixels)
  if (graphics) {
    const verify = (pixel, backend) => {
      function expect(x, y, test, name) {
        const c = pixel(x, y)
        check(test(...c), backend + ' ' + name + ' at ' + [x, y] + ' got ' + c)
      }
      const white = (r, g, b) => Math.min(r, g, b) > 245
      const blue = (r, g, b) => b > 200 && r < 52
      expect(84, 36, (r, g, b) => r > 110 && r < 145 && g < 10 && b > 115, 'sRGB')
      expect(236, 36, (r, g, b) => r > 115 && g > 40 && b > 140, 'Oklab')
      expect(18, 82, white, 'empty checker cell')
      expect(26, 82, blue, 'filled checker cell')
      expect(170, 86, blue, 'slash')
      expect(170, 82, white, 'slash gap')
      expect(23, 180, (r, g, b) => r > 200 && g < 30, 'gradient path')
      expect(61, 180, white, 'even-odd hole')
      expect(161, 184, blue, 'cubic stroke')
      expect(264, 203, (r, g, b) => g > 110 && r < 32 && b < 140, 'tinted SVG')
      expect(224, 218, white, 'translated SVG')
      expect(34, 256, (r, g, b) => r > 210 && g < 90 && b < 30, 'BGRA image')
      expect(16, 240, white, 'rounded image')
      expect(144, 264, (r, g, b) => r === g && g === b && r < 200, 'grayscale')
      expect(300, 260, blue, 'right border')
      expect(209, 265, (r, g, b) => r > 190 && b > 230, 'no left border')
      expect(252, 317, (r, g, b) => r < 240 && b > g, 'blur outside shape')
      expect(240, 336, (r, g, b) => r < 236 && b > r, 'inset shadow')
      const row = (x, y) => blue(...pixel(x, y))
      const dashes = Array.from({ length: 110 }, (_, i) => row(i + 40, 372)).filter(Boolean).length
      check(dashes > 15 && dashes < 100, backend + ' dashes and gaps')
      check(Array.from({ length: 12 }, (_, i) => row(38, 348 + i)).some(Boolean), backend + ' wavy line')
    }
    verify(
      (x, y) =>
        Array.from(
          pixels.subarray(
            ((canvas.height - 1 - y * 2) * canvas.width + x * 2) * 4,
            ((canvas.height - 1 - y * 2) * canvas.width + x * 2) * 4 + 4,
          ),
        ),
      mode,
    )
    canvas.dispatchEvent(new Event('webglcontextlost'))
    check(page.data.canvas2d && !page.data.mauiError, '2D fallback ' + page.data.mauiError)
    const ctx = backup.getContext('2d')
    verify((x, y) => Array.from(ctx.getImageData(x * 2, y * 2, 1, 1).data), 'Canvas 2D')
    page.onUnload()
    return 'passed ' + mode + ' and Canvas 2D, graphics'
  }
  const colors = new Set()
  let blue = 0,
    white = 0
  for (let i = 0; i < pixels.length; i += 4) {
    const rgb = (pixels[i] << 16) | (pixels[i + 1] << 8) | pixels[i + 2]
    colors.add(rgb)
    if (rgb === 0x165de8) blue++
    if (rgb === 0xffffff) white++
  }
  check(colors.has(0xf4f6fb) && blue > 5000 && white > 25, 'missing background, button or label')
  const touch = (x, y) => ({ identifier: 1, x, y })
  const tap = (x, y) => {
    page.onMauiStart({ touches: [touch(x, y)] })
    page.onMauiEnd({ changedTouches: [touch(x, y)] })
  }
  tap(1, 1)
  page.onMauiStart({ touches: [touch(160, 240)] })
  page.onMauiMove({ touches: [touch(160, 210)] })
  page.onMauiEnd({ changedTouches: [touch(160, 240)] })
  // The drag can start a fling, depending on how far apart the samples were.
  // Stop any momentum outside the button before testing a fresh tap.
  tap(1, 1)
  check(uploads === first, 'miss or drag triggered an action')
  tap(160, 240)
  check(uploads === first + 1, 'missing new glyph after tap')
  checkCanvas(1)
  metrics = { windowWidth: 480, windowHeight: 320, pixelRatio: 2 }
  page.onResize({ size: metrics })
  check(canvas.width === 960 && canvas.height === 640 && uploads === first + 1, 'resize and atlas reuse')
  tap(240, 160)
  check(uploads === first + 2, 'resized hit test')
  canvas.dispatchEvent(new Event('webglcontextlost'))
  check(page.data.canvas2d && !page.data.mauiError, 'did not recover after context loss')
  const ctx = backup.getContext('2d')
  const color = ctx.getImageData(0, 0, 1, 1).data
  check(color[0] === 244 && color[1] === 246 && color[2] === 251, 'empty fallback frame')
  const before = backup.toDataURL()
  tap(240, 160)
  check(before !== backup.toDataURL(), 'fallback frames no longer respond')
  page.onUnload()
  return 'passed ' + mode + ' and Canvas 2D, ' + blue + ' button pixels and ' + white + ' text pixels'
}

try {
  const sources = Object.fromEntries(
    Object.entries({
      index: 'pages/index/index',
      page: 'maui/page',
      wasi: 'maui/wasi',
      webgl: 'maui/webgl',
      plugins: 'plugins/index',
    }).map(([key, name]) => [key, fs.readFileSync(path.join(root, name + '.js'), 'utf8')]),
  )
  const wasm = require('./wasm.cjs')(root).toString('base64')
  const file = path.join(tmp, 'test.html')
  const code =
    'const graphics=' +
    (process.argv[4] === 'graphics') +
    ',mode=' +
    JSON.stringify(process.argv[3] || 'webgl2') +
    ', sources=' +
    JSON.stringify(sources) +
    ', wasm64=' +
    JSON.stringify(wasm) +
    ';(' +
    exercise +
    ')().then(result=>document.body.textContent=result, e=>document.body.textContent=e.stack)'
  fs.writeFileSync(
    file,
    '<!doctype html><body><script>' + code.replaceAll('</script', '<\\/script') + '</script>',
  )
  const out = spawnSync(
    process.env.CHROME_BINARY,
    [
      '--headless',
      '--use-gl=angle',
      '--use-angle=swiftshader',
      '--enable-unsafe-swiftshader',
      '--use-mock-keychain',
      '--disable-background-networking',
      '--no-first-run',
      '--user-data-dir=' + tmp,
      '--dump-dom',
      pathToFileURL(file).href,
    ],
    { encoding: 'utf8', timeout: 30000 },
  )
  if (out.status !== 0 || !out.stdout.includes('<body>passed ')) {
    throw new Error(
      (out.error || '') + (out.stdout || '').slice(0, 650) + (out.stderr || '').slice(-650),
    )
  }
  console.log(out.stdout.trim())
} finally {
  fs.rmSync(tmp, { recursive: true, force: true })
}
