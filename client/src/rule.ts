// The rule marker, in TypeScript (client DESIGN 4.1; the server page's 4.1).
//
// A rule is one record of the ledger (spec/ledger.json). The code that holds a rule is
// wrapped in one call with the rule's id, so the scan (tools/rule-scan.mjs) can list where
// each rule lives, and a test run can switch one rule off.
//
//   rule('open.6', () => { answerDestroyed(inFlight) })                       a block: off skips it
//   if (!rule('world.1', () => bound(name), true)) throw unbound(name)        a guard: off lets all through
//   const s = rule('stream-numbers.15', () => runs.newStream(), life.stream)  a value: off gives the plain one
//
// So "switched off" means one thing: the body is not run, and the third argument stands in
// for it (nothing, for a block).
//
// Cost when no rule is off: the call, one compare, and the body's call.
//
// This file reads nothing from the system, so a browser loads it as it is. A test run
// switches a rule off with switchOff(id); rule-env.ts does that from the RULE_OFF
// environment variable. It sits here because the server imports the client's
// stream code and this file, and the client imports nothing of the server's (BUILD 2.1).

let off = ''
let hits = 0

export function rule(id: string, body: () => void): void
export function rule<T>(id: string, body: () => T, offValue: T): T
export function rule<T>(id: string, body: () => T, offValue?: T): T | undefined {
  if (off !== '' && id === off) { hits++; return offValue }
  return body()
}

/** A marker's body that holds no state, so asking it makes nothing: `rule(id, on, false)`. */
export const on = (): boolean => true

/** Switch one rule off, by id. It stays off until switchAllOn(). */
export const switchOff = (id: string): void => { off = id; hits = 0 }
/** Switch every rule back on. */
export const switchAllOn = (): void => { off = '' }
/** How many times the switched-off rule's marker was reached. */
export const offHits = (): number => hits
