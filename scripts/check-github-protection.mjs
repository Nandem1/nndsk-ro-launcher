#!/usr/bin/env node
// Read-only check that GitHub still protects main, the release tags, the signing environment and
// published releases. It never changes a setting: the setup lives in docs/features/UPDATER.md.
//
// Needs `gh` signed in with an account that administers the repository; GitHub hides bypass lists
// and environment secrets from anyone else, and a hidden answer must not look like a safe one.
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const REPO = 'repos/Nandem1/nndsk-ro-launcher'
export const REQUIRED_CHECKS = [
  'quality',
  'npm-dependency-audit',
  'rustsec-dependency-audit',
]
const TAG_PATTERN = 'v*.*.*'
const KEY = 'TAURI_SIGNING_PRIVATE_KEY'

/** Rules of the active, bypass-free rulesets that cover exactly `ref` for `target`. */
function rulesFor(rulesets, target, refs) {
  return rulesets
    .filter(
      (set) =>
        set.target === target &&
        set.enforcement === 'active' &&
        // Absent means GitHub did not show it to this account.
        Array.isArray(set.bypass_actors) &&
        set.bypass_actors.length === 0 &&
        set.conditions?.ref_name?.exclude?.length === 0 &&
        set.conditions.ref_name.include.some((ref) => refs.includes(ref)),
    )
    .flatMap((set) => set.rules)
}

export function protectionErrors(state) {
  const errors = []
  const need = (ok, message) => {
    if (!ok) errors.push(message)
  }

  const main = rulesFor(state.rulesets, 'branch', [
    '~DEFAULT_BRANCH',
    'refs/heads/main',
  ])
  for (const type of ['pull_request', 'non_fast_forward', 'deletion'])
    need(
      main.some((rule) => rule.type === type),
      `main: no ruleset without bypass enforces ${type}`,
    )
  const checks = main
    .filter((rule) => rule.type === 'required_status_checks')
    .flatMap((rule) => rule.parameters.required_status_checks)
    .map((check) => check.context)
  for (const name of REQUIRED_CHECKS)
    need(checks.includes(name), `main: check ${name} is not required`)

  const tags = rulesFor(state.rulesets, 'tag', [`refs/tags/${TAG_PATTERN}`])
  for (const type of ['update', 'deletion'])
    need(
      tags.some((rule) => rule.type === type),
      `tags ${TAG_PATTERN}: no ruleset without bypass blocks ${type}`,
    )

  const reviewers = (state.environment.protection_rules ?? [])
    .filter((rule) => rule.type === 'required_reviewers')
    .flatMap((rule) => rule.reviewers)
  need(reviewers.length > 0, 'release environment: signing needs no approval')
  need(
    state.environment.deployment_branch_policy?.custom_branch_policies ===
      true &&
      state.policies.length === 1 &&
      state.policies[0].type === 'tag' &&
      state.policies[0].name === TAG_PATTERN,
    `release environment: must accept only ${TAG_PATTERN} tags`,
  )
  need(
    state.environmentSecrets.includes(KEY),
    `release environment: ${KEY} is missing`,
  )
  need(
    !state.repositorySecrets.some((name) => name.startsWith(KEY)),
    `${KEY} must not be a repository secret: every workflow could read it`,
  )
  need(state.immutableReleases === true, 'published releases are not immutable')
  return errors
}

function api(path) {
  const result = spawnSync('gh', ['api', `${REPO}/${path}`], {
    encoding: 'utf8',
  })
  if (result.error || result.status !== 0)
    throw new Error(
      `gh api ${path}: ${result.error?.message ?? result.stderr.trim()}`,
    )
  return JSON.parse(result.stdout)
}

function main() {
  const names = (list) => list.map((secret) => secret.name)
  const environment = api('environments/release')
  const errors = protectionErrors({
    rulesets: api('rulesets?per_page=100').map((set) =>
      api(`rulesets/${set.id}`),
    ),
    environment,
    policies: environment.deployment_branch_policy?.custom_branch_policies
      ? api('environments/release/deployment-branch-policies').branch_policies
      : [],
    // Names only; GitHub never returns the values.
    environmentSecrets: names(api('environments/release/secrets').secrets),
    repositorySecrets: names(api('actions/secrets?per_page=100').secrets),
    immutableReleases: api('immutable-releases').enabled,
  })
  if (errors.length > 0) {
    for (const error of errors)
      console.error(`check-github-protection: ${error}`)
    process.exit(1)
  }
  console.log('check-github-protection: ok')
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    main()
  } catch (error) {
    console.error(`check-github-protection: not verified: ${error.message}`)
    process.exit(1)
  }
}
