// The test side of the TypeScript marker: a runner loads it first, with
// `node --import ./client/src/rule-env.ts ...`. No module of the client imports it.
//
// RULE_OFF=<id> switches the rule off in TypeScript. No Rust reads the variable: the
// world's runner reads it and passes the id on to the module (`rule_off`, world/wasm.ts).
// RULE_OFF=<id>:ts switches only the TypeScript sites and RULE_OFF=<id>:rust only the Rust ones, so a rule with a site on each side can be
// planted one half at a time (the server page's gate 17; client DESIGN 5.4).
//
// When the process ends and the switched rule's TypeScript marker was reached at least
// once, it makes the empty file named by RULE_HIT_FILE, so a runner can tell "no test
// reaches this rule" from "tests reach it and stay green".
import { writeFileSync } from 'node:fs'
import { switchOff, offHits } from './rule.ts'

/** The id RULE_OFF switches off in TypeScript, or '' when it names none here. */
export const tsOff = (value: string | undefined): string => {
  if (value === undefined || value === '') return ''
  if (value.endsWith(':rust')) return ''
  return value.endsWith(':ts') ? value.slice(0, -3) : value
}

const id = tsOff(process.env.RULE_OFF)
if (id !== '') {
  switchOff(id)
  const file = process.env.RULE_HIT_FILE
  if (file) process.on('exit', () => { if (offHits() > 0) writeFileSync(file, '') })
}
