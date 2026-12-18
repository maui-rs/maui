// The buffers are borrowed until the next MAUI event. Never modify them.
// Each draw carries a rectangle, tint, material and device-space clip.
const SOLID = -1,
  FILL = -2,
  BORDER = -3,
  SHADOW = -4,
  WAVE = -5,
  SPRITE = -6,
  PATH = -7,
  REPLACE = -8
function readFrame(wasm) {
  const buffer = wasm.memory.buffer
  return {
    draws: new Float32Array(buffer, wasm.maui_instances(), wasm.maui_count() * 16),
    effects: new Float32Array(buffer, wasm.maui_effects(), wasm.maui_effect_count() * 12),
    texture(slot) {
      const ptr = wasm.maui_texture(slot)
      if (!ptr) return null
      const [id, width, height, channels, start] = new Uint32Array(buffer, ptr, 5)
      return {
        id,
        width,
        height,
        channels,
        pixels: new Uint8Array(buffer, start, width * height * channels),
      }
    },
  }
}

function rgb(r, g, b) {
  return (Math.round(r * 255) << 16) | (Math.round(g * 255) << 8) | Math.round(b * 255)
}
function hex(color) {
  return '#' + ('000000' + color.toString(16)).slice(-6)
}

function labelAt(wasm, draws, i) {
  const size = draws[i + 9]
  const label = wasm.label(draws[i + 8], size, draws[i + 10])
  label.size = size
  label.width = draws[i + 2]
  label.height = draws[i + 3]
  label.color = rgb(draws[i + 4], draws[i + 5], draws[i + 6])
  return label
}

function fillText(ctx, label, x, y) {
  ctx.font = label.font
  ctx.fillStyle = hex(label.color)
  ctx.textAlign = 'left'
  ctx.textBaseline = 'alphabetic'
  ctx.fillText(label.text, x + Math.ceil(label.size * 0.2), y + Math.round(label.size * 1.15))
}

// Convert only endpoints. The shader interpolates in the selected space.
function lab(r, g, b) {
  const linear = (x) => (x <= 0.04045 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4))
  r = linear(r)
  g = linear(g)
  b = linear(b)
  const l = Math.cbrt(0.41222147 * r + 0.53633254 * g + 0.05144599 * b)
  const m = Math.cbrt(0.2119035 * r + 0.68069955 * g + 0.10739696 * b)
  const s = Math.cbrt(0.08830246 * r + 0.28171884 * g + 0.6299787 * b)
  return [
    0.21045426 * l + 0.79361779 * m - 0.00407205 * s,
    1.9779985 * l - 2.42859221 * m + 0.45059371 * s,
    0.02590404 * l + 0.78277177 * m - 0.80867577 * s,
  ]
}

function textureCache(release) {
  // Keep recently used decoded images across frames without retaining Wasm views.
  const cache = new Map()
  let used = 0
  function drop(key) {
    const entry = cache.get(key)
    cache.delete(key)
    used -= entry.size
    release(entry.value)
  }
  return {
    get(key, size, build) {
      const hit = cache.get(key)
      if (hit) {
        cache.delete(key)
        cache.set(key, hit)
        return hit.value
      }
      while (cache.size && (cache.size >= 256 || used + size > 24 * 1024 * 1024))
        drop(cache.keys().next().value)
      const value = build()
      cache.set(key, { value, size })
      used += size
      return value
    },
    clear() {
      for (const key of cache.keys()) drop(key)
    },
  }
}
