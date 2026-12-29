#!/usr/bin/env node
// N-1 -> N qualification with two real, mounted AppImages.
//
// Copies this tree, changes in the copy what a fixture needs (version, endpoint, key, trusted
// certificate, and someone who presses the buttons), builds both with the real packaging script,
// opens the older one in a disposable HOME and lets it update itself: check, download over HTTPS,
// signature, activation, relaunch. Nothing of this exists in the product's code. Keys and
// certificates exist only for this run. It never qualifies the bytes of a published release.
//
// Usage (Linux, FUSE, with a display or under xvfb-run, after `npm ci --prefix packaging/signer`):
//   node scripts/updater-e2e.mjs --evidence=/absolute/updater-e2e.json
import { execFileSync, spawn } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import {
  chmodSync,
  copyFileSync,
  cpSync,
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
import { applyVersion, loadFiles, readVersion } from './bump-version.mjs'

const repo = path.join(path.dirname(fileURLToPath(import.meta.url)), '..')
const evidence = process.argv[2]?.match(/^--evidence=(\/.+)$/)?.[1]
if (!evidence)
  throw new Error('usage: updater-e2e.mjs --evidence=/absolute/file.json')
if (process.platform !== 'linux') throw new Error('AppImages need Linux')

const signer = path.join(repo, 'packaging/signer/node_modules/.bin/tauri')
const root = mkdtempSync(path.join(tmpdir(), 'ro-updater-e2e-'))
const at = (...parts) => path.join(root, ...parts)
const sha256 = (file) =>
  createHash('sha256').update(readFileSync(file)).digest('hex')
const check = (condition, message) => {
  if (!condition) throw new Error(`updater-e2e: ${message}`)
}

const base = readVersion(loadFiles())
const versions = [`${base}-fixture.1`, `${base}-fixture.2`]
// Its own directory: a fixture must never sit, or be reused, where a release build looks.
const target = path.resolve(repo, 'target/updater-e2e')
const buildEnv = { ...process.env, CARGO_TARGET_DIR: target }

const password = randomBytes(16).toString('hex')
const sign = (...args) =>
  execFileSync(signer, ['signer', ...args], { stdio: 'pipe' })
sign('generate', '--ci', '-p', password, '-w', at('fixture.key'))
writeFileSync(
  at('tls.cnf'),
  '[req]\ndistinguished_name=dn\nx509_extensions=ext\nprompt=no\n[dn]\nCN=localhost\n[ext]\nsubjectAltName=DNS:localhost\nbasicConstraints=critical,CA:FALSE\n',
)
execFileSync(
  'openssl',
  [
    'req',
    '-x509',
    '-newkey',
    'rsa:2048',
    '-nodes',
    '-days',
    '2',
    '-config',
    at('tls.cnf'),
    '-keyout',
    at('tls.key'),
    '-out',
    at('tls.pem'),
  ],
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

/** Copies the tree and turns it into the fixture. Fails if the code it changes is not there. */
function fixture() {
  const tree = at('tree')
  const tracked = execFileSync(
    'git',
    ['ls-files', '-co', '--exclude-standard', '-z', '--deduplicate'],
    { cwd: repo, encoding: 'utf8' },
  )
  for (const file of tracked.split('\0').filter(Boolean))
    cpSync(path.join(repo, file), path.join(tree, file))
  const change = (file, edits) => {
    let text = readFileSync(path.join(tree, file), 'utf8')
    for (const [before, after] of edits) {
      check(text.split(before).length === 2, `${file} no longer has ${before}`)
      text = text.replace(before, () => after)
    }
    writeFileSync(path.join(tree, file), text)
  }
  const release = 'crates/ro-launcher-app/src/updater/release.rs'
  const constant = (name) =>
    readFileSync(path.join(tree, release), 'utf8').match(
      new RegExp(`^const ${name}: &str =\\s*"[^"]+";$`, 'm'),
    )?.[0] ?? name
  const pubkey = readFileSync(at('fixture.key.pub'), 'utf8').trim()
  const certificate = JSON.stringify(at('tls.pem'))
  change(release, [
    [constant('ENDPOINT'), `const ENDPOINT: &str = "${origin}/latest.json";`],
    [constant('PUBLIC_KEY'), `const PUBLIC_KEY: &str = "${pubkey}";`],
    [
      '.https_only(true)',
      `.https_only(true).add_root_certificate(reqwest::Certificate::from_pem(include_bytes!(${certificate})).unwrap())`,
    ],
  ])
  change('crates/ro-launcher-desktop/src/launcher/mod.rs', [
    [
      'self.update = mail.update;',
      `self.update = mail.update;
            use ro_launcher_app::models::update::UpdatePhase::*;
            let phase = self.update.clone().unwrap();
            eprintln!("[fixture] {} {}", env!("CARGO_PKG_VERSION"), serde_json::to_string(&phase).unwrap());
            match phase {
                Available { .. } => self.install_update(cx),
                ReadyToRestart { .. } => self.relaunch(cx),
                Current => cx.quit(),
                _ => {}
            }`,
    ],
  ])
  change('crates/ro-launcher-desktop/Cargo.toml', [
    ['[dependencies]\n', '[dependencies]\nserde_json = "1"\n'],
  ])
  return tree
}

function build(tree, version) {
  const next = applyVersion(loadFiles(tree), version)
  writeFileSync(
    path.join(tree, 'crates/ro-launcher-desktop/Cargo.toml'),
    next.manifest,
  )
  writeFileSync(path.join(tree, 'Cargo.lock'), next.lock)
  // Only records serde_json, already locked for the other crates.
  execFileSync('cargo', ['update', '--workspace', '--quiet'], {
    cwd: tree,
    env: buildEnv,
    stdio: ['ignore', 'ignore', 'inherit'],
    maxBuffer: Infinity,
  })
  const bundles = path.join(target, 'release/bundle/appimage')
  rmSync(bundles, { recursive: true, force: true })
  execFileSync('scripts/build-appimage.sh', {
    cwd: tree,
    env: buildEnv,
    stdio: 'inherit',
  })
  const built = readdirSync(bundles)
  check(built.length === 1 && built[0].includes(version), `built ${built}`)
  const image = at(`${version}.AppImage`)
  copyFileSync(path.join(bundles, built[0]), image)
  return image
}

let launcher
try {
  const tree = fixture()
  const [previous, next] = versions.map((version) => build(tree, version))
  sign(
    'sign',
    '-f',
    at('fixture.key'),
    '-p',
    password,
    '--app-version',
    versions[1],
    next,
  )
  const arch = { x64: 'x86_64', arm64: 'aarch64' }[process.arch]
  files.set('/next.AppImage', readFileSync(next))
  const manifest = {
    version: versions[1],
    notes: '',
    pub_date: new Date().toISOString(),
    platforms: {
      [`linux-${arch}`]: {
        url: `${origin}/next.AppImage`,
        signature: readFileSync(`${next}.sig`, 'utf8').trim(),
      },
    },
  }
  files.set('/latest.json', Buffer.from(JSON.stringify(manifest)))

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

  const env = {
    PATH: '/usr/local/bin:/usr/bin:/bin',
    HOME: home,
    LANG: 'C.UTF-8',
  }
  for (const key of [
    'DISPLAY',
    'XAUTHORITY',
    'XDG_RUNTIME_DIR',
    'VK_ICD_FILENAMES',
  ])
    if (process.env[key]) env[key] = process.env[key]
  let output = ''
  launcher = spawn(installed, [], { env, stdio: ['ignore', 'pipe', 'pipe'] })
  for (const stream of [launcher.stdout, launcher.stderr])
    stream.on('data', (chunk) => (output += chunk))
  const ended = new Promise((resolve) =>
    launcher.on('exit', (code, signal) => resolve(code ?? signal)),
  )
  const timeout = setTimeout(() => launcher.kill('SIGKILL'), 90_000)
  // Relaunching replaces the program inside the same process, so this is the end of both.
  const code = await ended
  clearTimeout(timeout)
  console.log(output)
  check(code === 0, `the launcher ended with ${code}`)

  const seen = [...output.matchAll(/^\[fixture\] (\S+) (.+)$/gm)].map(
    (match) => [match[1], JSON.parse(match[2]).kind],
  )
  // The window only keeps the latest phase, so the passing ones may be missing.
  const lasting = seen.filter(
    ([, kind]) => !['checking', 'downloading'].includes(kind),
  )
  check(
    JSON.stringify(lasting) ===
      JSON.stringify([
        [versions[0], 'available'],
        [versions[0], 'readyToRestart'],
        [versions[1], 'current'],
      ]),
    `unexpected sequence ${JSON.stringify(seen)}`,
  )
  check(sha256(installed) === sha256(next), 'installed bytes are not release N')
  check((statSync(installed).mode & 0o777) === 0o755, 'mode changed')
  check(
    readdirSync(path.dirname(installed)).length === 1,
    'the update left files next to the AppImage',
  )
  const kept = JSON.parse(
    readFileSync(path.join(data, 'settings.json'), 'utf8'),
  )
  for (const [key, value] of Object.entries(settings))
    check(kept[key] === value, `setting ${key} changed`)

  const result = {
    scope: 'fixture rebuild; does not qualify published bytes',
    commit: execFileSync('git', ['rev-parse', 'HEAD'], {
      cwd: repo,
      encoding: 'utf8',
    }).trim(),
    arch,
    versions,
    sha256: [previous, next].map(sha256),
    phases: seen.filter((phase, i) => `${phase}` !== `${seen[i - 1]}`),
    requests,
    result: 'PASS',
  }
  writeFileSync(evidence, `${JSON.stringify(result, null, 2)}\n`)
  console.log(`updater-e2e: ok (${evidence})`)
} finally {
  server.close()
  server.closeAllConnections()
  rmSync(root, { recursive: true, force: true })
}
