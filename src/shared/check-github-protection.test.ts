import { describe, expect, it } from 'vitest'

import {
  REQUIRED_CHECKS,
  protectionErrors,
} from '../../scripts/check-github-protection.mjs'

const ruleset = (target: string, ref: string, rules: object[]) => ({
  target,
  enforcement: 'active',
  bypass_actors: [] as object[] | undefined,
  conditions: { ref_name: { include: [ref], exclude: [] as string[] } },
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
          required_status_checks: REQUIRED_CHECKS.map((context: string) => ({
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
  repositorySecrets: [] as string[],
  immutableReleases: true,
})

describe('protectionErrors', () => {
  it('accepts the documented setup', () => {
    expect(protectionErrors(protectedState())).toEqual([])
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
      expect(protectionErrors(state)).toHaveLength(6)
    }
  })

  it('reports each missing protection', () => {
    const cases: [
      (state: ReturnType<typeof protectedState>) => void,
      RegExp,
    ][] = [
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
      expect(errors).toHaveLength(1)
      expect(errors[0]).toMatch(message)
    }
  })
})
