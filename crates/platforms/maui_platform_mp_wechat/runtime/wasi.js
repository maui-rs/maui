// WASI Preview 1 host for a single reactor. The import allowlist in
// maui_build rejects unsupported system calls before the package is published.
async function instantiate(path, fontsChanged = () => {}) {
  let fontRevision = 0
  let memory, context, random, pending
  const clock = typeof wx.getPerformance === 'function' ? wx.getPerformance() : null
  const view = () => new DataView(memory.buffer)
  const bytes = (ptr, len) => new Uint8Array(memory.buffer, ptr, len)
  const badfd = () => 8
  // wx.getRandomValues is asynchronous. Never substitute Math.random or
  // reuse consumed bytes when a synchronous WASI request cannot be served.
  function refill() {
    if (pending || typeof wx.getRandomValues !== 'function') return pending
    pending = new Promise((resolve) =>
      wx.getRandomValues({
        length: 1024,
        success({ randomValues }) {
          const incoming = new Uint8Array(randomValues)
          const buf = new Uint8Array((random ? random.length : 0) + incoming.length)
          if (random) buf.set(random)
          buf.set(incoming, buf.length - incoming.length)
          random = buf
          resolve()
        },
        fail() {
          resolve()
        },
      }),
    ).finally(() => {
      pending = null
    })
    return pending
  }
  await refill()
  if (!random || random.length === 0) throw new Error('wx.getRandomValues unavailable')
  const wasi = {
    random_get(ptr, len) {
      if (!random || len > random.length) return 6
      bytes(ptr, len).set(random.subarray(0, len))
      random.fill(0, 0, len)
      random = random.subarray(len)
      if (random.length < 512) refill()
      return 0
    },
    environ_sizes_get(count, size) {
      const data = view()
      data.setUint32(count, 0, true)
      data.setUint32(size, 0, true)
      return 0
    },
    environ_get: () => 0,
    clock_time_get(id, precision, ptr) {
      if (id !== 0 && id !== 1) return 28
      const ns = Math.floor((id === 1 && clock ? clock.now() : Date.now()) * 1000000)
      const data = view()
      data.setUint32(ptr, ns, true)
      data.setUint32(ptr + 4, Math.floor(ns / 4294967296), true)
      return 0
    },
    // There are no pre-opened directories or file descriptors in the page.
    fd_close: badfd,
    fd_fdstat_get: badfd,
    fd_filestat_get: badfd,
    fd_read: badfd,
    fd_readdir: badfd,
    fd_seek: badfd,
    fd_prestat_get: badfd,
    fd_prestat_dir_name: badfd,
    path_open: badfd,
    path_filestat_get: badfd,
    fd_write(fd, iov, count, out) {
      if (fd !== 1 && fd !== 2) return badfd()
      let n = 0,
        line = ''
      const data = view()
      for (let i = 0; i < count; i++, iov += 8) {
        const part = bytes(data.getUint32(iov, true), data.getUint32(iov + 4, true))
        n += part.length
        if (line.length < 4096)
          line += String.fromCharCode.apply(null, part.subarray(0, 4096 - line.length))
      }
      data.setUint32(out, n, true)
      if (line) console[fd === 1 ? 'log' : 'error'](line)
      return 0
    },
    proc_exit(code) {
      throw new Error('MAUI exited with status ' + code)
    },
    sched_yield: () => 0,
  }
  try {
    if (typeof wx.createOffscreenCanvas === 'function') {
      context = wx.createOffscreenCanvas({ type: '2d', width: 1, height: 1 }).getContext('2d')
    }
  } catch (_) {
    context = null
  }
  const fonts = new Map()
  const clusters = new Map()
  function readString(ptr, len) {
    const data = new Uint16Array(memory.buffer, ptr, len)
    let result = ''
    for (let i = 0; i < len; i += 4096)
      result += String.fromCharCode.apply(null, data.subarray(i, i + 4096))
    return result
  }
  function register_font(id, ptr, len, weight, style) {
    const families = readString(ptr, len)
      .split(',')
      .map((name) => {
        name = name.trim()
        if (!name || name === '.SystemUIFont') return 'sans-serif'
        if (/^(sans-serif|serif|monospace|cursive|fantasy|system-ui)$/.test(name)) return name
        return JSON.stringify(name)
      })
    if (!families.includes('sans-serif')) families.push('sans-serif')
    fonts.set(id, {
      prefix: (['', 'italic ', 'oblique '][style] || '') + (weight === 400 ? '' : weight + ' '),
      family: families.join(', '),
    })
  }
  function register_cluster(id, ptr, len) {
    clusters.set(id, readString(ptr, len))
  }
  function label(glyph, size, id) {
    const style = fonts.get(id)
    return {
      fontRevision,
      text: glyph <= 0x10ffff ? String.fromCodePoint(glyph) : clusters.get(glyph),
      font:
        (style ? style.prefix : '') + Math.max(1, size) + 'px ' + (style ? style.family : 'sans-serif'),
    }
  }
  function measure_vertical(id) {
    if (!context) return 0
    context.font = label(77, 100, id).font
    const m = context.measureText('Hg')
    const ascent = m.fontBoundingBoxAscent || m.actualBoundingBoxAscent
    const descent = m.fontBoundingBoxDescent || m.actualBoundingBoxDescent
    if (!(ascent > 0 && ascent < 300 && descent >= 0 && descent < 300)) return 0
    return (Math.round(ascent * 10) << 16) | Math.round(descent * 10)
  }
  function install_font(name, length, ptr, size, weight, italic) {
    if (!wx.loadFontFace || !wx.arrayBufferToBase64 || size > 16 * 1024 * 1024) return 0
    try {
      const family = readString(name, length)
      const source = bytes(ptr, size).slice()
      const format = source[0] === 79 && source[1] === 84 ? 'otf' : 'ttf'
      wx.loadFontFace({
        family,
        source: 'url("data:font/' + format + ';base64,' + wx.arrayBufferToBase64(source.buffer) + '")',
        desc: { weight: String(weight), style: italic ? 'italic' : 'normal' },
        scopes: ['native', 'webview'],
        success() {
          fontRevision++
          // Never re-enter a running Wasm dispatch from a host callback.
          Promise.resolve().then(fontsChanged)
        },
        fail(e) { console.warn('MAUI font load failed', family, e.errMsg) },
      })
      return 1
    } catch (_) { return 0 }
  }
  function measure(glyph, size, id) {
    if (!context) return -1
    const { text, font } = label(glyph, size, id)
    context.font = font
    return context.measureText(text).width
  }
  const { instance } = await WXWebAssembly.instantiate(path, {
    wasi_snapshot_preview1: wasi,
    maui: { measure, register_font, register_cluster, measure_vertical, install_font },
  })
  memory = instance.exports.memory
  instance.exports._initialize()
  const api = Object.create(instance.exports)
  api.label = label
  return api
}
module.exports = { instantiate }
