// The project view: a small local web page that shows the running chat project, as a hosted
// console might. Plain node:http, no packages.
//
//   node view.ts <root>          serves http://127.0.0.1:47439/
//
// What it shows, and where each piece comes from:
//   - resources and their rows, live   a fero client: a whole-resource connect on each resource
//   - the list of resources            FAKED: each server writes it to <root>/health-<n>.json
//   - servers, each group's leader,    FAKED: server.health() exists only inside a server process,
//     term, commit, applied per server   so each server writes it to <root>/health-<n>.json every
//                                        250 ms and this page reads those files
//   - a server down                    FAKED: its health file is older than 2 s
// The page swaps in /part every second, so it is close to live. /state.json gives the same as data.
import fs from 'node:fs'
import http from 'node:http'
import path from 'node:path'
import { fero } from '../../../server/index.ts'
import { HOSTS, PROJECT, RESOURCES, VIEW_PORT, byV } from './shared.ts'

const root = process.argv[2]
if (root === undefined) { console.error('usage: node view.ts <root>'); process.exit(2) }

let link: Awaited<ReturnType<typeof fero.connect>> | undefined
let httpServer: http.Server | undefined
const stop = (): void => { httpServer?.close(); link?.close(); process.exit(0) }
process.on('SIGINT', stop)
process.on('SIGTERM', stop)

link = await fero.connect(PROJECT)
const rows: Record<string, Record<string, unknown>> = {}
const changed: Record<string, number> = {}
for (const name of RESOURCES) {
  const r = await fero(name, { hosts: HOSTS })
  rows[name] = {}
  ;(r.data as any).connect((v: Record<string, unknown>) => { rows[name] = v; changed[name] = Date.now() })
}

interface Group { name: string, group: number, role: string, leader: number, term: number, commit: unknown, applied: unknown }
interface Health { server: number, pid: number, host: string, at: number, resources: string[], groups: Group[], derivers?: { name: string, from: string, to: string, lag: unknown }[] }
const health = (): Health[] => {
  const out: Health[] = []
  for (let n = 1; n <= HOSTS.length; n++) {
    try { out.push(JSON.parse(fs.readFileSync(path.join(root, `health-${n}.json`), 'utf8'))) } catch { /* not written yet */ }
  }
  return out
}

const esc = (s: unknown): string => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c] as string)

export const state = () => {
  const hs = health()
  const now = Date.now()
  const servers = hs.map((h) => ({ server: h.server, host: h.host, pid: h.pid, up: now - h.at < 2000, seenMsAgo: now - h.at }))
  const names = [...new Set(hs.flatMap((h) => h.groups.map((g) => `${g.name}/${g.group}`)))].sort()
  const groups = names.map((key) => {
    const per = hs.map((h) => {
      const g = h.groups.find((x) => `${x.name}/${x.group}` === key)
      return { server: h.server, up: now - h.at < 2000, role: g?.role ?? '?', leader: g?.leader ?? 0, term: g?.term ?? 0, commit: g?.commit, applied: g?.applied }
    })
    // The leader: a live server that says it leads, at the highest term any live server knows.
    const live = per.filter((p) => p.up)
    const term = Math.max(0, ...live.map((p) => p.term))
    const leads = live.find((p) => p.role === 'leads' && p.term === term)
    return { group: key, leader: leads?.server ?? 0, term, per }
  })
  const resources = (hs[0]?.resources ?? RESOURCES).map((name) => ({ name, count: Object.keys(rows[name] ?? {}).length, changedMsAgo: changed[name] === undefined ? null : now - (changed[name] as number), rows: rows[name] ?? {} }))
  const derivers = hs.flatMap((h) => (h.derivers ?? []).map((d) => ({ server: h.server, up: now - h.at < 2000, ...d })))
  return { project: PROJECT, at: new Date(now).toISOString(), servers, groups, derivers, resources }
}

const rowsTable = (name: string, rs: Record<string, any>): string => {
  const keys = Object.keys(rs).sort()
  if (name === 'feed') {
    // The feed: each room's messages in the agreed order (by v).
    return keys.map((room) => {
      const m = rs[room]?.m ?? {}
      const ids = Object.keys(m).sort((a, b) => byV(m[a].v, m[b].v))
      const last = ids.slice(-8).map((id) => `<li><code>${esc(m[id].v)}</code> <b>${esc(m[id].from)}</b> ${esc(m[id].text)}</li>`).join('')
      return `<div class="room"><h4>${esc(room)} (${ids.length} messages, last 8)</h4><ol>${last}</ol></div>`
    }).join('')
  }
  const shown = keys.slice(0, 40)
  const body = shown.map((k) => {
    let v = JSON.stringify(rs[k])
    if (v.length > 160) v = v.slice(0, 160) + '...'
    return `<tr><td><code>${esc(k)}</code></td><td><code>${esc(v)}</code></td></tr>`
  }).join('')
  const more = keys.length > shown.length ? `<tr><td colspan="2">... ${keys.length - shown.length} more</td></tr>` : ''
  return `<table><tr><th>key</th><th>value</th></tr>${body}${more}</table>`
}

const part = (): string => {
  const s = state()
  const servers = s.servers.map((x) => `<tr><td>server ${x.server}</td><td>${esc(x.host)}</td><td>${x.pid}</td><td class="${x.up ? 'up' : 'down'}">${x.up ? 'up' : 'down'}</td><td>${x.seenMsAgo} ms ago</td></tr>`).join('')
  const head = s.servers.map((x) => `<th>server ${x.server}</th>`).join('')
  const groups = s.groups.map((g) => `<tr><td><code>${esc(g.group)}</code></td><td class="leader" data-group="${esc(g.group)}">${g.leader > 0 ? `server ${g.leader}` : 'none'}</td><td>${g.term}</td>${g.per.map((p) => `<td class="${p.role}${p.up ? '' : ' stale'}">${esc(p.role)} t${p.term} c${esc(p.commit)} a${esc(p.applied)}</td>`).join('')}</tr>`).join('')
  const res = s.resources.map((r) => `<section class="resource" data-resource="${esc(r.name)}"><h3>${esc(r.name)} <small>${r.count} rows${r.changedMsAgo === null ? '' : `, changed ${r.changedMsAgo} ms ago`}</small></h3>${rowsTable(r.name, r.rows)}</section>`).join('')
  return `<p>Project <b>${esc(s.project)}</b>, as of ${esc(s.at)}. Resources: ${s.resources.map((r) => `<code>${esc(r.name)}</code>`).join(', ')}.</p>
<h2>Servers</h2><table><tr><th>server</th><th>host</th><th>pid</th><th>state</th><th>health seen</th></tr>${servers}</table>
<h2>Groups</h2><p>Each resource is split in two groups; <code>#groups</code> and <code>#sessions</code> are fero's own. Per server: role, term (t), commit (c), applied (a).</p>
<table><tr><th>group</th><th>leader</th><th>term</th>${head}</tr>${groups}</table>
<h2>Derivers</h2><table><tr><th>deriver</th><th>from</th><th>to</th><th>server</th><th>lag (as fero gives it)</th></tr>${s.derivers.map((d) => `<tr><td>${esc(d.name)}</td><td>${esc(d.from)}</td><td>${esc(d.to)}</td><td class="${d.up ? '' : 'stale'}">server ${d.server}</td><td><code>${esc(JSON.stringify(d.lag))}</code></td></tr>`).join('')}</table>
<h2>Rows (live)</h2>${res}`
}

const page = (): string => `<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><title>chat: fero project view</title>
<style>
body { font: 14px/1.4 system-ui, sans-serif; margin: 1.5em; color: #222 }
table { border-collapse: collapse; margin: .5em 0 1em } td, th { border: 1px solid #ccc; padding: 2px 6px; text-align: left; vertical-align: top }
.up, .leads { background: #e6f4e6 } .down, .stale { background: #f8e0e0; color: #777 } .none { background: #fff6dd }
code { font-size: 12px } .room { display: inline-block; vertical-align: top; margin-right: 2em } small { color: #666; font-weight: normal }
</style></head>
<body><h1>chat <small>a local mock of a fero project console</small></h1>
<div id="part">${part()}</div>
<script>
setInterval(async () => {
  try { const r = await fetch('/part'); if (r.ok) document.getElementById('part').innerHTML = await r.text() } catch {}
}, 1000)
</script></body></html>
`

httpServer = http.createServer((req, res) => {
  if (req.url === '/' || req.url === '/index.html') { res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' }); res.end(page()); return }
  if (req.url === '/part') { res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' }); res.end(part()); return }
  if (req.url === '/state.json') { res.writeHead(200, { 'content-type': 'application/json' }); res.end(JSON.stringify(state())); return }
  res.writeHead(404); res.end('not found')
})
httpServer.listen(VIEW_PORT, '127.0.0.1', () => { console.log(`view up on http://127.0.0.1:${VIEW_PORT}/`) })
