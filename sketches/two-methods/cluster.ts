// Starts, kills and stops an experiment's three servers, and opens its resource as a client.
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { type ChildProcess, spawn } from 'node:child_process'
import { deep, fero } from '../../server/index.ts'
import { ownStreams } from '../../client/src/index.ts'

export const sleep = (ms: number): Promise<void> => new Promise((ok) => { setTimeout(ok, ms) })
export const until = async (what: string, s: number, f: () => boolean): Promise<void> => {
  const end = Date.now() + s * 1000
  while (!f()) {
    if (Date.now() > end) throw new Error(`${what}: not within ${s} s`)
    await sleep(10)
  }
}

interface Srv { child: ChildProcess, out: string, dead: boolean }
export interface Cluster {
  readonly data: any
  readonly handle: any
  /** The server that leads group `g`, or -1. */
  leader(g: number): number
  kill(n: number): Promise<void>
  /** The servers that have died. */
  dead(): number[]
  start(n: number): Promise<void>
  /** The servers' counts, added up. */
  tally(): Record<string, number>
  stop(): Promise<void>
}

export const cluster = async (o: { port: number, app: string, resource: string, deep: boolean, variant: string, dials?: object, from?: string, env?: Record<string, string> }): Promise<Cluster> => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'two-methods-'))
  const project = `tm-${o.port}`
  const srv: (Srv | undefined)[] = []
  const past: Record<string, number>[] = []
  const start = async (n: number): Promise<void> => {
    const child = spawn(process.execPath, ['--force-node-api-uncaught-exceptions-policy=true', path.join(import.meta.dirname, 'server.ts'), String(n), root, String(o.port), project, o.app, o.variant, JSON.stringify(o.dials ?? {}), o.from ?? ''], { stdio: ['ignore', 'pipe', 'pipe'], env: { ...process.env, ...o.env } })
    const s: Srv = { child, out: '', dead: false }
    child.stdout?.on('data', (b) => { s.out += String(b) })
    child.stderr?.on('data', (b) => { process.stderr.write(`server ${n}: ${String(b)}`) })
    child.on('exit', () => { s.dead = true })
    srv[n] = s
    await until(`server ${n} up`, 40, () => s.out.includes('ready') || s.dead)
    if (s.dead) throw new Error(`server ${n} did not start`)
  }
  const last = (n: number, word: string): string | undefined => srv[n]?.out.split('\n').slice(0, -1).findLast((l) => l.startsWith(word))?.slice(word.length)
  const leader = (g: number): number => {
    let best = -1, term = -1
    for (const n of [0, 1, 2]) {
      if (srv[n]?.dead !== false) continue
      const m = (last(n, 'leads ') ?? '').split(' ').map((x) => x.split('@')).find((x) => x[0] === String(g))
      if (m !== undefined && Number(m[1]) > term) { best = n; term = Number(m[1]) }
    }
    return best
  }
  await Promise.all([0, 1, 2].map(start))
  await until('a leader of each group', 20, () => leader(0) >= 0 && leader(1) >= 0)
  if (o.deep) deep(o.resource)
  ownStreams()
  const link = await fero.connect(project)
  const handle: any = await fero(o.resource, { hosts: [0, 1, 2].map((i) => `127.0.0.1:${o.port + i}`) })
  return {
    data: handle.data, handle, leader, start,
    dead: () => [0, 1, 2].filter((n) => srv[n]?.dead === true),
    kill: async (n) => {
      const s = srv[n] as Srv
      past.push(JSON.parse(last(n, 'tally ') ?? '{}'))
      s.child.kill('SIGKILL')
      await until(`server ${n} gone`, 5, () => s.dead)
    },
    tally: () => {
      const sum: Record<string, number> = {}
      for (const t of [...past, ...[0, 1, 2].filter((n) => srv[n]?.dead === false).map((n) => JSON.parse(last(n, 'tally ') ?? '{}'))]) {
        for (const [k, v] of Object.entries(t)) sum[k] = (sum[k] ?? 0) + (v as number)
      }
      return sum
    },
    stop: async () => {
      link.close()
      for (const s of srv) if (s?.dead === false) s.child.kill('SIGINT')
      await sleep(200)
      for (const s of srv) if (s?.dead === false) s.child.kill('SIGKILL')
      fs.rmSync(root, { recursive: true, force: true })
    },
  }
}
