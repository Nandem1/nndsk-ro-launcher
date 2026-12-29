#!/usr/bin/env node
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'
import { loadFiles, readVersion } from './bump-version.mjs'
import { checkToolchainInvariants } from './check-toolchain-invariants.mjs'
import { qualityCiTriggerError } from './quality-ci-trigger.mjs'
import {
  dependencyAuditWorkflowErrors,
  hiddenFailureErrors,
  releaseBuildErrors,
  releaseWorkflowErrors,
  unpinnedActionErrors,
} from './release-workflow-policy.mjs'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const EXPECTED_ENDPOINT =
  'https://github.com/Nandem1/nndsk-ro-launcher/releases/latest/download/latest.json'

// Installed launchers only trust this key. Replacing it strands every one of them, so a change
// here must be the deliberate rotation described in docs/features/UPDATER.md.
const EXPECTED_PUBKEY =
  'dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDJFODc3OTI5NTEzN0NBMzQKUldRMHlqZFJLWG1ITGdzcGpoNXhLM2FsbU1WcWgrTllVRHJZMEJzS2dJcDBJL2U1ZUQ0aDJudTMK'

function fail(message) {
  console.error(`check-release-invariants: ${message}`)
  process.exit(1)
}

const read = (...path) => readFileSync(join(root, ...path), 'utf8')

function walkFiles(dir, out = []) {
  const skipDirs = new Set(['target', 'node_modules'])
  for (const entry of readdirSync(dir)) {
    if (skipDirs.has(entry)) continue
    const path = join(dir, entry)
    const st = statSync(path)
    if (st.isDirectory()) walkFiles(path, out)
    else out.push(path)
  }
  return out
}

const args = process.argv.slice(2)
try {
  const toolchainErrors = checkToolchainInvariants(root)
  if (toolchainErrors.length) fail(toolchainErrors.join('; '))
} catch (error) {
  fail(error.message)
}
const tagIndex = args.indexOf('--tag')
const tag = tagIndex >= 0 ? args[tagIndex + 1] : null

const files = loadFiles()
let version
try {
  version = readVersion(files)
} catch (error) {
  fail(error.message)
}
if (tag && tag !== `v${version}`) fail(`tag ${tag} is not v${version}`)

// An installed launcher trusts nothing else.
const releaseRs = read('crates/ro-launcher-app/src/updater/release.rs')
for (const [name, value] of [
  ['ENDPOINT', EXPECTED_ENDPOINT],
  ['PUBLIC_KEY', EXPECTED_PUBKEY],
]) {
  const constant = releaseRs.match(
    new RegExp(`^const ${name}: &str =\\s*"([^"]+)";$`, 'm'),
  )
  if (constant?.[1] !== value) {
    fail(`updater/release.rs ${name} is not the production value`)
  }
}
if (!releaseRs.includes('.https_only(true)')) {
  fail('updater/release.rs must only download over HTTPS')
}
if (/danger|root_certificate|https_only\(false\)/.test(releaseRs)) {
  fail('updater/release.rs must not relax TLS')
}

// It runs next to the signing key: one tool, one exact version. 2.12 is the first that signs the
// version, and launchers reject signatures without it.
const signer = JSON.parse(read('packaging/signer/package.json'))
const signerTools = JSON.stringify({
  ...signer.dependencies,
  ...signer.devDependencies,
})
if (!/^\{"@tauri-apps\/cli":"2\.(1[2-9]|[2-9]\d)\.\d+"\}$/.test(signerTools)) {
  fail(
    'packaging/signer must hold only an exact @tauri-apps/cli, 2.12 or later',
  )
}
if (signer.scripts) fail('packaging/signer must not have scripts')

const textScan = /\.(rs|ts|tsx|js|mjs|json|yml|yaml|md|toml)$/
const secretNeedles = [
  ['minisign', 'encrypted', 'secret', 'key'].join(' '),
  ['MINISIGN', 'PRIVATE', 'KEY'].join(' '),
  ['BEGIN', 'OPENSSH', 'PRIVATE', 'KEY'].join(' '),
  ['TAURI_SIGNING_PRIVATE_KEY', '='].join(''),
]
const scanRoots = ['packaging', 'scripts', '.github', 'crates', 'docs']
for (const rel of scanRoots) {
  const dir = join(root, rel)
  try {
    statSync(dir)
  } catch {
    continue
  }
  for (const file of walkFiles(dir)) {
    if (file.endsWith('.key') && !file.endsWith('.pub')) {
      fail(`private key file must not be in the tree: ${file}`)
    }
    if (!textScan.test(file)) continue
    const text = readFileSync(file, 'utf8')
    for (const needle of secretNeedles) {
      if (text.includes(needle)) {
        fail(`secret material marker ${JSON.stringify(needle)} in ${file}`)
      }
    }
  }
}

const releaseYaml = read('.github/workflows/release.yml')
const ciTriggerError = qualityCiTriggerError(read('.github/workflows/ci.yml'))
if (ciTriggerError) fail(ciTriggerError)

const workflowFiles = {}
for (const file of walkFiles(join(root, '.github'))) {
  if (/\.ya?ml$/.test(file)) workflowFiles[file] = readFileSync(file, 'utf8')
}
const workflowErrors = [
  ...releaseBuildErrors({ releaseYaml, manifest: files.manifest }),
  ...releaseWorkflowErrors(releaseYaml),
  ...dependencyAuditWorkflowErrors(
    read('.github/workflows/dependency-audit.yml'),
  ),
  ...unpinnedActionErrors(workflowFiles),
  ...hiddenFailureErrors(workflowFiles),
]
if (workflowErrors.length > 0) fail(workflowErrors.join('; '))

console.log(
  `check-release-invariants: ok (version ${version}${tag ? `, tag ${tag}` : ''})`,
)
