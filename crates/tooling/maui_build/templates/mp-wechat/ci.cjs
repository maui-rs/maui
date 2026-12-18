const ci = require('miniprogram-ci')
const path = require('node:path')
const [projectPath, outputPath, version] = process.argv.slice(2)
const { appid } = require(path.join(projectPath, 'project.config.json'))
const project = new ci.Project({
  type: 'miniProgram', projectPath, appid,
  privateKeyPath: process.env.MAUI_MP_WECHAT_PRIVATE_KEY,
  ignores: ['node_modules/**/*', '.maui-generated']
})
const options = { project, setting: { es6: true, minify: true }, desc: 'MAUI ' + (version || 'preview') }
const job = version ? ci.upload({ ...options, version }) :
  ci.preview({ ...options, qrcodeFormat: 'image', qrcodeOutputDest: outputPath })
job.then(() => console.log(version ? 'Uploaded development version ' + version : outputPath))
   .catch(error => { console.error(error.message); process.exitCode = 1 })
