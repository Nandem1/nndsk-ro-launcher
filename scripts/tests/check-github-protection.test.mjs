import assert from 'node:assert/strict'
import { describe, it } from 'node:test'

import {
  REQUIRED_CHECKS,
  protectionErrors,
} from '../check-github-protection.mjs'

const ruleset = (target, ref, rules) => ({
  target,
  enforcement: 'active',
  bypass_actors: [],
  conditions: { ref_name: { include: [ref], exclude: [] } },
  rules,
})

const protectedState = () => ({
  rulesets: [
    ruleset('branch', '~DEFAULT_BRANCH', [
      { type: 'pull_request' },
      { type: 'non_fast_forward' },
      { type: 'deletion' },
      {
        type: 'required_status_checks',
        parameters: {
          required_status_checks: REQUIRED_CHECKS.map((context) => ({
            context,
          })),
        },
      },
    ]),
    ruleset('tag', 'refs/tags/v*.*.*', [
      { type: 'update' },
      { type: 'deletion' },
    ]),
  ],
  environment: {
    protection_rules: [{ type: 'required_reviewers', reviewers: [{}] }],
    deployment_branch_policy: { custom_branch_policies: true },
  },
  policies: [{ name: 'v*.*.*', type: 'tag' }],
  environmentSecrets: ['TAURI_SIGNING_PRIVATE_KEY'],
  repositorySecrets: [],
  immutableReleases: true,
})

describe('protectionErrors', () => {
  it('accepts the documented setup', () => {
    assert.deepStrictEqual(protectionErrors(protectedState()), [])
  })

  it('treats a bypass, a hidden bypass list or a disabled ruleset as no protection', () => {
    for (const change of [
      { bypass_actors: [{ actor_type: 'RepositoryRole' }] },
      { bypass_actors: undefined },
      { enforcement: 'evaluate' },
      {
        conditions: {
          ref_name: { include: ['~DEFAULT_BRANCH'], exclude: ['refs/heads/*'] },
        },
      },
    ]) {
      const state = protectedState()
      state.rulesets[0] = { ...state.rulesets[0], ...change }
      assert.strictEqual(protectionErrors(state).length, 6)
    }
  })

  it('reports each missing protection', () => {
    const cases = [
      [(s) => s.rulesets[1].rules.shift(), /blocks update/],
      [(s) => (s.environment.protection_rules = []), /no approval/],
      [(s) => s.policies.push({ name: 'main', type: 'branch' }), /only v/],
      [(s) => (s.policies[0].type = 'branch'), /only v/],
      [(s) => (s.environmentSecrets = []), /is missing/],
      [
        (s) => s.repositorySecrets.push('TAURI_SIGNING_PRIVATE_KEY_PASSWORD'),
        /repository secret/,
      ],
      [(s) => (s.immutableReleases = false), /immutable/],
    ]
    for (const [change, message] of cases) {
      const state = protectedState()
      change(state)
      const errors = protectionErrors(state)
      assert.strictEqual(errors.length, 1)
      assert.match(errors[0], message)
    }
  })
})
