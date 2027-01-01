// The process a saved call runs again in (again.ts starts it): one call, the app's file, and
// nothing outside.
import { isDeepStrictEqual } from 'node:util'
import { appIn } from './app.ts'
import { type Forked, fork } from './fork.ts'
import { alone } from './host.ts'
import { shut } from './outside.ts'
import { type Code, type Played, play } from './play.ts'
import { type Saved, cutOf, savedIn } from './saved.ts'
import type { Ask, Over } from './again.ts'

/** How long a handler that waits for something outside fero is given to go on, in ms. */
const PATIENCE = 2000

/** `code` with each error a handler lets through looked at: Node's own word for a file or a program it kept from it. */
const watched = (code: Code, tried: (to: string) => void): Code => ({
  ...code,
  methods: code.methods && Object.fromEntries(Object.entries(code.methods).map(([name, m]) => [name, {
    ...m,
    run: async (...of: Parameters<typeof m.run>) => {
      try {
        return await m.run(...of)
      } catch (e) {
        const { code: why, permission, resource } = (e ?? {}) as { code?: unknown, permission?: string, resource?: string }
        if (why === 'ERR_ACCESS_DENIED') tried(permission === 'FileSystemWrite' ? `writes ${resource}` : `needs ${permission}`)
        throw e
      }
    },
  }])),
})

const reached = new Set<string>()
const tried = (to: string): void => { reached.add(to) }

/** The call over what it was told then. */
const run = async (call: Saved, file: string): Promise<Over> => {
  const code = watched(await appIn(file, call.table, call.rows), tried)
  return alone(async (client) => {
    const go = async (): Promise<Played['differs']> => (await play(cutOf(call), code, { client, patience: PATIENCE })).differs
    const differs = await go()
    return { differs, repeats: isDeepStrictEqual(await go(), differs) }
  })
}

const say = process.send?.bind(process)
// The app's file finds no parent of its own here.
Object.assign(process, { send: undefined })
process.once('message', ({ text, file, on }: Ask) => {
  shut(tried)
  const made = async (): Promise<Over | Forked> => on ? fork(savedIn(text), file) : run(savedIn(text), file)
  made().then((ran) => ({ ran: { ...ran, reached: [...reached] } }), (e: unknown) => ({ error: e instanceof Error ? e.message : String(e) }))
    .then((m) => say?.(m, undefined, undefined, () => { process.exit(0) }))
})
