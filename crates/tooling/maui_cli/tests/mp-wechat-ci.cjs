// Local test double, loaded from the test app's node_modules.
const assert = require('node:assert/strict')
const path = require('node:path')
const fs = require('node:fs')
exports.Project = class Project {
  constructor({projectPath, appid, privateKeyPath, type}) {
    assert.equal(type, 'miniProgram')
    assert.equal(appid, 'wx0000000000000000')
    assert.equal(fs.readFileSync(privateKeyPath,'utf8'), 'test-only')
    this.path = projectPath
    assert(fs.existsSync(path.join(projectPath, 'maui/app.wasm.br')))
    assert(!fs.existsSync(path.join(projectPath, 'ci.cjs')))
  }
}
exports.preview = async ({qrcodeFormat, qrcodeOutputDest}) => {
  assert.equal(qrcodeFormat, 'image')
  fs.writeFileSync(qrcodeOutputDest, 'offline preview')
}
exports.upload = async ({version, setting}) => {
  assert(setting.minify)
  if (version !== '1.2.3') throw new Error('offline rejection')
}
