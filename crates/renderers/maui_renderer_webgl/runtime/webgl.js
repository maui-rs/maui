function attach(gl, program, kind, source) {
  const shader = gl.createShader(kind)
  if (!shader) throw new Error('Unable to create WebGL shader')
  try {
    gl.shaderSource(shader, source)
    gl.compileShader(shader)
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
      throw new Error(gl.getShaderInfoLog(shader) || 'Shader compilation failed')
    }
    gl.attachShader(program, shader)
  } finally {
    gl.deleteShader(shader)
  }
}

function newTexture(gl) {
  const texture = gl.createTexture()
  if (!texture) throw new Error('Unable to allocate WebGL texture')
  gl.bindTexture(gl.TEXTURE_2D, texture)
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR)
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
  return texture
}

// Flush pending draws before overwriting a full atlas. Long feeds and frames
// with many different glyphs can therefore use the same bounded allocation.
function textAtlas(gl, surface) {
  const side = 1024
  const ctx = surface.getContext('2d')
  if (!ctx || !ctx.getImageData) throw new Error('Text canvas unavailable')
  const cache = new Map()
  let x = 0,
    y = 0,
    row = 0
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, side, side, 0, gl.RGBA, gl.UNSIGNED_BYTE, null)
  return (label, flush) => {
    const { font, color, text, width, height } = label
    const key = (label.fontRevision || 0) + '/' + font + '/' + color + '/' + width + '/' + height + '/' + text
    if (cache.has(key)) return cache.get(key)
    const w = width + 2,
      h = height + 2
    if (w > side || h > side) throw new Error('Glyph exceeds WebGL atlas capacity')
    if (x + w > side) {
      x = 0
      y += row
      row = 0
    }
    if (y + h > side) {
      flush()
      cache.clear()
      x = y = row = 0
    }
    if (surface.width < w) surface.width = w
    if (surface.height < h) surface.height = h
    ctx.clearRect(0, 0, w, h)
    fillText(ctx, label, 1, 1)
    const data = ctx.getImageData(0, 0, w, h).data
    gl.texSubImage2D(
      gl.TEXTURE_2D,
      0,
      x,
      y,
      w,
      h,
      gl.RGBA,
      gl.UNSIGNED_BYTE,
      new Uint8Array(data.buffer, data.byteOffset, data.byteLength),
    )
    const entry = [x + 1, y + 1, width, height]
    cache.set(key, entry)
    x += w
    row = Math.max(row, h)
    return entry
  }
}

function createRenderer(canvas, makeSurface) {
  let gl
  try {
    gl = canvas.getContext('webgl2')
  } catch (_) {}
  if (!gl || typeof gl.createShader !== 'function') gl = canvas.getContext('webgl')
  if (!gl) throw new Error('WebGL unavailable')
  const modern = typeof gl.drawArraysInstanced === 'function'
  const angle = modern ? null : gl.getExtension('ANGLE_instanced_arrays')
  const instanced = modern || !!angle
  const program = gl.createProgram()
  const buffer = gl.createBuffer()
  const corners = gl.createBuffer()
  const textures = textureCache((t) => gl.deleteTexture(t))
  let disposed = false,
    atlas
  function dispose() {
    if (disposed) return
    disposed = true
    textures.clear()
    gl.deleteBuffer(buffer)
    gl.deleteBuffer(corners)
    if (atlas) gl.deleteTexture(atlas)
    gl.deleteProgram(program)
  }
  try {
    if (!program || !buffer || !corners) throw new Error('Unable to allocate WebGL resources')
    attach(gl, program, gl.VERTEX_SHADER, vertex)
    attach(gl, program, gl.FRAGMENT_SHADER, fragment)
    const names = ['corner', 'rect', 'color', 'material', 'clip', 'extra0', 'extra1', 'extra2']
    names.forEach((name, i) => gl.bindAttribLocation(program, i, name))
    gl.linkProgram(program)
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program))
    gl.useProgram(program)
    const viewport = gl.getUniformLocation(program, 'viewport')
    gl.bindBuffer(gl.ARRAY_BUFFER, corners)
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), gl.STATIC_DRAW)
    gl.enableVertexAttribArray(0)
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0)
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer)
    gl.enable(gl.BLEND)
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)
    gl.activeTexture(gl.TEXTURE0)
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1)
    atlas = newTexture(gl)
    const glyph = textAtlas(gl, makeSurface())
    let stride = 0,
      vertices = new Float32Array(0),
      first = true
    function attributes(words) {
      if (stride === words) return
      stride = words
      if (!instanced) return
      for (let i = 1; i <= 7; i++) {
        if (i > stride / 4) {
          gl.disableVertexAttribArray(i)
          continue
        }
        gl.enableVertexAttribArray(i)
        gl.vertexAttribPointer(i, 4, gl.FLOAT, false, stride * 4, (i - 1) * 16)
        if (modern) gl.vertexAttribDivisor(i, 1)
        else angle.vertexAttribDivisorANGLE(i, 1)
      }
    }
    function upload(t) {
      const texture = newTexture(gl)
      const format = t.channels === 1 ? gl.ALPHA : gl.RGBA
      try {
        gl.texImage2D(gl.TEXTURE_2D, 0, format, t.width, t.height, 0, format, gl.UNSIGNED_BYTE, t.pixels)
        if (gl.getError() !== gl.NO_ERROR) throw new Error('WebGL texture upload failed')
        return texture
      } catch (error) {
        gl.deleteTexture(texture)
        throw error
      }
    }
    return {
      dispose,
      draw(wasm, width, height, scale) {
        if (disposed || (gl.isContextLost && gl.isContextLost())) throw new Error('WebGL context lost')
        if (!width || !height) return
        const w = Math.round(width * scale),
          h = Math.round(height * scale)
        if (canvas.width !== w) canvas.width = w
        if (canvas.height !== h) canvas.height = h
        gl.viewport(0, 0, w, h)
        gl.uniform2f(viewport, w, h)
        gl.clear(gl.COLOR_BUFFER_BIT)
        const frame = readFrame(wasm)
        const { draws, effects } = frame
        attributes(effects.length ? 28 : 16)
        const capacity = Math.min(4096, draws.length / 16) * stride
        if (vertices.length < capacity) vertices = new Float32Array(capacity * 2)
        let used = 0,
          bound = 0,
          replace = false
        gl.bindTexture(gl.TEXTURE_2D, atlas)
        function flush() {
          if (!used) return
          if (instanced) {
            gl.bufferData(gl.ARRAY_BUFFER, vertices.subarray(0, used), gl.STREAM_DRAW)
            if (modern) gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, used / stride)
            else angle.drawArraysInstancedANGLE(gl.TRIANGLE_STRIP, 0, 4, used / stride)
          } else {
            for (let i = 0; i < used; i += stride) {
              for (let j = 0; j < stride; j += 4)
                gl.vertexAttrib4f(
                  1 + j / 4,
                  vertices[i + j],
                  vertices[i + j + 1],
                  vertices[i + j + 2],
                  vertices[i + j + 3],
                )
              gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4)
            }
          }
          used = 0
        }
        for (let i = 0; i < draws.length; i += 16) {
          if (used + stride > vertices.length) flush()
          const tag = draws[i + 8]
          if (replace !== (tag === REPLACE)) {
            flush()
            replace = !replace
            if (replace) gl.disable(gl.BLEND)
            else gl.enable(gl.BLEND)
          }
          let label, tex
          if (tag >= 0) {
            if (bound) {
              flush()
              gl.bindTexture(gl.TEXTURE_2D, atlas)
              bound = 0
            }
            label = glyph(labelAt(wasm, draws, i), flush)
          } else if (tag === SPRITE || tag === PATH) {
            tex = frame.texture(draws[i + 11])
            if (!tex) continue
            if (tex.id !== bound) {
              flush()
              const texture = textures.get(tex.id, tex.pixels.length, () => upload(tex))
              gl.bindTexture(gl.TEXTURE_2D, texture)
              bound = tex.id
            }
          }
          vertices.set(draws.subarray(i, i + 16), used)
          if (label) vertices.set(label, used + 8)
          if (tag === FILL || tag === BORDER || tag === SHADOW || tag === SPRITE || tag === PATH) {
            const e = draws[i + 9] * 12
            vertices.set(effects.subarray(e, e + 12), used + 16)
            if (tag === SPRITE) {
              vertices[used + 20] /= tex.width
              vertices[used + 21] /= tex.height
              vertices[used + 22] /= tex.width
              vertices[used + 23] /= tex.height
            } else if ((tag === FILL || tag === PATH) && draws[i + 10] === 2) {
              vertices.set(lab(draws[i + 4], draws[i + 5], draws[i + 6]), used + 4)
              vertices.set(lab(effects[e + 4], effects[e + 5], effects[e + 6]), used + 20)
            }
          }
          used += stride
        }
        flush()
        if (replace) gl.enable(gl.BLEND)
        if (first && gl.getError() !== gl.NO_ERROR) throw new Error('WebGL initialization failed')
        first = false
        return true
      },
    }
  } catch (error) {
    dispose()
    throw error
  }
}
