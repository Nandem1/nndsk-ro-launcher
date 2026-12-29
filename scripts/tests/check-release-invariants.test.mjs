import assert from 'node:assert/strict'
import { describe, it } from 'node:test'
import { each } from './each.mjs'
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { qualityCiTriggerError } from '../quality-ci-trigger.mjs'
import {
  dependencyAuditWorkflowErrors,
  hiddenFailureErrors,
  releaseWorkflowErrors,
  unpinnedActionErrors,
  workflowJobs,
  releaseBuildErrors,
} from '../release-workflow-policy.mjs'

const root = process.cwd()
const script = join(root, 'scripts/check-release-invariants.mjs')

describe('check-release-invariants', () => {
  it('passes on the current repository tree', () => {
    const result = spawnSync(process.execPath, [script], {
      cwd: root,
      encoding: 'utf8',
    })
    assert.strictEqual(result.status, 0)
    assert.match(result.stdout, /ok/)
  })
})

describe('releaseWorkflowErrors', () => {
  const release = readFileSync(
    join(root, '.github/workflows/release.yml'),
    'utf8',
  )

  it('accepts the current build, sign and publish split', () => {
    assert.deepStrictEqual(releaseWorkflowErrors(release), [])
    assert.deepStrictEqual(Object.keys(workflowJobs(release)), [
      'release-config',
      'build',
      'sign',
      'publish',
    ])
  })

  it('rejects the signing key leaking into the build job', () => {
    const leaked = release.replace(
      "          DISCORD_APPLICATION_ID: ''\n",
      "          DISCORD_APPLICATION_ID: ''\n          TAURI_SIGNING_PRIVATE_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}\n",
    )
    assert.notStrictEqual(leaked, release)
    assert.match(
      releaseWorkflowErrors(leaked).join('\n'),
      /job build must not reference the signing key/,
    )
  })

  it('rejects moving the signing approval away from the sign job', () => {
    for (const moved of [
      release.replace('    environment: release\n', ''),
      release.replace(
        '    needs: release-config\n',
        '    needs: release-config\n    environment: release\n',
      ),
    ]) {
      assert.notStrictEqual(moved, release)
      assert.match(
        releaseWorkflowErrors(moved).join('\n'),
        /must gate the sign job/,
      )
    }
  })

  it('rejects package code running beside the private key', () => {
    const noisy = release.replace(
      'packaging/signer/node_modules/.bin/tauri signer sign',
      'npm run build && packaging/signer/node_modules/.bin/tauri signer sign',
    )
    assert.notStrictEqual(noisy, release)
    assert.match(releaseWorkflowErrors(noisy).join('\n'), /must not run npm/)
  })

  it('rejects returning to in-build signing through tauri-action', () => {
    const legacy = `${release}\n      - uses: tauri-apps/tauri-action@1deb371b0cd8bd54025b384f1cd735e725c4060f\n`
    assert.match(releaseWorkflowErrors(legacy).join('\n'), /tauri-action/)
  })

  it('rejects publishing without the smoke test or the hash re-check', () => {
    const untested = release
      .replace('scripts/smoke-release-artifact.sh', 'true')
      .replaceAll('needs.build.outputs.sha256', 'needs.build.outputs.other')
    const errors = releaseWorkflowErrors(untested).join('\n')
    assert.match(errors, /smoke-test/)
    assert.match(errors, /re-check the tested AppImage SHA-256/)
  })
})

describe('releaseBuildErrors', () => {
  const inputs = {
    releaseYaml: readFileSync(
      join(root, '.github/workflows/release.yml'),
      'utf8',
    ),
    manifest: readFileSync(
      join(root, 'crates/ro-launcher-desktop/Cargo.toml'),
      'utf8',
    ),
  }

  it('accepts the current tree', () => {
    assert.deepStrictEqual(releaseBuildErrors(inputs), [])
  })

  it('rejects every other way to build what ships', () => {
    const build = '        run: scripts/build-appimage.sh\n'
    for (const line of [
      '        run: scripts/build-appimage.sh --debug\n',
      '        run: true\n',
      `${build}      - run: scripts/build-appimage.sh\n`,
      `${build}      - run: cargo build --release --all-features\n`,
      `          RUSTFLAGS: --cfg fixture\n${build}`,
    ]) {
      const releaseYaml = inputs.releaseYaml.replace(build, line)
      assert.notStrictEqual(releaseYaml, inputs.releaseYaml)
      assert.strictEqual(
        releaseBuildErrors({ ...inputs, releaseYaml }).length,
        1,
        line,
      )
    }
    const manifest = `${inputs.manifest}\n[features]\nfixture = []\n`
    assert.strictEqual(releaseBuildErrors({ ...inputs, manifest }).length, 1)
  })
})

describe('workflow hygiene', () => {
  it('rejects mutable action tags and hidden failures', () => {
    const yaml = `
jobs:
  audit:
    continue-on-error: true
    steps:
      - uses: actions/checkout@v4
      - uses: ./.github/actions/linux-build-deps
      - run: cargo audit || true
      - run: RO_YAMA_ALLOW_UNVALIDATED=1 cargo test
`
    assert.deepStrictEqual(unpinnedActionErrors({ 'x.yml': yaml }), [
      'x.yml: action actions/checkout@v4 must be pinned to a full commit SHA',
    ])
    assert.strictEqual(hiddenFailureErrors({ 'x.yml': yaml }).length, 3)
  })
})

describe('dependencyAuditWorkflowErrors', () => {
  const audit = readFileSync(
    join(root, '.github/workflows/dependency-audit.yml'),
    'utf8',
  )

  it('runs shared audits on every PR with stable check names', () => {
    assert.deepStrictEqual(dependencyAuditWorkflowErrors(audit), [])
  })

  it('rejects removing the PR trigger', () => {
    assert.match(
      dependencyAuditWorkflowErrors(
        audit.replace('  pull_request:', '  push:'),
      ).join('\n'),
      /pull requests/,
    )
  })

  each(
    [
      ['paths', 'Cargo.lock'],
      ['paths-ignore', 'Cargo.lock'],
      ['branches', 'main'],
      ['branches-ignore', 'main'],
      ['types', 'opened'],
    ],
    'rejects pull_request.%s filters',
    (filter, value) => {
      const changed = audit.replace(
        '  pull_request:\n',
        `  pull_request:\n    ${filter}: ['${value}']\n`,
      )
      assert.match(
        dependencyAuditWorkflowErrors(changed).join('\n'),
        /unconditional pull_request/,
      )
    },
  )

  each(
    [
      '  pull_request: { paths: [Cargo.lock] }\n',
      '  pull_request: *filtered\n',
      '  pull_request:\n    <<: *filtered\n',
      '  pull_request:\n  pull_request:\n    paths: [Cargo.lock]\n',
      '  pull_request:\n   paths: [Cargo.lock]\n',
      '  pull_request:\n# event filter\n    paths: [Cargo.lock]\n',
    ],
    'rejects inline, aliased or duplicate PR options: %s',
    (trigger) => {
      assert.match(
        dependencyAuditWorkflowErrors(
          audit.replace('  pull_request:\n', trigger),
        ).join('\n'),
        /unconditional pull_request/,
      )
    },
  )

  each(
    [
      ['npm', 'npm-dependency-audit', 'npm'],
      ['rustsec', 'rustsec-dependency-audit', 'cargo'],
    ],
    'rejects skips, suppression and renamed checks in %s',
    (job, name, mode) => {
      const command = `      - run: node scripts/dependency-audit-policy.mjs ${mode}\n`
      for (const [before, after] of [
        [`name: ${name}`, 'name: optional'],
        [`  ${job}:\n`, `  ${job}:\n    if: false\n`],
        [command, `${command}        if: false\n`],
        [
          command,
          `      - if: false\n        run: node scripts/dependency-audit-policy.mjs ${mode}\n`,
        ],
        [`  ${job}:\n`, `  ${job}:\n    continue-on-error: true\n`],
        [command, `${command}        continue-on-error: true\n`],
        [command, command.replace(`${mode}\n`, `${mode} || true\n`)],
        [
          command,
          `      - run: |\n          set +e\n          node scripts/dependency-audit-policy.mjs ${mode}\n`,
        ],
        [command, '      - run: true\n'],
        [command, `      - run: set +e\n${command}`],
      ]) {
        const changed = audit.replace(before, after)
        assert.notStrictEqual(changed, audit)
        assert.ok(dependencyAuditWorkflowErrors(changed).length > 0)
      }
    },
  )
})

describe('qualityCiTriggerError', () => {
  it('rejects a bare push trigger that also fires on tags', () => {
    const unrestricted = `
on:
  push:
  pull_request:
`
    assert.match(qualityCiTriggerError(unrestricted), /tag pushes/)
  })

  it('accepts the current ci.yml trigger', () => {
    const yaml = readFileSync(join(root, '.github/workflows/ci.yml'), 'utf8')
    assert.strictEqual(qualityCiTriggerError(yaml), null)
    assert.match(yaml, /branches:\s*\[main\]/)
  })
})
