// A run's log (cli/DESIGN.md 2.6): every line the run printed, kept in its folder, and `fero logs`,
// which reads it from another terminal or after the run has ended.
import fs from 'node:fs'
import path from 'node:path'
import { FIRST } from '../server/config.ts'
import { folderOf } from '../server/folder.ts'
import { type Ask, Asked, type Command } from './ask.ts'
import { runs } from './door.ts'
import { AS, runCalled, runHere } from './find.ts'
import { json, note, say } from './out.ts'
import { homeOf, runNamed, settings } from './place.ts'

/** The most a log holds before a new one is begun, in bytes; the one before it is kept as `log.1`. */
const FULL = 10_000_000
/** How often a followed log is looked at, in ms. */
const LOOK_MS = 200

const fileOf = (folder: string): string => path.join(folder, 'log')
const olderOf = (folder: string): string => path.join(folder, 'log.1')

/** Opens the log of the run in `folder`, and gives what adds a line to it. A log that can't be written stops nothing. */
export const openLog = (folder: string, full: number = FULL): ((who: string, text: string) => void) => {
  const file = fileOf(folder)
  let fd = fs.openSync(file, 'a')
  let size = fs.fstatSync(fd).size
  let told = false
  return (who, text) => {
    const line = Buffer.from(`${new Date().toISOString()}\t${who}\t${text}\n`)
    try {
      if (size > 0 && size + line.length > full) {
        fs.renameSync(file, olderOf(folder))
        fs.closeSync(fd)
        fd = fs.openSync(file, 'a')
        size = 0
      }
      size += fs.writeSync(fd, line)
    } catch (e) {
      if (!told) note(`fero: fero logs will lack lines: ${e instanceof Error ? e.message : String(e)}`)
      told = true
    }
  }
}

/** Prints one line of a log: when, who (a server's number, or what the run did), and the text. */
const print = (line: string, asJson: boolean): void => {
  const [at = '', who = '', ...text] = line.split('\t')
  const when = new Date(at)
  if (asJson) { say(json({ at, ...(/^\d+$/.test(who) ? { server: Number(who) } : { about: who }), text: text.join('\t') })); return }
  const day = when.toDateString() === new Date().toDateString() ? '' : `${when.toLocaleDateString('sv')} `
  say(`${day}${when.toLocaleTimeString('sv')}  ${who.padEnd(7)}  ${text.join('\t')}`)
}

/** The whole lines after `at` in an open file, and where they end. */
const linesFrom = (fd: number, at: number): { lines: string[], end: number } => {
  const bytes = Buffer.alloc(Math.max(0, fs.fstatSync(fd).size - at))
  const got = bytes.subarray(0, fs.readSync(fd, bytes, 0, bytes.length, at))
  const end = got.lastIndexOf(10) + 1
  return { lines: end === 0 ? [] : got.toString('utf8', 0, end - 1).split('\n'), end: at + end }
}

/** Prints the last `last` lines of the log in `folder`, then each new one until `ended` or Ctrl-C. */
const follow = async (folder: string, last: number, asJson: boolean, ended: () => boolean): Promise<void> => {
  let fd = fs.openSync(fileOf(folder), 'r')
  let { lines, end } = linesFrom(fd, 0)
  if (lines.length < last && fs.existsSync(olderOf(folder))) lines = [...fs.readFileSync(olderOf(folder), 'utf8').split('\n').slice(0, -1), ...lines]
  for (const l of lines.slice(-last)) print(l, asJson)
  let off = false
  for (const sig of ['SIGINT', 'SIGTERM'] as const) process.once(sig, () => { off = true })
  for (;;) {
    // Asked before the read, so that the last lines of a run that ends are read too.
    const over = ended()
    const more = linesFrom(fd, end)
    for (const l of more.lines) print(l, asJson)
    end = more.end
    if (fs.statSync(fileOf(folder)).ino !== fs.fstatSync(fd).ino) {
      // It was full, and became `log.1`: what it got after the read above, then the new one.
      for (const l of linesFrom(fd, end).lines) print(l, asJson)
      fs.closeSync(fd)
      fd = fs.openSync(fileOf(folder), 'r')
      end = 0
      continue
    }
    if (over || off) return
    await new Promise((resolve) => { setTimeout(resolve, LOOK_MS) })
  }
}

/** Whether the process `pid` has ended. */
const dead = (pid: number): boolean => { try { process.kill(pid, 0); return false } catch { return true } }

/** The folder of the run a command names, and the run's process while it is up. */
const placeOf = async (ask: Ask): Promise<{ folder: string, pid: number | null }> => {
  const c = settings()
  const all = await runs()
  const [word] = ask.names
  const as = ask.flags['as']
  const r = word === undefined ? runHere(all, c, as) : runCalled(all, word, runNamed(c, as))
  if (r !== undefined) {
    if (r.servers.some((s) => s.pid === r.pid)) throw new Asked('this server was started by node alone, and prints in its own terminal', 'Start it with fero run to keep a log.')
    return { folder: r.dir, pid: r.pid }
  }
  if (word !== undefined) throw new Asked(`nothing called ${word} runs here`, 'See what runs with fero ls. To read the log of a run that ended, go to its project\'s folder.')
  const run = runNamed(c, as) ?? FIRST
  const folder = folderOf(homeOf(c).folder, run)
  if (!fs.existsSync(fileOf(folder))) throw new Asked(fs.existsSync(folder) ? 'node alone ran here, which keeps no log' : run === FIRST ? 'nothing has run in this folder yet' : `this folder has had no run ${run}`, `Start one with fero run${run === FIRST ? '' : ` --as ${run}`}.`)
  return { folder, pid: null }
}

export const logs: Command = {
  name: 'logs',
  words: '[project]',
  about: 'what a run printed, and each new line until Ctrl-C',
  flags: { as: AS, last: { value: '<lines>', about: 'print that many of the last lines, and end' } },
  more: ['fero logs             this folder\'s run, up or ended', 'fero logs --last 50   its last 50 lines, and no more'],
  run: async (ask) => {
    const last = ask.flags['last'] === undefined ? 200 : Number(ask.flags['last'])
    if (!Number.isSafeInteger(last) || last < 1) throw new Asked(`--last ${ask.flags['last']} is no number of lines`, 'Give a whole number, as in --last 50.')
    const { folder, pid } = await placeOf(ask)
    await follow(folder, last, ask.json, () => ask.flags['last'] !== undefined || pid === null || dead(pid))
    return 0
  },
}
