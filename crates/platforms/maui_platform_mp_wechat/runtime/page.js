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
  CLIPBOARD = 17,
  HOST = 18,
  TOUCH = 19,
  CONFIRM = 20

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
  for (const off of state.subscriptions.splice(0)) off()
  release(state)
  for (const task of state.downloads.values()) if (task) task.abort()
  state.downloads.clear()
  for (const id of state.requests.keys()) cancelPlugin(state, id)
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

function cancelPlugin(state, id) {
  const task = state.requests.get(id)
  state.requests.delete(id)
  if (task && typeof task.abort === 'function') {
    try {
      task.abort()
    } catch (error) {
      console.warn('MAUI plugin cancellation', error)
    }
  }
}

function pluginInput(wasm, id) {
  const length = wasm.maui_read_plugin(id)
  if (length < 0) throw new Error('Plugin request cancelled')
  try {
    return new Uint8Array(wasm.memory.buffer, wasm.maui_plugin_data(), length).slice().buffer
  } finally {
    wasm.maui_release_plugin()
  }
}

function invoke(page, state, call) {
  if (call.cancel) return cancelPlugin(state, call.cancel)
  state.requests.set(call.id, null)
  const active = () => sessions.get(page) === state && state.requests.has(call.id)
  Promise.resolve()
    .then(() => {
      if (!active()) return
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
        if (!state.instances.has(key)) {
          const emit = (topic, value) => {
            if (typeof topic !== 'string') throw new TypeError('Invalid plugin topic')
            dispatch(page, state, HOST, 0, 0, { type: 'plugin', plugin: call.plugin, topic, value })
          }
          state.instances.set(key, plugin.createPagePlugin(page, { emit }))
        }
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
      if (call.buffer) call.args.push(pluginInput(state.wasm, call.id))
      const task = plugin[call.name](...call.args)
      if (task && typeof task.abort === 'function' && active()) state.requests.set(call.id, task)
      return task
    })
    .then((result) => {
      if (!active()) return
      if (call.buffer && (result instanceof ArrayBuffer || ArrayBuffer.isView(result))) {
        const bytes = result instanceof ArrayBuffer
          ? new Uint8Array(result)
          : new Uint8Array(result.buffer, result.byteOffset, result.byteLength)
        const wasm = state.wasm
        const offset = wasm.maui_reply_plugin(call.id, bytes.byteLength)
        if (!offset) throw new Error('Cannot allocate plugin reply')
        new Uint8Array(wasm.memory.buffer, offset, bytes.byteLength).set(bytes)
        result = null
      }
      state.requests.delete(call.id)
      dispatch(page, state, RESOLVE, call.id, 0, result === undefined ? null : result)
    })
    .catch((error) => {
      if (!active()) return
      state.requests.delete(call.id)
      const message = String((error && (error.message || error.errMsg)) || error)
      const reason = error && error.code != null
        ? { code: String(error.code), message, details: error.details }
        : message
      dispatch(page, state, REJECT, call.id, 0, reason)
    })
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
  if (packet.semantics || packet.editor !== undefined) {
    const changes = {}
    if (packet.semantics) changes.semantics = packet.semantics
    if (packet.editor !== undefined) {
      // Give each native input a stable identity, even when both fields are empty.
      changes.editors = packet.editor ? [packet.editor] : []
    }
    page.setData(changes)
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

function sendTouches(page, phase, touches) {
  const state = sessions.get(page)
  if (!state) return
  const points = touches ? Array.from(touches, touchPoint) : Array.from(state.contacts.values())
  for (const p of points) {
    if (!p) continue
    const id = (p.id || 0) >>> 0
    if (phase !== PRESS && !state.contacts.has(id)) continue
    if (phase === RELEASE || phase === CANCEL) state.contacts.delete(id)
    else state.contacts.set(id, p)
    dispatch(page, state, TOUCH, Math.max(0, Math.round(p.x * 64)), Math.max(0, Math.round(p.y * 64)), { id, phase })
  }
}

function settings(page, state) {
  const info = wx.getAppBaseInfo ? wx.getAppBaseInfo() : wx.getSystemInfoSync()
  const { safeArea, screenHeight, screenWidth, screenTop } = state.size
  const top = screenTop || 0
  if (!state.keyboardHeight) state.lastFullHeight = state.size.windowHeight
  dispatch(page, state, HOST, 0, 0, {
    type: 'settings', locale: info.language,
    scale: info.fontSizeSetting ? info.fontSizeSetting / 16 : 0,
    theme: !!(state.theme || info.theme), dark: (state.theme || info.theme) === 'dark',
    clipboard: !!(wx.getClipboardData && wx.setClipboardData),
    lifecycle: state.lifecycle, memory: state.memory, insets: !!(safeArea || state.hasKeyboard),
    top: safeArea && safeArea.top - top, left: safeArea && safeArea.left,
    right: safeArea && (screenWidth || state.size.windowWidth) - safeArea.right,
    bottom: safeArea && Math.min(screenHeight || Infinity, top + state.size.windowHeight) - safeArea.bottom,
    ime: Math.max(0, (state.keyboardHeight || 0) - Math.max(0,
      (state.unobscuredHeight || state.size.windowHeight) - state.size.windowHeight)),
  })
}

function observeHost(page, state) {
  const on = (name, callback) => {
    const add = 'on' + name
    const remove = 'off' + name
    if (typeof wx[add] !== 'function' || typeof wx[remove] !== 'function') return false
    wx[add](callback)
    state.subscriptions.push(() => wx[remove](callback))
    return true
  }
  const active = (value) => dispatch(page, state, HOST, 0, 0, { type: 'active', value })
  state.lifecycle = on('AppShow', () => active(true)) && on('AppHide', () => active(false))
  state.memory = on('MemoryWarning', () => dispatch(page, state, HOST, 0, 0, { type: 'memory' }))
  state.hasKeyboard = on('KeyboardHeightChange', ({ height }) => {
    if (!state.keyboardHeight && height > 0) state.unobscuredHeight = state.lastFullHeight || state.size.windowHeight
    state.keyboardHeight = height
    settings(page, state)
  })
  on('ThemeChange', ({ theme }) => {
    state.theme = theme
    settings(page, state)
  })
  settings(page, state)
  if (state.lifecycle) active(true)
}

function createPage(plugins = {}) {
  return {
    data: { canvas2d: false, editors: [], semantics: [], mauiError: '' },
    async onLoad(query) {
      const state = { plugins, subscriptions: [], contacts: new Map(), downloads: new Map(), requests: new Map(), instances: new Map(), visible: null, canvas2d: false }
      sessions.set(this, state)
      try {
        const info = wx.getAppBaseInfo ? wx.getAppBaseInfo() : wx.getSystemInfoSync()
        if (!supported(info.SDKVersion))
          throw new Error('MAUI requires WeChat base library ' + minimum + '+')
        if (typeof WXWebAssembly === 'undefined') throw new Error('WXWebAssembly unavailable')
        const wasm = await instantiate('maui/__MAUI_WASM__', () => {
          dispatch(this, state, HOST, 0, 0, { type: 'fontLoaded' })
        })
        if (sessions.get(this) !== state) return
        state.wasm = wasm
        state.size = Object.assign({}, wx.getWindowInfo(), state.size)
        dispatch(this, state, LOAD, state.size.windowWidth, state.size.windowHeight, {
          route: this.route || '',
          query: query || {},
          scale: state.size.pixelRatio || 1,
        })
        if (sessions.get(this) !== state) return
        observeHost(this, state)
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
      sendTouches(this, PRESS, e.changedTouches || e.touches)
    },
    onMauiMove(e) {
      sendTouches(this, MOVE, e.changedTouches || e.touches)
    },
    onMauiEnd(e) {
      sendTouches(this, RELEASE, e.changedTouches)
    },
    onMauiCancel() {
      sendTouches(this, CANCEL)
    },
    onMauiAction(e) {
      dispatch(this, sessions.get(this), HOST, 0, 0, { type: 'semantics', id: String(e.currentTarget.dataset.node) })
    },
    onMauiEdit(e) {
      dispatch(this, sessions.get(this), EDIT, Number.isInteger(e.detail.cursor) ? e.detail.cursor + 1 : 0, Number(e.currentTarget.dataset.session), e.detail.value)
    },
    onMauiConfirm(e) {
      dispatch(this, sessions.get(this), CONFIRM, Number.isInteger(e.detail.cursor) ? e.detail.cursor + 1 : 0, Number(e.currentTarget.dataset.session), e.detail.value)
    },
    onMauiBlur(e) {
      dispatch(this, sessions.get(this), BLUR, 0, Number(e.currentTarget.dataset.session))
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
      settings(this, state)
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
