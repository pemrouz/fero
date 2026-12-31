// `fero ls` (cli/DESIGN.md 1.2, 2.4): what runs on this computer, or how one resource is.
import type { RunState, ServerState } from '../server/folder.ts'
import { Asked, type Command } from './ask.ts'
import { resourcesOf, runs } from './door.ts'
import { AS, find } from './find.ts'
import { json, note, say, span, table } from './out.ts'
import { settings, short } from './place.ts'

/** A server's state, `silent` for one that is up and does not answer. */
const stateOf = (s: ServerState): ServerState['state'] | 'silent' => (s.state === 'up' && s.health === null ? 'silent' : s.state)

const NONE = 'no folder\'s server runs on this computer. Start your server file with node, or with fero run. One started with hosts, me and dir of its own is not listed.'

/** Every run, one a line. */
const list = async (asJson: boolean): Promise<number> => {
  const up = await runs()
  const names = up.map((r) => short(r.project))
  // Two folders of one name are told apart by their whole names.
  const nameOf = ({ project }: { readonly project: string }): string => (names.filter((n) => n === short(project)).length > 1 ? project : short(project))
  for (const r of up) if (r.home === null) note(`${nameOf(r)} is up and does not answer. A server waits about 10 s for the rows of one killed before a reboot or in another container.`)
  const all = up.filter((r) => r.home !== null)
  if (asJson) { say(json(all)); return 0 }
  if (all.length === 0) { if (up.length === 0) note(NONE); return 0 }
  const rows = all.map((r) => {
    const names = resourcesOf(r)
    const fewest = Math.min(...names.flatMap((n) => groupsOf(r, n).map((g) => g.copies)))
    return [
      nameOf(r), `${r.servers.filter((s) => stateOf(s) === 'up').length} of ${r.servers.length}`,
      names.join(', ') || '-', names.length === 0 ? '-' : count(fewest, wantedOf(r)), span(Date.now() - r.since), r.home,
    ]
  })
  for (const l of table(['project', 'servers', 'resources', 'copies', 'up for', 'folder'], rows)) say(l)
  return 0
}

/** How a resource, or one group of it, is; the worst first. */
const STATES = ['stopped', 'choosing', 'fine'] as const

/** One group of a resource, put together from what each server says of it. */
interface Group {
  readonly group: number
  /** `stopped` when too few of its copies are up, `choosing` when none leads yet. */
  readonly state: (typeof STATES)[number]
  /** The server that leads it, and its last write. */
  readonly leader: { readonly server: number, readonly commit: number } | null
  /** Its copies, how many of them a write needs, and how many are up. */
  readonly copies: number
  readonly need: number
  readonly up: number
}

/** A resource's groups, the one that is worst off first. */
export const groupsOf = (r: RunState, resource: string): Group[] => {
  const said = r.servers.flatMap((s) => (s.health?.groups ?? []).filter((g) => g.name === resource).map((g) => ({ ...g, server: s.server })))
  const unheard = r.servers.some((s) => s.health === null)
  const groups = [...new Set(said.map((g) => g.group))].map((group): Group => {
    const all = said.filter((g) => g.group === group)
    const leader = all.filter((g) => g.role === 'leads').sort((a, b) => b.term - a.term)[0] ?? null
    // The copy furthest on in the log names the newest voters. With none named, the first copy is still being made.
    const copies = Math.max(1, all.sort((a, b) => b.applied - a.applied)[0]?.voters ?? 0)
    const need = Math.floor(copies / 2) + 1
    // A lone copy leads as soon as it is up; what is beside it only learns, and takes no write.
    const alone = copies === 1
    const up = alone ? Number(leader !== null) : Math.min(copies, all.filter((g) => g.voters > 0).length)
    return { group, state: up < need && (unheard || !alone) ? 'stopped' : leader === null ? 'choosing' : 'fine', leader, copies, need, up }
  })
  return groups.sort((a, b) => STATES.indexOf(a.state) - STATES.indexOf(b.state) || a.copies - b.copies || a.group - b.group)
}

/** How many copies a resource is to have: one on each server, three at most (spec/HEAL.md 2.4). */
const wantedOf = (r: RunState): number => Math.min(3, r.servers.length)

/** `1 of 3` while copies are being made, `3` once all are there. */
const count = (copies: number, wanted: number): string => (copies < wanted ? `${copies} of ${wanted}` : String(copies))

/** One resource's servers, each one's process, what it leads and how far behind it is; then how the resource is. */
const one = (r: RunState, resource: string, asJson: boolean): number => {
  const now = Date.now()
  const wanted = wantedOf(r)
  const groups = groupsOf(r, resource)
  const { state, copies, need, up } = groups[0] ?? { state: 'choosing', copies: 1, need: 1, up: 0 }
  const last = new Map(groups.map((g) => [g.group, g.leader?.commit]))
  const rows = r.servers.map((s) => {
    // A server that is given no copy names no voter and no leader.
    const mine = (s.health?.groups ?? []).filter((g) => g.name === resource && (g.voters > 0 || g.leader > 0))
    const leads = mine.filter((g) => g.role === 'leads').map((g) => g.group)
    const known = mine.length > 0 && mine.every((g) => last.get(g.group) !== undefined)
    const behind = known ? mine.reduce((n, g) => n + Math.max(0, (last.get(g.group) ?? 0) - g.applied), 0) : null
    return { server: s.server, address: s.address, pid: s.pid, state: stateOf(s), since: s.since, holds: mine.length > 0, leads, behind }
  })
  const code = state === 'fine' ? 0 : 1
  if (asJson) { say(json({ project: r.project, resource, state, copies, wanted, up, need, servers: rows })); return code }
  const lines = table(['server', 'pid', 'state', 'leads', 'behind'], rows.map((s) => [
    s.server, s.pid ?? '-', s.state === 'up' ? 'up' : s.state === 'silent' ? 'does not answer' : `${s.state} ${span(now - s.since)}`,
    s.leads.length === 0 ? '-' : s.leads.map((g) => `${resource}/${g}`).join(', '),
    s.behind === null ? '-' : s.behind === 0 ? 'nothing' : `${s.behind} writes`,
  ]))
  for (const l of lines) say(l)
  const alone = [...new Set(groups.flatMap((g) => (g.copies === 1 && g.leader !== null ? [g.leader.server] : [])))].join(' and ')
  const why = state === 'choosing' ? 'writes wait a moment'
    : copies > 1 ? `a write needs ${need} of them, and ${up} ${up === 1 ? 'is' : 'are'} up`
      : state === 'stopped' ? 'the server that has it does not answer'
        : `a write needs server ${alone}${wanted === 1 ? '' : ' until the others are made'}`
  say(`${state === 'choosing' ? 'choosing a leader' : state}, ${count(copies, wanted)} ${wanted === 1 ? 'copy' : 'copies'}: ${why}`)
  return code
}

export const ls: Command = {
  name: 'ls',
  words: '[resource]',
  about: 'what runs here, or how one resource is doing',
  flags: { as: AS },
  more: [
    'fero ls          every project that runs on this computer',
    'fero ls orders   its servers: which are up, which lead, which are behind; and its copies',
  ],
  run: async (ask) => {
    const word = ask.names[0]
    if (word === undefined) return list(ask.json)
    const t = await find(word, settings(), ask.flags['as'])
    if (t.run === null) throw new Asked(`nothing here runs ${word}`, 'See what runs here with fero ls.')
    return one(t.run, t.resource, ask.json)
  },
}
