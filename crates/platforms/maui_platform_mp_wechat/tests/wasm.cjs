// Mirror the two file types accepted by WXWebAssembly.instantiate.
const fs = require('node:fs')
const path = require('node:path')
const zlib = require('node:zlib')

module.exports = function loadModule(root, file) {
  const raw = fs.existsSync(path.join(root, 'maui/app.wasm'))
  const encoded = fs.existsSync(path.join(root, 'maui/app.wasm.br'))
  if (raw === encoded) throw new Error('Expected one Wasm module')
  const expected = encoded ? 'maui/app.wasm.br' : 'maui/app.wasm'
  if (file !== undefined && file !== expected) throw new Error('Invalid WXWebAssembly path ' + file)
  const bytes = fs.readFileSync(path.join(root, expected))
  return encoded ? zlib.brotliDecompressSync(bytes) : bytes
}
