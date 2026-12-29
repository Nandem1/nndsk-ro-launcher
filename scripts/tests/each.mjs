import { it } from 'node:test'
import { format } from 'node:util'

/** One test per case; a case that is a list becomes the arguments. */
export function each(cases, name, run) {
  for (const value of cases) {
    const args = Array.isArray(value) ? value : [value]
    it(format(name, ...args), () => run(...args))
  }
}
