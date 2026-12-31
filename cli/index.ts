#!/usr/bin/env node
// `fero`, the command (cli/DESIGN.md): the table of commands, and the one place that ends the
// process. Exit codes: 0 done, 1 it failed, 2 it was asked wrongly (1.3).
import { FeroError } from '../client/src/error.ts'
import { nearest } from '../server/config.ts'
import { Asked, COMMON, type Command, Failed, read, usage } from './ask.ts'
import { exec } from './exec.ts'
import { init } from './init.ts'
import { logs } from './logs.ts'
import { ls } from './ls.ts'
import { json, say, table, wrong } from './out.ts'
import { call, get, remove, set, watch } from './rows.ts'
import { run } from './run.ts'

const help: Command = {
  name: 'help',
  words: '[command]',
  about: 'show every command, or one',
  run: (ask) => {
    const name = ask.names[0]
    if (ask.json) {
      say(json((name === undefined ? COMMANDS : [named(name)]).map((c) => ({ name: c.name, words: c.words, about: c.about, flags: { ...c.flags, ...COMMON } }))))
    } else if (name === undefined) {
      say('fero <command>')
      say('')
      for (const l of table(['', ''], COMMANDS.map((c) => [`  ${c.name} ${c.words}`, c.about])).slice(1)) say(l)
      say('')
      say('fero help <command> shows one, with examples. --json prints what a program reads.')
    } else about(named(name))
    return Promise.resolve(0)
  },
}

const COMMANDS: readonly Command[] = [init, run, exec, ls, logs, get, set, remove, call, watch, help]

/** One command's help. */
const about = (c: Command): void => {
  say(`${usage(c)}`)
  say(`  ${c.about}`)
  if (c.more !== undefined) { say(''); for (const l of c.more) say(`  ${l}`) }
  say('')
  for (const l of table(['', ''], Object.entries({ ...c.flags, ...COMMON }).map(([k, f]) => [`  --${k}${f.value === undefined ? '' : ` ${f.value}`}`, f.about])).slice(1)) say(l)
}

const named = (word: string): Command => {
  const c = COMMANDS.find((x) => x.name === word)
  if (c !== undefined) return c
  const near = nearest(word, COMMANDS.map((x) => x.name))
  throw new Asked(`there is no command ${word}`, near === null ? 'See them all with fero help.' : `Did you mean fero ${near}?`)
}

const main = async (words: readonly string[]): Promise<number> => {
  const [first = 'help', ...rest] = words
  const c = named(first === '--help' || first === '-h' ? 'help' : first)
  const ask = read(c, rest)
  if (ask.flags['help'] === undefined) return c.run(ask)
  about(c)
  return 0
}

// Whoever read the output has gone, as `head` does: the command ends as if it was told to stop.
let cut = false
for (const out of [process.stdout, process.stderr]) {
  out.on('error', () => {
    if (cut) return
    cut = true
    if (!process.emit('SIGTERM', 'SIGTERM')) process.exit()
  })
}

try {
  process.exitCode = await main(process.argv.slice(2))
} catch (e) {
  if (e instanceof Asked) { wrong(e.message, e.hint); process.exitCode = e instanceof Failed ? 1 : 2 }
  else if (e instanceof FeroError && e.outcome === 'unknown') {
    wrong(`no answer came, so it may have happened or not (${e.code})`, 'Read the row before you try again.')
    process.exitCode = 1
  } else if (e instanceof FeroError) {
    // What a method threw is the app's own words. A list of methods is in the hint already.
    const why = e.reason === undefined || e.hint.includes(e.reason) ? '' : `: ${e.reason}`
    wrong(e.message.replace(' config (refused):', '') + why, e.hint)
    process.exitCode = e.code === 'config' ? 2 : 1
  } else { wrong(e instanceof Error ? e.message : String(e), ''); process.exitCode = 1 }
}
