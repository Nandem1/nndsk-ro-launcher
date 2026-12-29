import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { describe, it } from 'node:test'
import {
  applyVersion,
  loadFiles,
  nextVersion,
  parseSemver,
  readVersion,
} from '../bump-version.mjs'

const run = (...args) =>
  spawnSync(process.execPath, ['scripts/bump-version.mjs', ...args], {
    encoding: 'utf8',
  })

describe('bump-version', () => {
  it('computes the next version', () => {
    assert.equal(nextVersion('0.1.0', 'patch'), '0.1.1')
    assert.equal(nextVersion('0.1.4', 'minor'), '0.2.0')
    assert.equal(nextVersion('0.1.4', 'major'), '1.0.0')
    assert.equal(nextVersion('0.1.0', '0.1.2'), '0.1.2')
    assert.throws(() => nextVersion('0.1.0', '0.1.0'), /already at 0.1.0/)
    assert.throws(() => nextVersion('0.1.0', '1.2'), /expected patch/)
    assert.equal(parseSemver('v0.1.0'), null)
  })

  it('changes the launcher and nothing else', () => {
    const files = loadFiles()
    const current = readVersion(files)
    const next = applyVersion(files, '99.0.0')
    assert.equal(readVersion(next), '99.0.0')
    for (const name of ['manifest', 'lock']) {
      const before = files[name].split('\n')
      const changed = next[name].split('\n').filter((l, i) => l !== before[i])
      assert.deepEqual(changed, ['version = "99.0.0"'])
    }
    assert.throws(
      () => readVersion({ ...files, manifest: next.manifest }),
      /version drift/,
    )
    assert.equal(run('--show').stdout.trim(), current)
  })

  it('does not write on a dry run', () => {
    const current = readVersion(loadFiles())
    const dry = run('--dry-run', 'patch')
    assert.equal(
      dry.stdout.trim(),
      `bump-version: dry-run ${current} -> ${nextVersion(current, 'patch')}`,
    )
    assert.equal(readVersion(loadFiles()), current)
    assert.equal(run('--dry-run').status, 1)
  })
})
