import assert from 'node:assert/strict'
import { describe, it } from 'node:test'
import { each } from './each.mjs'
import { spawnSync } from 'node:child_process'
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import {
  classifyCargoAudit,
  classifyNpmAudit,
  parseAuditJson,
} from '../dependency-audit-policy.mjs'

function npmReport(entries) {
  const vulnerabilities = {}
  const counts = {
    info: 0,
    low: 0,
    moderate: 0,
    high: 0,
    critical: 0,
    total: 0,
  }
  const ranks = ['info', 'low', 'moderate', 'high', 'critical']
  for (const [pkg, advisories] of Object.entries(entries)) {
    const severity = advisories.reduce(
      (a, [, b]) => (ranks.indexOf(a) > ranks.indexOf(b) ? a : b),
      'info',
    )
    vulnerabilities[pkg] = {
      name: pkg,
      severity,
      via: advisories.map(([url, severity]) => ({
        source: [...url].reduce((a, c) => a * 31 + c.charCodeAt(0), 0) >>> 0,
        url,
        severity,
        title: url,
      })),
    }
    counts[severity]++
    counts.total++
  }
  return {
    auditReportVersion: 2,
    vulnerabilities,
    metadata: { vulnerabilities: counts },
  }
}

function cargoReport(list = [], warnings = {}) {
  return {
    settings: {
      ignore: [],
      target_arch: [],
      target_os: [],
      severity: null,
      informational_warnings: ['unmaintained', 'unsound', 'notice'],
    },
    vulnerabilities: { found: list.length > 0, count: list.length, list },
    warnings,
  }
}

const rustVulnerability = {
  advisory: { id: 'RUSTSEC-1', title: 'bad' },
  package: { name: 'rustls', version: '0.1.0' },
}

describe('classifyNpmAudit', () => {
  it('blocks moderate runtime advisories but only warns for dev-only highs', () => {
    const full = npmReport({
      react: [['GHSA-runtime', 'moderate']],
      braces: [['GHSA-dev', 'high']],
    })
    const runtime = npmReport({ react: [['GHSA-runtime', 'moderate']] })
    const verdict = classifyNpmAudit(full, runtime)
    assert.deepStrictEqual(
      verdict.blocking.map((a) => a.id),
      ['GHSA-runtime'],
    )
    assert.deepStrictEqual(
      verdict.warnings.map((a) => [a.id, a.scope]),
      [['GHSA-dev', 'dev']],
    )
  })

  it('blocks a critical advisory even when it is dev-only', () => {
    const full = npmReport({ toolchain: [['GHSA-crit', 'critical']] })
    const verdict = classifyNpmAudit(full, npmReport({}))
    assert.deepStrictEqual(
      verdict.blocking.map((a) => a.scope),
      ['dev'],
    )
  })

  it('reports low runtime advisories without blocking', () => {
    const report = npmReport({ zustand: [['GHSA-low', 'low']] })
    const verdict = classifyNpmAudit(report, report)
    assert.deepStrictEqual(verdict.blocking, [])
    assert.deepStrictEqual(
      verdict.warnings.map((a) => a.scope),
      ['runtime'],
    )
  })

  it('fails closed on a report without the expected sections', () => {
    assert.throws(() => classifyNpmAudit({}, npmReport({})), /metadata/)
  })

  it('fails closed on an unknown severity', () => {
    const odd = npmReport({ x: [['GHSA-x', 'catastrophic']] })
    assert.throws(() => classifyNpmAudit(odd, npmReport({})), /severity/)
  })

  it('fails closed if runtime contains an advisory absent from full', () => {
    assert.throws(
      () =>
        classifyNpmAudit(npmReport({}), npmReport({ x: [['GHSA-x', 'low']] })),
      /missing from the full/,
    )
  })

  it('uses the strongest severity for duplicate IDs and across both reports', () => {
    const full = npmReport({
      x: [
        ['GHSA-x', 'low'],
        ['GHSA-x', 'critical'],
      ],
    })
    assert.strictEqual(
      classifyNpmAudit(full, full).blocking[0].severity,
      'critical',
    )
    const lower = npmReport({ x: [['GHSA-x', 'low']] })
    const higher = npmReport({ renamed: [['GHSA-x', 'moderate']] })
    assert.partialDeepStrictEqual(classifyNpmAudit(lower, higher).blocking[0], {
      severity: 'moderate',
      packages: ['renamed', 'x'],
      scope: 'runtime',
    })
  })

  it('validates every duplicate severity, including prototype property names', () => {
    for (const severity of ['catastrophic', 'constructor', '__proto__']) {
      const report = npmReport({
        x: [
          ['GHSA-x', 'low'],
          ['GHSA-x', severity],
        ],
      })
      assert.throws(() => classifyNpmAudit(report, report), /severity/)
    }
  })

  it('follows meta-vulnerability references and retains runtime scope', () => {
    const report = npmReport({ leaf: [['GHSA-shared', 'moderate']] })
    report.vulnerabilities.parent = {
      name: 'parent',
      severity: 'moderate',
      via: ['leaf'],
    }
    report.metadata.vulnerabilities.moderate++
    report.metadata.vulnerabilities.total++
    assert.deepStrictEqual(
      classifyNpmAudit(report, report).blocking[0].packages,
      ['leaf', 'parent'],
    )
  })

  it('matches numeric advisory identity despite URL and package representation changes', () => {
    const full = npmReport({
      build: [['GHSA-shared', 'moderate']],
      frontend: [['GHSA-shared', 'moderate']],
    })
    const runtime = npmReport({ frontend: [['GHSA-shared', 'moderate']] })
    const entry = runtime.vulnerabilities.frontend
    entry.via[0].url = 'https://github.com/advisories/GHSA-shared'
    assert.partialDeepStrictEqual(classifyNpmAudit(full, runtime).blocking[0], {
      scope: 'runtime',
      packages: ['build', 'frontend'],
    })
  })

  it('rejects partial, inconsistent or unsupported npm reports', () => {
    const clean = npmReport({})
    const partials = [
      { ...clean, auditReportVersion: 1 },
      { ...clean, vulnerabilities: [] },
      { ...clean, vulnerabilities: null },
      { ...clean, metadata: { vulnerabilities: {} } },
      {
        ...clean,
        metadata: {
          vulnerabilities: { ...clean.metadata.vulnerabilities, total: 1 },
        },
      },
      {
        ...clean,
        vulnerabilities: { x: { name: 'x', severity: 'critical', via: [] } },
      },
      {
        ...clean,
        vulnerabilities: {
          x: { name: 'x', severity: 'critical', via: ['missing'] },
        },
      },
      {
        ...clean,
        vulnerabilities: { x: { name: 'x', severity: 'critical', via: ['x'] } },
      },
      { ...clean, vulnerabilities: { x: { via: [{}] } } },
    ]
    for (const report of partials) {
      assert.throws(() => classifyNpmAudit(report, clean))
    }
  })
})

describe('parseAuditJson', () => {
  it('rejects non-JSON output such as a crashed audit', () => {
    assert.throws(
      () => parseAuditJson('npm audit', 'npm ERR! network'),
      /not JSON/,
    )
  })

  it('rejects an error object returned instead of a report', () => {
    assert.throws(
      () =>
        parseAuditJson(
          'npm audit',
          JSON.stringify({ error: { code: 'E500' } }),
        ),
      /E500/,
    )
  })
})

describe('classifyCargoAudit', () => {
  it('blocks every RustSec vulnerability and reports warnings', () => {
    const verdict = classifyCargoAudit(
      cargoReport([rustVulnerability], {
        unmaintained: [
          {
            advisory: { id: 'RUSTSEC-2', title: 'old' },
            package: { name: 'unic-common', version: '0.9.0' },
          },
        ],
        unsound: [
          {
            advisory: { id: 'RUSTSEC-3', title: 'unsound API' },
            package: { name: 'glib', version: '0.18.5' },
          },
        ],
        yanked: [{ package: { name: 'chacha20', version: '0.10.1' } }],
      }),
    )
    assert.deepStrictEqual(
      verdict.blocking.map((a) => a.id),
      ['RUSTSEC-1'],
    )
    assert.deepStrictEqual(
      verdict.warnings.map((a) => a.id),
      ['RUSTSEC-2', 'RUSTSEC-3', 'yanked:chacha20@0.10.1'],
    )
  })

  it('fails closed when the vulnerabilities section is missing', () => {
    assert.throws(() => classifyCargoAudit({ warnings: {} }), /vulnerabilities/)
  })

  it('rejects inconsistent counts, malformed lists and dropped warning sections', () => {
    const clean = cargoReport()
    for (const report of [
      { ...clean, vulnerabilities: { found: true, count: 1, list: [] } },
      { ...clean, vulnerabilities: { found: false, count: 0, list: {} } },
      { ...clean, vulnerabilities: { found: false, count: 0, list: null } },
      { ...clean, warnings: undefined },
      { ...clean, warnings: { unsound: {} } },
      {
        ...clean,
        warnings: { unmaintained: [{ package: { name: 'x', version: '1' } }] },
      },
      cargoReport([{}]),
    ])
      assert.throws(() => classifyCargoAudit(report))
  })

  it('rejects filtered or suppressed RustSec reports', () => {
    const clean = cargoReport()
    for (const settings of [
      { ...clean.settings, ignore: ['RUSTSEC-1'] },
      { ...clean.settings, target_os: ['windows'] },
      { ...clean.settings, severity: 'critical' },
      { ...clean.settings, informational_warnings: [] },
    ])
      assert.throws(
        () => classifyCargoAudit({ ...clean, settings }),
        /settings/,
      )
  })
})

describe('audit subprocess boundary', () => {
  const script = join(process.cwd(), 'scripts/dependency-audit-policy.mjs')

  each(
    [
      ['.npmrc registry', 'registry=http://127.0.0.1:9/\n', {}],
      ['.npmrc offline', 'offline=true\n', {}],
      [
        'NPM_CONFIG_REGISTRY',
        '',
        { NPM_CONFIG_REGISTRY: 'http://127.0.0.1:9/' },
      ],
      [
        'npm_config_registry',
        '',
        { npm_config_registry: 'http://127.0.0.1:9/' },
      ],
      ['NPM_CONFIG_OFFLINE', '', { NPM_CONFIG_OFFLINE: 'true' }],
      ['npm_config_offline', '', { npm_config_offline: 'true' }],
    ],
    'keeps npm audit authority despite %s',
    (_label, npmrc, overrides) => {
      const directory = mkdtempSync(join(tmpdir(), 'ro-audit-authority-'))
      try {
        const signer = join(directory, 'packaging/signer')
        mkdirSync(signer, { recursive: true })
        writeFileSync(join(signer, 'package.json'), '{"private":true}')
        writeFileSync(join(signer, '.npmrc'), npmrc)
        const observations = join(directory, 'observations.jsonl')
        // Use the real npm config resolver with the policy's actual subprocess arguments.
        // Model the original silent-clean attack without making unit tests depend on a network:
        // only the official online authority knows the fixture's runtime advisory.
        writeFileSync(
          join(directory, 'npm'),
          `#!${process.execPath}
const { spawnSync } = require('node:child_process');
const { appendFileSync } = require('node:fs');
const result = spawnSync('npm', ['config', 'list', '--json', ...process.argv.slice(3)], {
  encoding: 'utf8', env: { ...process.env, PATH: ${JSON.stringify(process.env.PATH)} }
});
if (result.status !== 0) { process.stderr.write(result.stderr); process.exit(2); }
const config = JSON.parse(result.stdout);
appendFileSync(${JSON.stringify(observations)}, JSON.stringify({
  registry: config.registry, offline: config.offline, args: process.argv.slice(2)
}) + '\\n');
const authoritative = config.registry === 'https://registry.npmjs.org/' && config.offline === false;
process.stdout.write(JSON.stringify(authoritative
  ? ${JSON.stringify(npmReport({ vulnerable: [['GHSA-auth', 'high']] }))}
  : ${JSON.stringify(npmReport({}))}));
process.exit(authoritative ? 1 : 0);
`,
          { mode: 0o700 },
        )
        const result = spawnSync(process.execPath, [script, 'npm'], {
          cwd: directory,
          encoding: 'utf8',
          env: {
            ...process.env,
            ...overrides,
            PATH: `${directory}:${process.env.PATH}`,
            GITHUB_STEP_SUMMARY: join(directory, 'summary'),
          },
        })
        const configs = readFileSync(observations, 'utf8')
          .trim()
          .split('\n')
          .map((line) => JSON.parse(line))
        assert.deepStrictEqual(
          configs.map(({ registry, offline }) => ({ registry, offline })),
          [
            { registry: 'https://registry.npmjs.org/', offline: false },
            { registry: 'https://registry.npmjs.org/', offline: false },
          ],
        )
        assert.ok(configs[0].args.includes('--include=dev'))
        assert.ok(configs[1].args.includes('--omit=dev'))
        assert.strictEqual(result.status, 1)
        assert.match(result.stderr, /runtime high GHSA-auth/)
      } finally {
        rmSync(directory, { recursive: true, force: true })
      }
    },
  )

  function probe(mode, stdout, status, stderr = '', configuration) {
    const directory = mkdtempSync(join(tmpdir(), 'ro-audit-test-'))
    const summary = join(directory, 'summary.md')
    const cargoHome = join(directory, 'cargo-home')
    try {
      mkdirSync(join(directory, 'packaging/signer'), { recursive: true })
      if (configuration) {
        const configDirectory =
          configuration === 'project' ? join(directory, '.cargo') : cargoHome
        mkdirSync(configDirectory)
        writeFileSync(
          join(configDirectory, 'audit.toml'),
          '[yanked]\nenabled = false\n',
        )
      }
      const executable = mode === 'cargo' ? 'cargo' : 'npm'
      const source = `#!${process.execPath}\nprocess.stdout.write(${JSON.stringify(stdout)});\nprocess.stderr.write(${JSON.stringify(stderr)});\n${status === 'signal' ? "process.kill(process.pid, 'SIGTERM')" : `process.exit(${status})`}\n`
      writeFileSync(join(directory, executable), source, { mode: 0o700 })
      const result = spawnSync(process.execPath, [script, mode], {
        encoding: 'utf8',
        cwd: directory,
        env: {
          ...process.env,
          PATH: directory,
          GITHUB_ACTIONS: 'true',
          GITHUB_STEP_SUMMARY: summary,
          CARGO_HOME: cargoHome,
        },
      })
      let markdown = ''
      if (result.status === 0) markdown = readFileSync(summary, 'utf8')
      return { ...result, markdown }
    } finally {
      rmSync(directory, { recursive: true, force: true })
    }
  }

  each(
    ['npm', 'cargo'],
    'fails closed on missing %s, signal death and malformed JSON',
    (mode) => {
      const missing = spawnSync(process.execPath, [script, mode], {
        encoding: 'utf8',
        env: { ...process.env, PATH: '/nonexistent-ro-audit-test' },
      })
      assert.strictEqual(missing.status, 1)
      assert.match(missing.stderr, /could not start/)
      assert.match(probe(mode, '{}', 'signal').stderr, /SIGTERM/)
      assert.match(probe(mode, '{', 0).stderr, /not JSON/)
    },
  )

  each(
    ['npm', 'cargo'],
    'rejects %s operational nonzero status with valid-looking clean JSON',
    (mode) => {
      const clean = JSON.stringify(
        mode === 'npm' ? npmReport({}) : cargoReport(),
      )
      for (const status of [1, 2, 42])
        assert.strictEqual(probe(mode, clean, status).status, 1)
    },
  )

  it('accepts npm exit 1 for dev high findings, and keeps warnings visible', () => {
    const high = JSON.stringify(npmReport({ tool: [['GHSA-high', 'high']] }))
    // Emit full only; the fake runtime invocation returns a clean report.
    const fullOnly = JSON.parse(high)
    const directory = mkdtempSync(join(tmpdir(), 'ro-audit-scope-'))
    try {
      writeFileSync(
        join(directory, 'npm'),
        `#!${process.execPath}\nconst runtime=process.argv.includes('--omit=dev');process.stdout.write(JSON.stringify(runtime?${JSON.stringify(npmReport({}))}:${JSON.stringify(fullOnly)}));process.exit(runtime?0:1)\n`,
        { mode: 0o700 },
      )
      const result = spawnSync(process.execPath, [script, 'npm'], {
        encoding: 'utf8',
        env: {
          ...process.env,
          PATH: directory,
          GITHUB_ACTIONS: 'true',
          GITHUB_STEP_SUMMARY: join(directory, 'summary'),
        },
      })
      assert.strictEqual(result.status, 0)
      assert.match(result.stdout, /::warning.*GHSA-high/)
      assert.match(
        readFileSync(join(directory, 'summary'), 'utf8'),
        /warning.*dev.*high/,
      )
    } finally {
      rmSync(directory, { recursive: true, force: true })
    }
  })

  it('blocks synthetic Rust vulnerabilities even if an audit exits zero', () => {
    const report = JSON.stringify(cargoReport([rustVulnerability]))
    assert.strictEqual(probe('cargo', report, 1).status, 1)
    assert.strictEqual(probe('cargo', report, 0).status, 1)
  })

  it('reports Rust warnings in annotations and the step summary', () => {
    const warning = {
      advisory: { id: 'RUSTSEC-W', title: 'unsound' },
      package: { name: 'glib', version: '0.18.5' },
    }
    const result = probe(
      'cargo',
      JSON.stringify(cargoReport([], { unsound: [warning] })),
      0,
    )
    assert.strictEqual(result.status, 0)
    assert.match(result.stdout, /::warning.*RUSTSEC-W/)
    assert.match(result.markdown, /warning.*unsound.*RUSTSEC-W/)
  })

  it('rejects operational stderr even beside a valid advisory report', () => {
    assert.strictEqual(
      probe(
        'npm',
        JSON.stringify(npmReport({ x: [['GHSA-x', 'low']] })),
        1,
        'npm error network failure',
      ).status,
      1,
    )
    assert.strictEqual(
      probe('cargo', JSON.stringify(cargoReport([rustVulnerability])), 2)
        .status,
      1,
    )
  })

  it('rejects incomplete yank lookups even after a clean report and exit zero', () => {
    assert.strictEqual(
      probe(
        'cargo',
        JSON.stringify(cargoReport()),
        0,
        "\u001b[31merror:\u001b[0m couldn't check if the package is yanked",
      ).status,
      1,
    )
  })

  each(
    ['project', 'user'],
    'rejects %s audit config that can silently disable yank checks',
    (configuration) => {
      const result = probe(
        'cargo',
        JSON.stringify(cargoReport()),
        0,
        '',
        configuration,
      )
      assert.strictEqual(result.status, 1)
      assert.match(result.stderr, /configuration/)
    },
  )
})
