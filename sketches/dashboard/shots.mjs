// SKETCH, throwaway: drives the dashboard through a kill, a recovery and a replay, and takes
// its screenshots. Run with the host up: node sketches/dashboard/shots.mjs [<out dir>]
import { createRequire } from 'node:module'
import fs from 'node:fs'
const require = createRequire(import.meta.url)
const { chromium } = require('playwright')
const URL = 'http://127.0.0.1:4180'
const out = process.argv[2] ?? 'sketches/dashboard/shots'
fs.mkdirSync(out, { recursive: true })
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms))
const state = async () => (await fetch(`${URL}/state`)).json()
const log = []

const browser = await chromium.launch()
const page = await browser.newPage({ viewport: { width: 1440, height: 1240 }, deviceScaleFactor: 2 })
await page.goto(URL)
while ((await state()).t < 20000) await sleep(500)
await sleep(800)
await page.screenshot({ path: `${out}/1-steady.png`, fullPage: true })
let s = await state()
log.push({ at: 'steady', t: s.t, client: s.client })

// The kill: the leader of orders/0.
const lead = s.servers.find((x) => x.health?.groups.some((g) => g.name === 'orders' && g.group === 0 && g.role === 'leads'))
const victim = lead.n
await fetch(`${URL}/kill/${victim}`, { method: 'POST' })
const killedAt = (await state()).t
await sleep(4000)
await page.screenshot({ path: `${out}/2-killed.png`, fullPage: true })
s = await state()
log.push({ at: 'killed', victim, killedAt, t: s.t, client: s.client, timeline: s.timeline })

// Ten seconds down, then started again; wait until it has caught up.
await sleep(6000)
await fetch(`${URL}/start/${victim}`, { method: 'POST' })
const startedAt = (await state()).t
for (;;) {
  s = await state()
  const v = s.servers[victim - 1]
  if (v.state === 'up' && !v.behind) break
  if (s.t - startedAt > 40000) break
  await sleep(500)
}
await sleep(3000)
await page.screenshot({ path: `${out}/3-recovered.png`, fullPage: true })
s = await state()
log.push({ at: 'recovered', startedAt, series: s.series, t: s.t, client: s.client, servers: s.servers.map((x) => ({ n: x.n, state: x.state, upMs: x.upMs, total: x.total, disk: x.disk, cpu: x.health?.cpu, rss: x.health?.rss })), timeline: s.timeline })

// The recordings: take them, then follow a write the killed server's first life took near the kill.
await page.click('#take')
for (;;) { s = await state(); if (s.replay.state !== 'running' && s.replay.state !== 'none') break; await sleep(300) }
await sleep(1200)
const all = await (await fetch(`${URL}/writes?all=1`)).json()
log.push({ at: 'recordings', replay: s.replay, writes: all.count })
// Pick: the killed server's life-1 write whose hops show the most later-life applies.
const mine = all.writes.filter((w) => w.who.startsWith(`server ${victim - 1} life 1 link`))
let best = null
for (const w of [...mine].sort((a, b) => b.t - a.t).slice(0, 40)) {
  const h = await (await fetch(`${URL}/hops/${w.i}`)).json()
  const score = h.hops.filter((x) => /: none/.test(x.what)).length * 10 + h.hops.filter((x) => /later lives/.test(x.what)).length
  if (best === null || score > best.score) best = { w, h, score }
}
await page.fill('#q', `${best.w.slot}:${best.w.number}`)
await sleep(800)
await page.click(`#writes div[data-i="${best.w.i}"]`)
await sleep(800)
const rec = await page.$('section.wide:last-of-type')
await rec.screenshot({ path: `${out}/4-replay.png` })
await page.screenshot({ path: `${out}/5-whole-page.png`, fullPage: true })
log.push({ at: 'followed', write: best.w, hops: best.h.hops })
fs.writeFileSync(`${out}/run.json`, JSON.stringify(log, null, 1))
await browser.close()
console.log(`ok shots: server ${victim} killed at ${(killedAt / 1000).toFixed(1)} s, started at ${(startedAt / 1000).toFixed(1)} s`)
