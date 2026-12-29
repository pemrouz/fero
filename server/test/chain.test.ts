// Two derivers in a chain on a real server: the second reads a resource the first writes, so the slot
// that holds the first one's done marks ends in records that are no change (server/derive/DESIGN.md
// 2.5, 2.7). Stopped with everything read and started again, it must go on, whatever the ring has
// dropped since that slot's last change. One server a process, so a file of its own.
import { after, test } from 'node:test'
import fs from 'node:fs'
import os from 'node:os'
import { join } from 'node:path'
import { fero, type ServerOpened } from '../index.ts'
import { type Entry } from '../derive/derive.ts'
import { SLOTS, slotOfText } from '../../client/src/codec/slot.ts'
import { health } from '../shell.ts'
import { endAll, ownDir, port, until } from './real.ts'

const scratch = fs.mkdtempSync(join(os.tmpdir(), 'fero-chain-'))
after(() => {
  endAll()
  fs.rmSync(scratch, { recursive: true, force: true })
})

test('the second of two derivers in a chain goes on after a stop that missed nothing, once its source has outgrown the ring (subscribe.5)', { timeout: 60_000 }, async () => {
  const at = { server: true, project: 'chain', hosts: [`127.0.0.1:${await port()}`], me: 0, dir: ownDir(scratch) }
  const [first, second, third] = await Promise.all(['first', 'second', 'third'].map((n) => fero(n, at) as Promise<ServerOpened>)) as [ServerOpened, ServerOpened, ServerOpened]
  await until('each group led', () => health().groups.filter((g) => /^(first|second|third)$/.test(g.name ?? '') && g.role === 'leads').length === 6)
  let ran = 0
  const small = new Set<string>()
  const one = fero.derive(first, second, (e: Entry) => { void second.set([e.partition], e.value, { from: e }) }, { name: 'one' })
  const start = (): ReturnType<typeof fero.derive> => fero.derive(second, third, (e: Entry) => { ran++; if (e.value === 1) small.add(e.partition) }, { name: 'two' })
  let two = start()
  // 16 MiB over both groups, so each group's ring has dropped its first batches.
  const value = 'v'.repeat(2 ** 16)
  for (let i = 0; i < 256; i++) {
    await first.set([`k${i}`], value)
    await until(`k${i} read`, () => ran === i + 1)
  }
  await two.stop()
  two = start()
  // One in each group: k0's slot, and one in the other half.
  const half = (k: string): boolean => slotOfText(k) < SLOTS / 2
  const more = ['k0', Array.from({ length: 256 }, (_, i) => `k${i}`).find((k) => half(k) !== half('k0')) as string]
  for (const k of more) await first.set([k], 1)
  // A record whose done mark was not out at the stop may run again beside them.
  await until('both records written after the stop', () => more.every((k) => small.has(k)), 10_000)
  await two.stop()
  await one.stop()
})
