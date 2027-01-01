// The process a saved call runs again in (again.ts starts it): one call, the app's file, and
// nothing outside.
import { inspect, isDeepStrictEqual } from 'node:util'
import { appIn } from './app.ts'
import type { Call } from './cut.ts'
import { fork } from './fork.ts'
import { callOf } from './front.ts'
import { alone } from './host.ts'
import { isStopped, shut } from './outside.ts'
import { type Code, type Played, play } from './play.ts'
import { type Saved, cutOf, save, savedIn, textOf } from './saved.ts'
import type { Keep, Kept, Over, Rerun } from './again.ts'

/** How long a handler that waits for something outside fero is given to go on, in ms. */
const PATIENCE = 2000

const reached = new Set<string>()
const tried = (to: string): void => { reached.add(to) }
/** Looks for Node's own word for a file or a program it kept from the code. */
const denied = (e: unknown): void => {
  const { code, permission, resource } = (e ?? {}) as { code?: unknown, permission?: string, resource?: string }
  if (code === 'ERR_ACCESS_DENIED') tried(permission === 'FileSystemWrite' ? `writes ${resource}` : `needs ${permission}`)
}

/** `code` with each error a handler lets through looked at. */
const watched = (code: Code): Code => ({
  ...code,
  methods: code.methods && Object.fromEntries(Object.entries(code.methods).map(([name, m]) => [name, {
    ...m,
    run: async (...of: Parameters<typeof m.run>) => {
      try {
        return await m.run(...of)
      } catch (e) {
        denied(e)
        throw e
      }
    },
  }])),
})

/** What the app's code threw where nothing caught it, the first time: a live server's process ends there. */
let threw: string | null = null
const uncaught = (e: unknown): void => {
  denied(e)
  if (!isStopped(e)) threw ??= (e instanceof Error ? e.stack ?? String(e) : inspect(e)).split('\n').filter((l) => !/^ +at .*\bnode:/.test(l)).join('\n')
}
process.on('uncaughtException', uncaught)

/** Once nothing of the app's is left to come, a timer or a promise, or it has had as long as a handler is given. */
const quiet = (): Promise<unknown> => new Promise((ok) => {
  process.once('beforeExit', ok)
  setTimeout(ok, PATIENCE).unref()
})

/** What the app's file gives a call's resource. */
const codeOf = async (file: string, { table, rows }: Call): Promise<Code> => watched(await appIn(file, table, rows))

/** The call over what it was told then. */
const run = async (call: Saved, file: string): Promise<Over> => {
  const code = await codeOf(file, call)
  return alone(async (client) => {
    const go = async (): Promise<Played['differs']> => (await play(cutOf(call), code, { client, patience: PATIENCE })).differs, differs = await go()
    return { differs, repeats: isDeepStrictEqual(await go(), differs) }
  })
}

/** A recording's call, kept. */
const keep = async ({ files, name, hide, file }: Keep): Promise<Pick<Kept, 'text' | 'hidden'>> => {
  const found = callOf(files, name)
  if (found === null || !('call' in found)) throw new Error('the recording no longer has the call')
  const code = await codeOf(file, found.call), { saved, hidden } = await alone((client) => save(found.call, code, { client, patience: PATIENCE }, hide))
  return { text: textOf(saved), hidden }
}

const say = process.send?.bind(process)
// The app's file finds no parent of its own here.
Object.assign(process, { send: undefined })
process.once('message', (ask: Rerun | Keep) => {
  shut(tried)
  const made = async (): Promise<object> => {
    const ran = 'files' in ask ? await keep(ask) : ask.on ? await fork(savedIn(ask.text), ask.file, uncaught) : await run(savedIn(ask.text), ask.file)
    await quiet()
    return { ...ran, threw, reached: [...reached] }
  }
  made().then((ran) => ({ ran }), (e: unknown) => ({ error: e instanceof Error ? e.message : String(e) }))
    .then((m) => say?.(m, undefined, undefined, () => { process.exit(0) }))
})
