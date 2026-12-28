#!/usr/bin/env node
// N-1 -> N qualification with two real AppImages (F-11, level 2).
//
// Builds two fixture AppImages of this tree that differ in version, endpoint, public key and the
// `updater-e2e` driver feature, installs the older one in a disposable HOME and lets it update
// itself: check, download over HTTPS, signature, atomic activation, relaunch. Keys and
// certificates exist only for this run. The fixture is a rebuild: it never qualifies the bytes of
// a published release, nor updates started by an older launcher's own installer.
//
// Usage (Linux, with a display or under xvfb-run):
//   node scripts/updater-e2e.mjs --evidence=/absolute/updater-e2e.json
import { execFileSync, spawn } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { createServer } from 'node:https'
import { tmpdir } from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const repo = path.join(path.dirname(fileURLToPath(import.meta.url)), '..')
const evidenceArg = process.argv
  .slice(2)
  .find((arg) => arg.startsWith('--evidence='))
const evidencePath = evidenceArg?.slice('--evidence='.length)
if (!evidencePath || !path.isAbsolute(evidencePath))
  throw new Error('usage: updater-e2e.mjs --evidence=/absolute/file.json')
if (process.platform !== 'linux') throw new Error('AppImages need Linux')

const tauri = path.join(repo, 'node_modules/.bin/tauri')
const target = path.join(repo, 'target/updater-e2e')
const root = mkdtempSync(path.join(tmpdir(), 'ro-updater-e2e-'))
const at = (...parts) => path.join(root, ...parts)
const sha256 = (file) =>
  createHash('sha256').update(readFileSync(file)).digest('hex')
const check = (condition, message) => {
  if (!condition) throw new Error(`updater-e2e: ${message}`)
}
// Own target directory: a fixture binary must never sit where a release build looks.
const buildEnv = {
  ...process.env,
  CARGO_TARGET_DIR: target,
  NO_STRIP: 'true',
  RO_UPDATER_E2E_FIXTURE: '1',
}
for (const key of Object.keys(buildEnv))
  if (key.startsWith('TAURI_SIGNING_')) delete buildEnv[key]
const run = (program, args) =>
  execFileSync(program, args, { cwd: repo, env: buildEnv, stdio: 'inherit' })

const base = JSON.parse(
  readFileSync(path.join(repo, 'package.json'), 'utf8'),
).version
const versions = [`${base}-fixture.1`, `${base}-fixture.2`]

// Disposable signing key and TLS certificate.
const password = randomBytes(16).toString('hex')
execFileSync(
  tauri,
  ['signer', 'generate', '--ci', '-p', password, '-w', at('fixture.key')],
  { env: buildEnv, stdio: 'ignore' },
)
const pubkey = readFileSync(at('fixture.key.pub'), 'utf8').trim()
writeFileSync(
  at('tls.cnf'),
  '[req]\ndistinguished_name=dn\nx509_extensions=ext\nprompt=no\n[dn]\nCN=localhost\n[ext]\nsubjectAltName=DNS:localhost\nbasicConstraints=critical,CA:FALSE\n',
)
execFileSync(
  'openssl',
  `req -x509 -newkey rsa:2048 -nodes -days 2 -config ${at('tls.cnf')} -keyout ${at('tls.key')} -out ${at('tls.pem')}`.split(
    ' ',
  ),
  { stdio: 'ignore' },
)

const files = new Map()
const requests = []
const server = createServer(
  { key: readFileSync(at('tls.key')), cert: readFileSync(at('tls.pem')) },
  (request, response) => {
    requests.push(request.url)
    const body = files.get(request.url)
    response.writeHead(body ? 200 : 404, {
      'content-length': body?.length ?? 0,
    })
    response.end(body)
  },
)
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
const origin = `https://localhost:${server.address().port}`

try {
  run(
    'cargo',
    'build --release --locked -p ro-inputd -p ro-sessiond'.split(' '),
  )
  const images = versions.map((version) => {
    writeFileSync(
      at('overlay.json'),
      JSON.stringify({
        version,
        bundle: { createUpdaterArtifacts: false },
        plugins: {
          updater: { pubkey, endpoints: [`${origin}/latest.json`] },
        },
      }),
    )
    const bundles = path.join(target, 'release/bundle/appimage')
    rmSync(bundles, { recursive: true, force: true })
    run(tauri, [
      'build',
      '--bundles',
      'appimage',
      '--features',
      'updater-e2e',
      '--config',
      at('overlay.json'),
    ])
    const built = readdirSync(bundles).filter((f) => f.endsWith('.AppImage'))
    check(
      built.length === 1 && built[0].includes(version),
      `expected one ${version} AppImage, found ${built}`,
    )
    const image = at(`${version}.AppImage`)
    copyFileSync(path.join(bundles, built[0]), image)
    return image
  })
  const [previous, next] = images
  check(sha256(previous) !== sha256(next), 'both fixtures are the same file')

  run(tauri, [
    'signer',
    'sign',
    '-f',
    at('fixture.key'),
    '-p',
    password,
    '--app-version',
    versions[1],
    next,
  ])
  const arch = { x64: 'x86_64', arm64: 'aarch64' }[process.arch]
  files.set('/next.AppImage', readFileSync(next))
  files.set(
    '/latest.json',
    Buffer.from(
      JSON.stringify({
        version: versions[1],
        notes: '',
        pub_date: new Date().toISOString(),
        platforms: {
          [`linux-${arch}`]: {
            url: `${origin}/next.AppImage`,
            signature: readFileSync(`${next}.sig`, 'utf8').trim(),
          },
        },
      }),
    ),
  )

  // Installed N-1 with user data in a disposable HOME.
  const home = at('home')
  const data = path.join(home, '.local/share/ro-launcher')
  const installed = at('installed/RO Launcher.AppImage')
  mkdirSync(data, { recursive: true })
  mkdirSync(path.dirname(installed))
  copyFileSync(previous, installed)
  chmodSync(installed, 0o755)
  const settings = {
    defaultRunner: '/sentinel/wine',
    richPresenceEnabled: false,
  }
  writeFileSync(path.join(data, 'settings.json'), JSON.stringify(settings))

  const status = at('status.jsonl')
  const env = {
    PATH: '/usr/local/bin:/usr/bin:/bin',
    HOME: home,
    XDG_DATA_HOME: path.join(home, '.local/share'),
    XDG_CONFIG_HOME: path.join(home, '.config'),
    XDG_CACHE_HOME: path.join(home, '.cache'),
    LANG: 'C.UTF-8',
    SSL_CERT_FILE: at('tls.pem'),
    RO_UPDATER_E2E_STATUS: status,
  }
  for (const key of [
    'DISPLAY',
    'XAUTHORITY',
    'XDG_RUNTIME_DIR',
    'DBUS_SESSION_BUS_ADDRESS',
    'APPIMAGE_EXTRACT_AND_RUN',
  ])
    if (process.env[key]) env[key] = process.env[key]
  const launcher = spawn(installed, [], { env, stdio: 'inherit' })
  const events = () =>
    existsSync(status)
      ? readFileSync(status, 'utf8').trim().split('\n').map(JSON.parse)
      : []
  const finished = () =>
    events().find(
      (e) =>
        e.event === 'failed' ||
        (e.event === 'stopped' && e.packageVersion === versions[1]),
    )
  // The successor is not a child of this process, so its own status decides when it is done.
  const deadline = Date.now() + 180_000
  while (!finished() && Date.now() < deadline)
    await new Promise((resolve) => setTimeout(resolve, 250))
  if (launcher.exitCode === null && !finished()) launcher.kill('SIGTERM')

  const seen = events()
  console.log(JSON.stringify(seen, null, 2))
  const summary = seen.map((e) => [
    e.event,
    e.packageVersion,
    e.detail?.kind ?? e.detail,
  ])
  check(
    JSON.stringify(summary) ===
      JSON.stringify([
        ['started', versions[0], versions[0]],
        ['checked', versions[0], 'available'],
        ['installed', versions[0], 'readyToRestart'],
        ['stopped', versions[0], null],
        ['started', versions[1], versions[1]],
        ['checked', versions[1], 'current'],
        ['stopped', versions[1], null],
      ]),
    `unexpected sequence ${JSON.stringify(summary)}`,
  )
  check(seen[0].pid !== seen[4].pid, 'the relaunch must be a new process')
  // Each version records `stopped` after its orderly shutdown; the process must then end.
  const alive = () => existsSync(`/proc/${seen[4].pid}`)
  while (alive() && Date.now() < deadline)
    await new Promise((resolve) => setTimeout(resolve, 100))
  check(!alive(), 'the updated launcher did not exit')
  while (launcher.exitCode === null && Date.now() < deadline)
    await new Promise((resolve) => setTimeout(resolve, 100))
  check(
    launcher.exitCode === 0,
    `the old launcher ended with ${launcher.exitCode}`,
  )
  check(sha256(installed) === sha256(next), 'installed bytes are not release N')
  check((statSync(installed).mode & 0o777) === 0o755, 'mode changed')
  check(
    readdirSync(path.dirname(installed)).length === 1,
    'the update left files next to the AppImage',
  )
  const kept = JSON.parse(readFileSync(path.join(data, 'settings.json')))
  check(
    kept.defaultRunner === settings.defaultRunner &&
      kept.richPresenceEnabled === settings.richPresenceEnabled,
    'user settings changed',
  )
  writeFileSync(
    evidencePath,
    `${JSON.stringify(
      {
        scope:
          'fixture rebuild; does not qualify published bytes or older installers',
        commit: execFileSync('git', ['rev-parse', 'HEAD'], { cwd: repo })
          .toString()
          .trim(),
        arch,
        versions,
        sha256: images.map(sha256),
        events: seen,
        requests,
        settingsPreserved: true,
        result: 'PASS',
      },
      null,
      2,
    )}\n`,
  )
  console.log(`updater-e2e: ok (${evidencePath})`)
  rmSync(root, { recursive: true, force: true })
} finally {
  rmSync(at('fixture.key'), { force: true })
  server.close()
  server.closeAllConnections()
}
