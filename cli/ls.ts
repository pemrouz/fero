// `fero ls` (cli/DESIGN.md 1.2, 2.4): what runs on this computer, or how one resource is.
import { type RunState, type ServerState, servers } from '../server/folder.ts'
import type { GroupHealth } from '../server/shell.ts'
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
  const rows = all.map((r) => [
    nameOf(r), `${r.servers.filter((s) => stateOf(s) === 'up').length} of ${r.servers.length}`,
    resourcesOf(r).join(', ') || '-', span(Date.now() - r.since), r.home,
  ])
  for (const l of table(['project', 'servers', 'resources', 'up for', 'folder'], rows)) say(l)
  return 0
}

/** One resource's servers: each one's process, which are up, what each leads and how far behind it is. */
const one = (r: RunState, resource: string, asJson: boolean): number => {
  const now = Date.now()
  const groupsOf = (s: RunState['servers'][number]): GroupHealth[] => (s.health?.groups ?? []).filter((g) => g.name === resource)
  // A group's last write is its leader's.
  const last = new Map<number, number>()
  for (const s of r.servers) for (const g of groupsOf(s)) if (g.role === 'leads') last.set(g.group, g.commit)
  const seen = new Set(r.servers.flatMap((s) => groupsOf(s).map((g) => g.group)))
  const rows = r.servers.map((s) => {
    const mine = groupsOf(s)
    const leads = mine.filter((g) => g.role === 'leads').map((g) => g.group)
    const behind = mine.every((g) => last.has(g.group)) ? mine.reduce((n, g) => n + Math.max(0, (last.get(g.group) ?? 0) - g.applied), 0) : null
    return { server: s.server, address: s.address, pid: s.pid, state: stateOf(s), since: s.since, holds: mine.length > 0, leads, behind: mine.length > 0 ? behind : null }
  })
  const up = rows.filter((s) => s.holds).length
  const need = Math.floor(r.servers.length / 2) + 1
  const state = up < need ? 'stopped' : last.size < seen.size ? 'choosing' : 'fine'
  if (asJson) { say(json({ project: r.project, resource, state, up, need, servers: rows })); return state === 'fine' ? 0 : 1 }
  const lines = table(['server', 'pid', 'state', 'leads', 'behind'], rows.map((s) => [
    s.server, s.pid ?? '-', s.state === 'up' ? 'up' : s.state === 'silent' ? 'does not answer' : `${s.state} ${span(now - s.since)}`,
    s.leads.length === 0 ? '-' : s.leads.map((g) => `${resource}/${g}`).join(', '),
    s.behind === null ? '-' : s.behind === 0 ? 'nothing' : `${s.behind} writes`,
  ]))
  for (const l of lines) say(l)
  say(state === 'fine' ? `fine: a write needs ${need} of ${servers(r.servers.length)}, and ${up} ${up === 1 ? 'is' : 'are'} up`
    : state === 'choosing' ? 'choosing a leader: writes wait a moment'
      : `stopped: a write needs ${need} of ${servers(r.servers.length)}, and ${up} ${up === 1 ? 'is' : 'are'} up`)
  return state === 'fine' ? 0 : 1
}

export const ls: Command = {
  name: 'ls',
  words: '[resource]',
  about: 'what runs here, or how one resource is doing',
  flags: { as: AS },
  more: [
    'fero ls          every project that runs on this computer',
    'fero ls orders   its servers: which are up, which lead, which are behind',
  ],
  run: async (ask) => {
    const word = ask.names[0]
    if (word === undefined) return list(ask.json)
    const t = await find(word, settings(), ask.flags['as'])
    if (t.run === null) throw new Asked(`nothing here runs ${word}`, 'See what runs here with fero ls.')
    return one(t.run, t.resource, ask.json)
  },
}
