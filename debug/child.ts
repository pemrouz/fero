// The process a call runs again in (again.ts starts it): one call, the app's file, and
// nothing outside.
import { inspect, isDeepStrictEqual } from 'node:util'
import { type App, appIn } from './app.ts'
import type { Call, Cut } from './cut.ts'
import { textOf } from './file.ts'
import { type Forked, fork } from './fork.ts'
import { callOf } from './front.ts'
import { alone } from './host.ts'
import { isStopped, shut } from './outside.ts'
import { type Code, type Played, play } from './play.ts'
import { hear, silently } from './prints.ts'
import { cutOf, plain, runs, save, savedIn } from './saved.ts'
import type { Filed, From, Keep, Over, Rerun } from './again.ts'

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

const say = process.send?.bind(process)
// The app's file finds no parent of its own here.
Object.assign(process, { send: undefined })

hear((printed) => { say?.({ printed }) })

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

/** What the app's file gives a call's resource. A file is loaded once. */
const codeOf = async (file: string, { table, rows }: Call): Promise<App> => {
  const app = await appIn(file, table, rows)
  return { ...app, ...watched(app) }
}

const callIn = (from: From): Cut => {
  if (typeof from === 'string') return cutOf(savedIn(from))
  const found = callOf(from.files, from.name)
  if (found === null || !('call' in found)) throw new Error('the recording no longer has the call')
  return found.call
}

/** The call over what it was told then: plain, and whole where it differs so. */
const run = async ({ from, file }: Rerun): Promise<Over> => {
  const call = callIn(from), code = await codeOf(file, call)
  return alone(async (client) => {
    const host = { client, patience: PATIENCE }, short = call.plain ? call : plain(call)
    const go = async (): Promise<Played['differs']> => {
      const { differs } = await play(short, code, host)
      return differs !== null && short !== call && (await silently(() => play(call, code, host))).differs === null ? null : differs
    }
    const differs = await go()
    return { differs, repeats: isDeepStrictEqual(await silently(go), differs) }
  })
}

/** The call run on past what differs. */
const runOn = async ({ from, file, rows }: Rerun): Promise<Forked> => {
  const call = callIn(from), code = await codeOf(file, call)
  const saved = typeof from === 'string' ? savedIn(from) : (await silently(() => alone((client) => runs(plain(call), code, { client, patience: PATIENCE })))).saved
  return fork(saved, code, uncaught, rows)
}

/** The call, kept. */
const keep = async ({ from, hide, file }: Keep): Promise<Omit<Filed, 'reached' | 'threw'>> => {
  const call = callIn(from), code = await codeOf(file, call), { file: kept, ...rest } = await silently(() => alone((client) => save(call, code, { client, patience: PATIENCE }, hide)))
  return { text: textOf(kept), ...rest }
}

process.once('message', (ask: Rerun | Keep) => {
  setInterval(() => say?.({}), 1000).unref()
  shut(tried)
  const made = async (): Promise<object> => {
    const ran = 'hide' in ask ? await keep(ask) : ask.on ? await runOn(ask) : await run(ask)
    await quiet()
    return { ...ran, threw, reached: [...reached] }
  }
  made().then((ran) => ({ ran }), (e: unknown) => ({ error: e instanceof Error ? e.message : String(e) }))
    .then((m) => say?.(m, undefined, undefined, () => { process.exit(0) }))
})
