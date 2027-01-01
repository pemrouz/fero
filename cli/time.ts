// A moment, as a person types it after `--at` or `--since` and as it is shown (cli/DESIGN.md 1.1), by
// this computer's clock.
import { durationMs } from '../client/src/duration.ts'
import { Asked } from './ask.ts'

const HINT = 'Give it as 14:05, as 1h for an hour ago, or as "2027-01-31 14:05".'
const CLOCK = /^(\d{1,2}):(\d\d)(?::(\d\d))?$/
const DATE = /^(\d{4})-(\d\d)-(\d\d)(?:[T ](\d\d:\d\d(?::\d\d(?:\.\d+)?)?(?:Z|[+-]\d\d:\d\d)?))?$/

/** The moment `word` names: a length of time ago, the last time the clock said so, or a date. */
export const momentOf = (flag: string, word: string, now = Date.now()): Date => {
  const ago = durationMs(word, now)
  if (ago !== null) return new Date(now - ago)
  const [clock, date] = [CLOCK.exec(word), DATE.exec(word)]
  const at = new Date(now)
  if (clock !== null && Number(clock[1]) < 24 && Number(clock[2]) < 60 && Number(clock[3] ?? 0) < 60) {
    at.setHours(Number(clock[1]), Number(clock[2]), Number(clock[3] ?? 0), 0)
    if (at.getTime() > now) at.setDate(at.getDate() - 1)
    return at
  }
  // The library takes 31 February for 3 March.
  if (date !== null && Number(date[3]) <= new Date(Number(date[1]), Number(date[2]), 0).getDate()) {
    at.setTime(Date.parse(`${date[1]}-${date[2]}-${date[3]}T${date[4] ?? '00:00'}`))
    if (at.getTime() > now) throw new Asked(`--${flag} ${word} is still to come`, HINT)
    if (!Number.isNaN(at.getTime())) return at
  }
  throw new Asked(`--${flag} ${word} is no time`, HINT)
}

/** A moment to the second, with its date unless it is today's: `14:05:12`, `2027-01-31 14:05:12`. */
export const clockOf = (ms: number, now = Date.now()): string => {
  const two = (n: number): string => String(n).padStart(2, '0')
  const at = new Date(ms), day = (d: Date): string => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`
  const time = [at.getHours(), at.getMinutes(), at.getSeconds()].map(two).join(':')
  return day(at) === day(new Date(now)) ? time : `${day(at)} ${time}`
}
