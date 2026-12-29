#!/usr/bin/env node
// The launcher has one version: the one in crates/ro-launcher-desktop/Cargo.toml. Cargo.lock
// repeats it. The other crates keep their own.

import { spawnSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const MANIFEST = 'crates/ro-launcher-desktop/Cargo.toml'
const LOCK = 'Cargo.lock'
const PACKAGE = 'name = "ro-launcher-desktop"\n'

export function parseSemver(value) {
  const match = String(value).match(/^(\d+)\.(\d+)\.(\d+)$/)
  return match ? match.slice(1).map(Number) : null
}

export function nextVersion(current, spec) {
  const parsed = parseSemver(current)
  if (!parsed) throw new Error(`current version is not X.Y.Z: ${current}`)
  const [major, minor, patch] = parsed
  if (spec === 'patch') return `${major}.${minor}.${patch + 1}`
  if (spec === 'minor') return `${major}.${minor + 1}.0`
  if (spec === 'major') return `${major + 1}.0.0`
  if (!parseSemver(spec))
    throw new Error(`expected patch, minor, major, or X.Y.Z, got ${spec}`)
  if (spec === current) throw new Error(`already at ${current}`)
  return spec
}

/** Fails unless both files agree. */
export function readVersion({ manifest, lock }) {
  const written = manifest.match(/^version = "([^"]+)"$/m)?.[1]
  const locked = lock.split(PACKAGE)[1]?.match(/^version = "([^"]+)"/)?.[1]
  if (!written || written !== locked)
    throw new Error(`version drift: ${MANIFEST} ${written}, ${LOCK} ${locked}`)
  return written
}

export function applyVersion(files, to) {
  const from = `version = "${readVersion(files)}"`
  const next = `version = "${to}"`
  return {
    manifest: files.manifest.replace(from, next),
    lock: files.lock.replace(`${PACKAGE}${from}`, `${PACKAGE}${next}`),
  }
}

export function loadFiles(directory = root) {
  const read = (path) => readFileSync(join(directory, path), 'utf8')
  return { manifest: read(MANIFEST), lock: read(LOCK) }
}

function main(args) {
  const files = loadFiles()
  const current = readVersion(files)
  if (args.length === 0 || args[0] === '--show') {
    console.log(current)
    return
  }
  const dryRun = args[0] === '--dry-run'
  const spec = args[dryRun ? 1 : 0]
  if (!spec || spec.startsWith('-'))
    throw new Error(
      'usage: bump-version.mjs [--show | [--dry-run] patch|minor|major|X.Y.Z]',
    )
  const next = nextVersion(current, spec)
  if (dryRun) {
    console.log(`bump-version: dry-run ${current} -> ${next}`)
    return
  }
  const { manifest, lock } = applyVersion(files, next)
  writeFileSync(join(root, MANIFEST), manifest)
  writeFileSync(join(root, LOCK), lock)
  const check = spawnSync(
    process.execPath,
    [join(root, 'scripts/check-release-invariants.mjs')],
    { cwd: root, stdio: 'inherit' },
  )
  if (check.status !== 0) process.exit(check.status ?? 1)
  console.log(`bump-version: ${current} -> ${next}`)
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(resolve(process.argv[1])).href
) {
  try {
    main(process.argv.slice(2))
  } catch (error) {
    console.error(`bump-version: ${error.message}`)
    process.exit(1)
  }
}
