// Each open page has a separate instance, including pages on the navigation stack.
const { instantiate } = require('./wasi')
const { createRenderer, createCanvas2D } = require('./webgl')
const sessions = new WeakMap()
const minimum = '__MAUI_MINIMUM__'

function supported(version) {
  const current = String(version).split('.').map(Number)
  const required = minimum.split('.').map(Number)
  for (let i = 0; i < required.length; i++) {
    const part = current[i] || 0
    if (part !== required[i]) return part > required[i]
  }
  return true
}
const LOAD = 1,
  SHOW = 2,
  HIDE = 3,
  RESIZE = 4,
  TICK = 5,
  RESOLVE = 6,
  REJECT = 7,
  UNLOAD = 8
const PRESS = 9,
  MOVE = 10,
  RELEASE = 11,
  CANCEL = 12,
  EDIT = 13,
  BLUR = 14,
  DOWNLOAD = 15,
  DOWNLOAD_FAILED = 16,
  CLIPBOARD = 17

function release(state) {
  if (state.timer !== undefined) clearTimeout(state.timer)
  if (state.detach) state.detach()
  state.detach = null
  if (state.renderer) state.renderer.dispose()
  state.renderer = null
}

function fallback(page, state, error) {
  if (!state || sessions.get(page) !== state) return
  if (state.canvas2d) return failure(page, state, error)
  release(state)
  state.canvas2d = true
  state.queried = null
  state.presented = undefined
  console.warn('MAUI switching to Canvas 2D', String((error && error.message) || error))
  // A canvas cannot change its context type. Replace only that host node,
  // keeping the same window, input handlers, task queue and Wasm instance.
  page.setData({ canvas2d: true }, () => {
    if (sessions.get(page) === state) mount(page, state)
  })
}

function present(page, state) {
  if (!state.wasm || state.visible === false || sessions.get(page) !== state) return
  if (state.timer !== undefined) clearTimeout(state.timer)
  if (state.renderer && state.presented !== state.wasm.maui_frame()) {
    const { windowWidth, windowHeight, pixelRatio } = state.size
    try {
      state.renderer.draw(state.wasm, windowWidth, windowHeight, pixelRatio || 1)
      state.presented = state.wasm.maui_frame()
    } catch (e) {
      return fallback(page, state, e)
    }
  }
  const delay = state.wasm.maui_wake()
  if (delay >= 0) state.timer = setTimeout(() => dispatch(page, state, TICK), delay || 16)
}

// onReady and Wasm compilation can complete in either order.
function mount(page, state) {
  if (!state || !state.ready || !state.wasm || state.queried) return
  const request = (state.queried = {})
  try {
    const query = page.createSelectorQuery
      ? page.createSelectorQuery()
      : wx.createSelectorQuery().in(page)
    query
      .select(state.canvas2d ? '#maui-2d' : '#maui-canvas')
      .node()
      .exec((result) => {
        if (sessions.get(page) !== state || state.queried !== request) return
        try {
          const node = result && result[0] && result[0].node
          if (!node) throw new Error('Missing MAUI canvas')
          const makeSurface = () => wx.createOffscreenCanvas({ type: '2d', width: 256, height: 64 })
          state.renderer = state.canvas2d
            ? createCanvas2D(node, makeSurface)
            : createRenderer(node, makeSurface)
          if (!state.canvas2d && node.addEventListener && node.removeEventListener) {
            const lost = () => fallback(page, state, 'WebGL context lost')
            node.addEventListener('webglcontextlost', lost)
            state.detach = () => node.removeEventListener('webglcontextlost', lost)
          }
          present(page, state)
        } catch (error) {
          fallback(page, state, error)
        }
      })
  } catch (error) {
    fallback(page, state, error)
  }
}

function teardown(state) {
  release(state)
  for (const task of state.downloads.values()) if (task) task.abort()
  state.downloads.clear()
  for (const instance of state.instances.values()) {
    if (instance && typeof instance.dispose === 'function') {
      try {
        instance.dispose()
      } catch (error) {
        console.warn('MAUI plugin cleanup', error)
      }
    }
  }
  state.instances.clear()
}

function failure(page, state, error) {
  if (sessions.get(page) !== state) return
  sessions.delete(page)
  teardown(state)
  console.error('MAUI page', error)
  page.setData({ mauiError: String(error.message || error) })
}

// Keep binary payloads out of the JSON channel used for plugins and navigation.
function transferClipboard(page, state, { id, text }) {
  const write = typeof text === 'string'
  state.clipboard = id
  // A mock or an older host can complete synchronously. Finish applying the
  // current Wasm packet before delivering a reply.
  const reply = (status, data = null) => Promise.resolve().then(() => {
    if (sessions.get(page) !== state || state.clipboard !== id) return
    state.clipboard = null
    dispatch(page, state, CLIPBOARD, id, status, data)
  })
  const fail = (error) => reply(/deny|denied|permission|auth|cancel/i.test(error && error.errMsg) ? 2 : 4)
  try {
    if (write) {
      if (!wx.setClipboardData) return reply(1)
      wx.setClipboardData({ data: text, success: () => reply(0), fail })
    } else {
      if (!wx.getClipboardData) return reply(1)
      wx.getClipboardData({
        success: ({ data }) => {
          if (typeof data !== 'string' || JSON.stringify(data).length > 524288) return reply(3)
          reply(0, data)
        },
        fail,
      })
    }
  } catch (error) {
    fail(error)
  }
}

function download(page, state, command) {
  const tasks = state.downloads
  if (command.cancel) {
    const task = tasks.get(command.cancel)
    tasks.delete(command.cancel)
    if (task) task.abort()
    return
  }
  const { id, url, timeout, limit } = command
  const active = () => sessions.get(page) === state && tasks.has(id)
  const fail = (error) => {
    if (!active()) return
    tasks.delete(id)
    dispatch(page, state, DOWNLOAD_FAILED, id, 0, String(error.errMsg || error).slice(0, 1024))
  }
  // A host can invoke callbacks synchronously. Install the task before handling them.
  tasks.set(id, null)
  try {
    const request = wx.request({
      url, timeout, method: 'GET', responseType: 'arraybuffer', dataType: 'other',
      success: ({ data, statusCode }) => {
        if (!active()) return
        if (!(data instanceof ArrayBuffer)) return fail('Expected a binary response')
        if (data.byteLength > limit) return fail('Response too large')
        const offset = state.wasm.maui_download(id, data.byteLength)
        if (!offset) return fail('Response buffer unavailable')
        new Uint8Array(state.wasm.memory.buffer, offset, data.byteLength).set(new Uint8Array(data))
        tasks.delete(id)
        dispatch(page, state, DOWNLOAD, id, statusCode)
      },
      fail,
    })
    if (!active()) return
    tasks.set(id, request)
    if (request.onHeadersReceived) {
      request.onHeadersReceived(({ header }) => {
        if (active() && Number(header['Content-Length'] || header['content-length']) > limit) {
          fail('Response too large')
          request.abort()
        }
      })
    }
  } catch (error) {
    fail(error)
  }
}

function invoke(page, state, call) {
  Promise.resolve()
    .then(() => {
      if (sessions.get(page) !== state) return
      if (call.navigation) {
        return new Promise((resolve, reject) => {
          const options = Object.assign({}, call.options, {
            success: () => resolve(null),
            fail: (error) => reject(new Error((error && error.errMsg) || call.navigation)),
          })
          switch (call.navigation) {
            case 'navigateTo':
              return wx.navigateTo(options)
            case 'redirectTo':
              return wx.redirectTo(options)
            case 'navigateBack':
              return wx.navigateBack(options)
            case 'switchTab':
              return wx.switchTab(options)
            case 'reLaunch':
              return wx.reLaunch(options)
            default:
              reject(new Error('Unknown navigation operation'))
          }
        })
      }
      const key = 'plugin_' + call.plugin.replace(/[-.]/g, '_')
      let plugin = state.plugins[key]
      if (plugin && typeof plugin.createPagePlugin === 'function') {
        if (!state.instances.has(key)) state.instances.set(key, plugin.createPagePlugin(page))
        plugin = state.instances.get(key)
        if (call.name === 'dispose') throw new Error('Reserved plugin lifecycle method')
      }
      if (
        !plugin ||
        !Object.prototype.hasOwnProperty.call(plugin, call.name) ||
        typeof plugin[call.name] !== 'function'
      ) {
        throw new Error('Unknown MAUI method ' + call.plugin + '.' + call.name)
      }
      return plugin[call.name](...call.args)
    })
    .then(
      (result) => dispatch(page, state, RESOLVE, call.id, 0, result === undefined ? null : result),
      (error) => dispatch(page, state, REJECT, call.id, 0, String((error && error.message) || error)),
    )
}

function applyPacket(page, state, result) {
  const wasm = state.wasm
  const length = Math.abs(result)
  if (length === 0) return
  // Reacquire the buffer after every call that can grow Wasm memory.
  const offset = wasm.maui_output()
  if (!offset) throw new Error('MAUI page unavailable')
  const units = new Uint16Array(wasm.memory.buffer, offset, length)
  let json = ''
  for (let i = 0; i < length; i += 4096) {
    json += String.fromCharCode.apply(null, units.subarray(i, i + 4096))
  }
  if (result < 0) throw new Error(json)
  const packet = JSON.parse(json)
  if (packet.keyboard !== state.keyboard) {
    state.keyboard = packet.keyboard
    page.setData({ keyboard: packet.keyboard })
  }
  for (const call of packet.calls) invoke(page, state, call)
  if (packet.clipboard) transferClipboard(page, state, packet.clipboard)
  for (const command of packet.downloads) download(page, state, command)
}

function dispatch(page, state, kind, a = 0, b = 0, value) {
  if (!state || sessions.get(page) !== state || !state.wasm) return
  const wasm = state.wasm
  try {
    if (value !== undefined) {
      let input
      try {
        input = JSON.stringify(value)
        if (typeof input !== 'string' || input.length > 524288) throw new Error('Invalid MAUI input')
      } catch (error) {
        if (kind !== RESOLVE && kind !== REJECT) throw error
        kind = REJECT
        input = JSON.stringify('MAUI plugin reply is too large or cannot be serialized')
      }
      const ptr = wasm.maui_input(input.length)
      if (!ptr) throw new Error('MAUI input too large')
      const units = new Uint16Array(wasm.memory.buffer, ptr, input.length)
      for (let i = 0; i < input.length; i++) units[i] = input.charCodeAt(i)
    }
    const result = wasm.maui_event(kind, a, b)
    applyPacket(page, state, result)
    present(page, state)
  } catch (error) {
    failure(page, state, error)
  }
}

function visibility(page, visible) {
  const state = sessions.get(page)
  if (!state) return
  state.visible = visible
  dispatch(page, state, visible ? SHOW : HIDE)
}

function touchPoint(touch) {
  if (!touch) return null
  const x = touch.x === undefined ? touch.clientX : touch.x
  const y = touch.y === undefined ? touch.clientY : touch.y
  if (!Number.isFinite(x) || !Number.isFinite(y) || x < 0 || y < 0) return null
  return { id: touch.identifier, x, y }
}

function sendTouch(page, signal, touch) {
  const state = sessions.get(page)
  if (!state || !state.wasm) return
  const p = touchPoint(touch)
  if (signal === PRESS) state.touch = p
  if (!state.touch) return
  if (!p || p.id !== state.touch.id) signal = CANCEL
  const { x, y } = p || state.touch
  if (signal === CANCEL || signal === RELEASE) state.touch = null
  dispatch(page, state, signal, Math.round(x * 64), Math.round(y * 64))
}

function createPage(plugins = {}) {
  return {
    data: { canvas2d: false, keyboard: null, mauiError: '' },
    async onLoad(query) {
      const state = { plugins, downloads: new Map(), instances: new Map(), keyboard: null, visible: null, canvas2d: false }
      sessions.set(this, state)
      try {
        const info = wx.getAppBaseInfo ? wx.getAppBaseInfo() : wx.getSystemInfoSync()
        if (!supported(info.SDKVersion))
          throw new Error('MAUI requires WeChat base library ' + minimum + '+')
        if (typeof WXWebAssembly === 'undefined') throw new Error('WXWebAssembly unavailable')
        const wasm = await instantiate('maui/__MAUI_WASM__')
        if (sessions.get(this) !== state) return
        state.wasm = wasm
        state.size = Object.assign({}, wx.getWindowInfo(), state.size)
        dispatch(this, state, LOAD, state.size.windowWidth, state.size.windowHeight, {
          route: this.route || '',
          query: query || {},
          scale: state.size.pixelRatio || 1,
        })
        if (state.visible !== null) visibility(this, state.visible)
        if (sessions.get(this) === state) mount(this, state)
      } catch (error) {
        failure(this, state, error)
      }
    },
    onReady() {
      const state = sessions.get(this)
      if (state) {
        state.ready = true
        mount(this, state)
      }
    },
    onMauiCanvasError(e) {
      fallback(this, sessions.get(this), e.detail && e.detail.errMsg)
    },
    onMauiStart(e) {
      sendTouch(this, PRESS, e.touches[0])
    },
    onMauiMove(e) {
      sendTouch(this, MOVE, e.touches[0])
    },
    onMauiEnd(e) {
      sendTouch(this, RELEASE, e.changedTouches[0])
    },
    onMauiCancel() {
      sendTouch(this, CANCEL)
    },
    onMauiEdit(e) {
      dispatch(this, sessions.get(this), EDIT, 0, 0, e.detail.value)
    },
    onMauiBlur() {
      dispatch(this, sessions.get(this), BLUR)
    },
    onShow() {
      visibility(this, true)
    },
    onHide() {
      this.onMauiCancel()
      const state = sessions.get(this)
      if (state) {
        state.clipboard = null
        clearTimeout(state.timer)
      }
      visibility(this, false)
    },
    onResize({ size }) {
      const state = sessions.get(this)
      if (!state) return
      this.onMauiCancel()
      state.size = Object.assign({}, wx.getWindowInfo(), size)
      dispatch(this, state, RESIZE, size.windowWidth, size.windowHeight, state.size.pixelRatio || 1)
    },
    onUnload() {
      const state = sessions.get(this)
      sessions.delete(this)
      if (state) teardown(state)
      if (state && state.wasm) state.wasm.maui_event(UNLOAD, 0, 0)
    },
  }
}
module.exports = { createPage }
