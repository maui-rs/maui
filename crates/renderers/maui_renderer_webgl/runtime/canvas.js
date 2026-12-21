// This fallback paints from the same instances after a context loss. Keep
// common solid/text draws native and cache the other paints as local tiles.
const sat = (t) => Math.min(1, Math.max(0, t))
function srgb(l, a, b) {
  const x = (l + 0.39633778 * a + 0.21580376 * b) ** 3
  const y = (l - 0.10556135 * a - 0.06385417 * b) ** 3
  const z = (l - 0.08948418 * a - 1.29148555 * b) ** 3
  const f = (v) => sat(v <= 0.0031308 ? 12.92 * v : 1.055 * Math.pow(v, 1 / 2.4) - 0.055)
  return [
    f(4.07674166 * x - 3.30771159 * y + 0.23096993 * z),
    f(-1.268438 * x + 2.6097574 * y - 0.3413194 * z),
    f(-0.00419609 * x - 0.70341861 * y + 1.7076147 * z),
  ]
}
function sampler(rgba, mode, e, offsetX, offsetY) {
  const [a, b, c] = e.subarray(8)
  if (mode === 0) return () => rgba
  if (mode === 3)
    return (x, y) => {
      const phase = (x + y + offsetX + offsetY) % b
      return [
        rgba[0],
        rgba[1],
        rgba[2],
        rgba[3] * sat(0.5 - (Math.min(phase, b - phase) - a * 0.5) * 0.70710678),
      ]
    }
  if (mode === 4)
    return (x, y) => ((Math.floor((x + offsetX) / a) + Math.floor((y + offsetY) / a)) % 2 ? rgba : null)
  // Sample Oklab once for each ramp entry, independently of image area.
  const start = mode === 2 ? lab(...rgba) : rgba
  const end = mode === 2 ? lab(...e.subarray(4)) : e.subarray(4)
  const ramp = Array.from({ length: 512 }, (_, i) => {
    const t = i / 511
    const color = [0, 1, 2].map((j) => start[j] * (1 - t) + end[j] * t)
    return [...(mode === 2 ? srgb(...color) : color), rgba[3] * (1 - t) + e[7] * t]
  })
  const hard = e[11] === 1
  return (x, y) => {
    const t = (x + offsetX) * a + (y + offsetY) * b + c
    return ramp[hard ? (t >= 0 ? 511 : 0) : Math.round(sat(t) * 511)]
  }
}
function sdf(x, y, w, h, radii) {
  x -= w * 0.5
  y -= h * 0.5
  const r = Math.min(radii[y < 0 ? (x < 0 ? 0 : 1) : x < 0 ? 3 : 2], w * 0.5, h * 0.5)
  const dx = Math.abs(x) - w * 0.5 + r,
    dy = Math.abs(y) - h * 0.5 + r
  return Math.sqrt(Math.max(dx, 0) ** 2 + Math.max(dy, 0) ** 2) + Math.min(Math.max(dx, dy), 0) - r
}

function effectSampler(draw, e, texture) {
  const [, , w, h, r, g, b, a, tag, arg, mode, flag] = draw
  const color = [r, g, b, a]
  let alpha
  if (tag === PATH) {
    const paint = sampler(color, mode, e, e[0], e[1])
    return (x, y, out, i) => {
      const mask = texture.pixels[Math.floor(y) * texture.width + Math.floor(x)]
      const c = mask && paint(x, y)
      if (c) {
        out[i] = c[0] * 255
        out[i + 1] = c[1] * 255
        out[i + 2] = c[2] * 255
        out[i + 3] = c[3] * mask
      }
    }
  }
  if (tag === FILL) {
    const paint = sampler(color, mode, e, 0, 0)
    return (x, y, out, i) => {
      const c = paint(x, y)
      if (c) {
        out[i] = c[0] * 255
        out[i + 1] = c[1] * 255
        out[i + 2] = c[2] * 255
        out[i + 3] = c[3] * 255 * sat(0.5 - sdf(x, y, w, h, e))
      }
    }
  } else if (tag === BORDER) {
    const [top, right, bottom, left] = e.subarray(4)
    const inner = e.slice(0, 4).map((v, i) => Math.max(0, v - Math.max(e[i + 4], e[((i + 3) % 4) + 4])))
    const iw = w - left - right,
      ih = h - top - bottom
    alpha = (x, y) => {
      let t = sat(0.5 - sdf(x, y, w, h, e))
      if (iw > 0 && ih > 0) t *= sat(0.5 + sdf(x - left, y - top, iw, ih, inner))
      if (t && mode) {
        const dx = Math.min(x, w - x),
          dy = Math.min(y, h - y)
        const wx = x < w / 2 ? left : right,
          wy = y < h / 2 ? top : bottom
        const horizontal = dx * wy >= dy * wx
        const width = horizontal ? wy : wx,
          len = horizontal ? w : h,
          along = horizontal ? x : y
        if (width > 0 && len > 3 * width) {
          const period = (len - 2 * width) / Math.max(1, Math.floor((len - 2 * width) / (3 * width)))
          t *= sat(0.5 + width - Math.abs(((along - width + period * 0.5) % period) - period * 0.5))
        }
      }
      return t
    }
  } else if (tag === SHADOW) {
    const outer = e.subarray(8)
    alpha = (x, y) => {
      const d = sdf(x - e[4], y - e[5], e[6], e[7], e)
      const u = mode > 0 ? sat(0.5 + d / (2 * mode)) : 0
      const t = mode > 0 ? 1 - u * u * (3 - 2 * u) : sat(0.5 - d)
      return flag ? (1 - t) * sat(0.5 - sdf(x, y, w, h, outer)) : t
    }
  } else if (tag === WAVE) {
    const k = (2 * Math.PI * mode) / (h * h),
      wave = mode * 0.8
    alpha = (x, y) =>
      sat(
        0.5 +
          arg * 0.5 -
          Math.abs(y - h * 0.5 - Math.sin(k * x) * wave) /
            Math.sqrt(1 + (Math.cos(k * x) * wave * k) ** 2),
      )
  } else throw new Error('Unknown MAUI material ' + tag)
  return (x, y, out, i) => {
    out[i] = r * 255
    out[i + 1] = g * 255
    out[i + 2] = b * 255
    out[i + 3] = a * 255 * alpha(x, y)
  }
}

function rounded(ctx, x, y, w, h, corners) {
  const limit = Math.min(w, h) * 0.5
  const [tl, tr, br, bl] = corners.map((v) => Math.min(limit, v))
  ctx.beginPath()
  ctx.moveTo(x + tl, y)
  ctx.arcTo(x + w, y, x + w, y + h, tr)
  ctx.arcTo(x + w, y + h, x, y + h, br)
  ctx.arcTo(x, y + h, x, y, bl)
  ctx.arcTo(x, y, x + w, y, tl)
  ctx.closePath()
}

function createCanvas2D(canvas, makeSurface) {
  const ctx = canvas.getContext('2d')
  if (!ctx) throw new Error('Canvas 2D unavailable')
  const cache = textureCache(() => {})
  function surface(key, w, h, write) {
    return cache.get(key, w * h * 4, () => {
      const node = makeSurface()
      node.width = w
      node.height = h
      const c = node.getContext('2d')
      const data = c.createImageData ? c.createImageData(w, h) : c.getImageData(0, 0, w, h)
      write(data.data)
      c.putImageData(data, 0, 0)
      return node
    })
  }
  function sprite(t, mode, e, color, w, h) {
    const image = surface(
      's/' + t.id + '/' + mode + '/' + (mode === 2 ? color : 0),
      t.width,
      t.height,
      (out) => {
        if (mode === 0) {
          out.set(t.pixels)
          return
        }
        for (let i = 0; i < t.width * t.height; i++) {
          const j = i * 4
          if (mode === 1) {
            out[j] =
              out[j + 1] =
              out[j + 2] =
                0.2126 * t.pixels[j] + 0.7152 * t.pixels[j + 1] + 0.0722 * t.pixels[j + 2]
            out[j + 3] = t.pixels[j + 3]
          } else {
            out[j] = color >> 16
            out[j + 1] = (color >> 8) & 255
            out[j + 2] = color & 255
            out[j + 3] = t.pixels[i]
          }
        }
      },
    )
    ctx.transform(e[8], e[9], e[10], e[11], 0, 0)
    if (e[0] || e[1] || e[2] || e[3]) {
      rounded(ctx, 0, 0, w, h, e.subarray(0, 4))
      ctx.clip()
    }
    ctx.drawImage(image, e[4], e[5], e[6], e[7], 0, 0, w, h)
  }
  return {
    dispose() {
      cache.clear()
    },
    draw(wasm, width, height, scale) {
      const w = Math.round(width * scale),
        h = Math.round(height * scale)
      if (canvas.width !== w) canvas.width = w
      if (canvas.height !== h) canvas.height = h
      ctx.clearRect(0, 0, w, h)
      const frame = readFrame(wasm)
      const { draws, effects } = frame
      for (let i = 0; i < draws.length; i += 16) {
        const draw = draws.subarray(i, i + 16)
        const [x, y, width, height, r, g, b, a, tag, arg, mode, slot, left, top, cw, ch] = draw
        const color = rgb(r, g, b)
        ctx.save()
        ctx.beginPath()
        ctx.rect(left, top, cw, ch)
        ctx.clip()
        ctx.globalAlpha = a
        if (tag >= 0) fillText(ctx, labelAt(wasm, draws, i), x, y)
        else if (tag === SOLID || tag === REPLACE) {
          if (tag === REPLACE) ctx.clearRect(x, y, width, height)
          ctx.fillStyle = hex(color)
          if (arg > 0) {
            rounded(ctx, x, y, width, height, [arg, arg, arg, arg])
            ctx.fill()
          } else ctx.fillRect(x, y, width, height)
        } else {
          const e = tag === WAVE ? effects.subarray(0, 0) : effects.subarray(arg * 12, arg * 12 + 12)
          const tex = tag === SPRITE || tag === PATH ? frame.texture(slot) : null
          if (tag === SPRITE) {
            ctx.translate(x, y)
            if (tex) sprite(tex, mode, e, color, width, height)
          } else if (tag !== PATH || tex) {
            ctx.globalAlpha = 1
            const sample = effectSampler(draw, e, tex)
            const key = [
              width,
              height,
              r,
              g,
              b,
              a,
              tag,
              tag === WAVE ? arg : 0,
              mode,
              tex ? tex.id : slot,
              e.join(','),
            ].join('/')
            // Intersect before allocating, so an oversized scrolling element
            // never requires an offscreen bitmap the size of its full extent.
            const right = Math.min(Math.ceil(left + cw), w),
              bottom = Math.min(Math.ceil(top + ch), h)
            for (let sy = Math.max(0, Math.floor(top)); sy < bottom; sy += 512) {
              for (let sx = Math.max(0, Math.floor(left)); sx < right; sx += 512) {
                const tw = Math.min(512, right - sx),
                  th = Math.min(512, bottom - sy)
                const dx = sx - x,
                  dy = sy - y
                const tile = surface([key, dx, dy, tw, th].join('/'), tw, th, (out) => {
                  for (let row = 0; row < th; row++)
                    for (let col = 0; col < tw; col++)
                      sample(dx + col + 0.5, dy + row + 0.5, out, (row * tw + col) * 4)
                })
                ctx.drawImage(tile, sx, sy)
              }
            }
          }
        }
        ctx.restore()
      }
    },
  }
}

module.exports = { createRenderer, createCanvas2D }
