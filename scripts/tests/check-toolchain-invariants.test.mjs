import assert from 'node:assert/strict'
import { describe, it } from 'node:test'
import { each } from './each.mjs'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import {
  checkToolchainInvariants,
  rustToolchainVersion,
  toolchainInvariantErrors,
} from '../check-toolchain-invariants.mjs'
import { unpinnedActionErrors } from '../release-workflow-policy.mjs'

const root = process.cwd()
const files = {}
for (const path of ['rust-toolchain.toml', '.nvmrc']) {
  files[path] = readFileSync(join(root, path), 'utf8')
}
function walk(path) {
  for (const entry of readdirSync(join(root, path), { withFileTypes: true })) {
    const relative = `${path}/${entry.name}`
    if (entry.isDirectory()) walk(relative)
    else if (/\.ya?ml$/.test(relative))
      files[relative] = readFileSync(join(root, relative), 'utf8')
  }
}
walk('.github/workflows')
walk('.github/actions')

const ci = '.github/workflows/ci.yml'
const release = '.github/workflows/release.yml'
const audit = '.github/workflows/dependency-audit.yml'
const rustInstall =
  'run: rustup self update && rustup toolchain install --no-self-update'

function mutate(path, before, after) {
  assert.ok(files[path].includes(before))
  return { ...files, [path]: files[path].replace(before, after) }
}

describe('repository toolchain contract', () => {
  it('keeps the approved pins', () => {
    assert.strictEqual(
      rustToolchainVersion(files['rust-toolchain.toml']),
      '1.100.0',
    )
    assert.strictEqual(files['.nvmrc'], '22.23.4\n')
    assert.deepStrictEqual(toolchainInvariantErrors(files), [])
    assert.deepStrictEqual(checkToolchainInvariants(root), [])
  })

  it('passes through the standalone CLI', () => {
    const result = spawnSync(
      process.execPath,
      ['scripts/check-toolchain-invariants.mjs'],
      { cwd: root, encoding: 'utf8' },
    )
    assert.strictEqual(result.status, 0, result.stderr)
    assert.ok(result.stdout.includes('ok'))
  })

  each(
    [ci, release, audit],
    'rejects leaving the runner-provided rustup unpatched in %s',
    (path) => {
      const changed = mutate(
        path,
        rustInstall,
        'run: rustup toolchain install --no-self-update',
      )
      assert.ok(
        toolchainInvariantErrors(changed)
          .join('\n')
          .includes('must install Rust'),
      )
    },
  )

  each(
    [ci, release, audit],
    'rejects stable or an independent exact Rust selector in %s',
    (path) => {
      for (const version of ['stable', '1.99.0']) {
        const changed = mutate(
          path,
          rustInstall,
          `run: rustup toolchain install ${version}`,
        )
        assert.match(
          toolchainInvariantErrors(changed).join('\n'),
          /must install Rust|independent Rust selector/,
        )
        const action = mutate(
          path,
          rustInstall,
          `uses: dtolnay/rust-toolchain@686976e191b89faba57d3206551f0f330d8cb249\n        with:\n          toolchain: ${version}`,
        )
        assert.ok(
          toolchainInvariantErrors(action)
            .join('\n')
            .includes('independent Rust selector'),
        )
      }
    },
  )

  each(
    ['stable', '1.98', '', '1.98.1\nchannel = "1.99.0"'],
    'rejects malformed Rust channel %j',
    (channel) => {
      const changed = mutate('rust-toolchain.toml', '1.100.0', channel)
      assert.ok(
        toolchainInvariantErrors(changed)
          .join('\n')
          .includes('rust-toolchain.toml'),
      )
    },
  )

  it('rejects missing Rust authority and altered components/profile', () => {
    const missing = { ...files }
    delete missing['rust-toolchain.toml']
    assert.ok(
      toolchainInvariantErrors(missing)
        .join('\n')
        .includes('rust-toolchain.toml'),
    )
    for (const [before, after] of [
      ['"clippy"', '"rust-src"'],
      ['"minimal"', '"default"'],
    ]) {
      assert.ok(
        toolchainInvariantErrors(mutate('rust-toolchain.toml', before, after))
          .join('\n')
          .includes('rust-toolchain.toml'),
      )
    }
    const scratch = mkdtempSync(join(tmpdir(), 'ro-toolchain-policy-'))
    try {
      assert.throws(
        () => checkToolchainInvariants(scratch),
        /rust-toolchain.toml: cannot read required authority/,
      )
    } finally {
      rmSync(scratch, { recursive: true })
    }
  })

  each(
    [ci, release, audit],
    'rejects independent Node versions in %s',
    (path) => {
      for (const selector of ['22', '22.23.2', 'latest']) {
        assert.ok(
          toolchainInvariantErrors(
            mutate(
              path,
              'node-version-file: .nvmrc',
              `node-version: ${selector}`,
            ),
          )
            .join('\n')
            .includes('independent Node/npm selector'),
        )
      }
      assert.ok(
        toolchainInvariantErrors(
          mutate(
            path,
            'node-version-file: .nvmrc',
            'node-version-file: .node-version',
          ),
        )
          .join('\n')
          .includes('must consume node-version-file: .nvmrc only'),
      )
    },
  )

  each(
    ['22\n', 'latest\n', '', '22.23.3\n24.0.0\n'],
    'rejects malformed Node pin %j',
    (pin) => {
      assert.ok(
        toolchainInvariantErrors({ ...files, '.nvmrc': pin })
          .join('\n')
          .includes('.nvmrc must contain one exact Node'),
      )
    },
  )

  it('rejects a Node without the test runner the scripts use', () => {
    assert.ok(
      toolchainInvariantErrors({ ...files, '.nvmrc': '20.19.0\n' })
        .join('\n')
        .includes('must be 22 or later'),
    )
  })

  each(
    [ci, release, audit],
    'fails when %s is omitted from the inventory',
    (path) => {
      const missing = { ...files }
      delete missing[path]
      assert.ok(
        toolchainInvariantErrors(missing)
          .join('\n')
          .includes(`${path}: required workflow missing`),
      )
    },
  )

  it('requires both cache producer and release consumer, plus the scheduled RustSec Node setup', () => {
    assert.ok(
      toolchainInvariantErrors(mutate(ci, '  appimage:', '  renamed-cache:'))
        .join('\n')
        .includes('required job appimage'),
    )
    assert.ok(
      toolchainInvariantErrors(mutate(release, '  build:', '  renamed-build:'))
        .join('\n')
        .includes('required job build'),
    )
    const setup =
      / {6}- uses: actions\/setup-node@[^\n]+\n {8}with:\n {10}node-version-file: \.nvmrc\n/g
    const changed = { ...files, [audit]: files[audit].replace(setup, '') }
    assert.ok(
      toolchainInvariantErrors(changed)
        .join('\n')
        .includes('rustsec: must set up Node'),
    )
  })

  it('discovers additional workflows/jobs and refuses unrecognized structure', () => {
    const extra = '.github/workflows/new.yml'
    assert.ok(
      toolchainInvariantErrors({
        ...files,
        [extra]:
          'jobs:\n  check:\n    steps:\n      - run: node scripts/bump-version.mjs\n',
      })
        .join('\n')
        .includes(`${extra}:check: must set up Node`),
    )
    assert.ok(
      toolchainInvariantErrors({
        ...files,
        [extra]: 'jobs: {check: {steps: []}}\n',
      })
        .join('\n')
        .includes('unrecognized job structure'),
    )
    assert.ok(
      toolchainInvariantErrors(mutate(ci, '  quality:', '    quality:'))
        .join('\n')
        .includes('required job quality'),
    )
  })

  it('fails closed on quoted job headers, duplicate steps and duplicate Node inputs', () => {
    const quoted = `${files[ci]}\n  'extra':\n    steps:\n      - run: node scripts/bump-version.mjs\n`
    assert.ok(
      toolchainInvariantErrors({ ...files, [ci]: quoted })
        .join('\n')
        .includes('unrecognized job structure'),
    )
    const duplicateSteps = mutate(
      ci,
      '    steps:',
      '    steps:\n      - run: echo ignored\n    steps:',
    )
    assert.ok(
      toolchainInvariantErrors(duplicateSteps)
        .join('\n')
        .includes('exactly one literal steps list'),
    )
    const duplicateInputs = mutate(
      ci,
      '          node-version-file: .nvmrc',
      '          node-version-file: .nvmrc\n        with:\n          cache: npm',
    )
    assert.ok(
      toolchainInvariantErrors(duplicateInputs)
        .join('\n')
        .includes('must consume node-version-file: .nvmrc only'),
    )
  })

  it('rejects environment, conditional setup, directory and ordering escapes', () => {
    assert.ok(
      toolchainInvariantErrors({
        ...files,
        [ci]: `env:\n  RUSTUP_TOOLCHAIN: stable\n${files[ci]}`,
      })
        .join('\n')
        .includes('independent Rust selector'),
    )
    assert.ok(
      toolchainInvariantErrors(
        mutate(ci, rustInstall, `if: false\n        ${rustInstall}`),
      )
        .join('\n')
        .includes('unconditionally consume'),
    )
    assert.ok(
      toolchainInvariantErrors(
        mutate(
          ci,
          rustInstall,
          `working-directory: /tmp\n        ${rustInstall}`,
        ),
      )
        .join('\n')
        .includes('working-directory override'),
    )
    assert.ok(
      toolchainInvariantErrors(
        mutate(
          ci,
          '      - name: Install repository Rust toolchain',
          '      - run: cargo --version\n      - name: Install repository Rust toolchain',
        ),
      )
        .join('\n')
        .includes('must precede Rust commands'),
    )
  })

  it('keeps Rust out of sign/publish and disallows hidden language tooling in local actions', () => {
    assert.ok(
      toolchainInvariantErrors(
        mutate(release, '  sign:\n', '  sign:\n    env:\n      RUSTC: rustc\n'),
      )
        .join('\n')
        .includes('independent Rust selector'),
    )
    assert.ok(
      toolchainInvariantErrors({
        ...files,
        '.github/actions/extra/action.yml':
          'runs:\n  using: composite\n  steps:\n    - run: node script.mjs\n',
      })
        .join('\n')
        .includes('language tooling in a local action is unsupported'),
    )
  })

  it('rejects npx fetching a tool nobody pinned', () => {
    assert.ok(
      toolchainInvariantErrors(
        mutate(ci, 'run: scripts/build-appimage.sh', 'run: npx tauri build'),
      )
        .join('\n')
        .includes('npx must use --no-install'),
    )
  })

  it('preserves action SHA policy on a mutated checked workflow', () => {
    const changed = files[ci].replace(
      /actions\/checkout@[a-f0-9]{40}/,
      'actions/checkout@v4',
    )
    assert.notStrictEqual(changed, files[ci])
    assert.ok(
      unpinnedActionErrors({ [ci]: changed })
        .join('\n')
        .includes('must be pinned to a full commit SHA'),
    )
  })
})
