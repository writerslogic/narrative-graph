'use strict'

const { readFileSync } = require('node:fs')

function linuxAbi() {
  const report = process.report?.getReport()
  if (report?.header.glibcVersionRuntime) return 'gnu'
  if (report?.sharedObjects?.some((path) => /(?:ld-musl-|libc\.musl-)/.test(path))) return 'musl'

  try {
    return readFileSync('/usr/bin/ldd', 'utf8').includes('musl') ? 'musl' : 'gnu'
  } catch {
    return 'gnu'
  }
}

function loadBinding() {
  const override = process.env.NAPI_RS_NATIVE_LIBRARY_PATH
  if (override) return require(override)

  const { arch, platform } = process
  if (
    (arch !== 'x64' && arch !== 'arm64') ||
    (platform !== 'darwin' && platform !== 'linux' && platform !== 'win32')
  ) {
    throw new Error(`narrative-graph does not ship a native addon for ${platform}-${arch}`)
  }

  const abi = platform === 'linux' ? `-${linuxAbi()}` : platform === 'win32' ? '-msvc' : ''
  const file = `narrative-graph.${platform}-${arch}${abi}.node`
  try {
    return require(`./${file}`)
  } catch (cause) {
    throw new Error(`Failed to load the bundled narrative-graph addon (${file})`, { cause })
  }
}

module.exports = loadBinding()
