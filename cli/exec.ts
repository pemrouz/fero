// `fero exec` (cli/DESIGN.md 2.2): a program started as a client of one run of this folder. It is
// told the run by the variable FERO_RUN, which its opens read.
import { spawn } from 'node:child_process'
import os from 'node:os'
import { FIRST } from '../server/config.ts'
import { Asked, type Command, Failed } from './ask.ts'
import { runs } from './door.ts'
import { AS, runHere } from './find.ts'
import { runNamed, settings } from './place.ts'

export const exec: Command = {
  name: 'exec',
  words: '<program> [word...]',
  about: 'start a program as a client of a run here',
  flags: { as: AS },
  passes: 'from the first name',
  more: ['fero exec --as 2 node client.ts   its opens go to that run'],
  run: async (ask) => {
    const c = settings()
    const r = runHere(await runs(), c, ask.flags['as'])
    if (r === undefined) {
      const name = runNamed(c, ask.flags['as']) ?? FIRST
      throw new Asked(name === FIRST ? 'nothing runs in this folder' : `this folder has no run ${name}`, name === FIRST ? 'Start its server first.' : `Start it with fero run --as ${name}.`)
    }
    const [program = '', ...words] = ask.names
    const child = spawn(program, words, { stdio: 'inherit', env: { ...process.env, FERO_RUN: r.run } })
    // A terminal gives its Ctrl-C to the program too, which says when it ends.
    process.on('SIGINT', () => {})
    for (const sig of ['SIGTERM', 'SIGHUP'] as const) process.on(sig, () => { child.kill(sig) })
    return new Promise((resolve, reject) => {
      child.once('error', (e: NodeJS.ErrnoException) => { reject(new Failed(`${program} did not start: ${e.code === 'ENOENT' ? 'there is no such program' : e.message}`, '')) })
      child.once('close', (code, signal) => { resolve(code ?? 128 + (signal === null ? 0 : os.constants.signals[signal])) })
    })
  },
}
