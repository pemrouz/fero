// The chat app's promises 1 to 3, over the clients' end states and answers (see check.ts).
import { byV } from './shared.ts'

export interface State { me: string, orders: Record<string, string[]>, feed: Record<string, { m: Record<string, { from: string, v: string }> }>, reads: Record<string, { v: string, id: string | null }>, members: Record<string, { room: string, client: string }>, joined: string[], unread: Record<string, number> }

/** The promises over the clients' dumps and answers; gives the first broken one, or undefined. */
export const broken = (st: Map<string, State>, ans: Map<string, any[]>): string | undefined => {
  const all = [...st.values()]
  const first = all[0] as State
  // 2. one order per room.
  for (const s of all) {
    const a = JSON.stringify(s.orders), b = JSON.stringify(first.orders)
    if (a !== b) {
      for (const room of new Set([...Object.keys(s.orders), ...Object.keys(first.orders)])) {
        if (JSON.stringify(s.orders[room]) !== JSON.stringify(first.orders[room])) return `promise 2: ${s.me} and ${first.me} see ${room} differently: ${s.orders[room]?.length ?? 0} vs ${first.orders[room]?.length ?? 0} messages`
      }
    }
  }
  // 1. every done post at every client, once, in its room; nothing refused; nothing unknown.
  const posted = new Map<string, { room: string, ok: boolean, code?: string, v?: string, by: string }>()
  for (const [c, as] of ans) for (const a of as) if (a.op === 'post') posted.set(a.id, { room: a.room, ok: a.ok, code: a.code, v: a.v, by: c })
  for (const s of all) {
    const where = new Map<string, string[]>()
    for (const [room, ids] of Object.entries(s.orders)) {
      if (new Set(ids).size !== ids.length) return `promise 1: ${s.me} sees a message twice in ${room}`
      for (const id of ids) where.set(id, [...(where.get(id) ?? []), room])
    }
    for (const [id, p] of posted) {
      const at = where.get(id) ?? []
      if (p.ok && (at.length !== 1 || at[0] !== p.room)) return `promise 1: ${id} was answered done in ${p.room}, but ${s.me} sees it in [${at.join(', ')}]`
      if (!p.ok && p.code !== 'unknown' && p.code !== 'timeout' && at.length > 0) return `promise 1: ${id} was refused ${p.code}, but ${s.me} sees it`
    }
    for (const id of where.keys()) if (!posted.has(id)) return `promise 1: ${s.me} sees ${id}, which no client posted`
  }
  // 2b. each sender's done posts in a room, in the order it posted; each answered v is the message's v.
  for (const [c, as] of ans) {
    const byRoom = new Map<string, string[]>()
    for (const a of as) if (a.op === 'post' && a.ok) byRoom.set(a.room, [...(byRoom.get(a.room) ?? []), a.id])
    for (const [room, ids] of byRoom) {
      const order = first.orders[room] ?? []
      const seen = order.filter((id) => ids.includes(id))
      if (JSON.stringify(seen) !== JSON.stringify(ids)) return `promise 2: ${c}'s posts in ${room} are not in the order it posted them`
      for (const a of as) if (a.op === 'post' && a.ok && a.room === room && first.feed[room]?.m[a.id]?.v !== a.v) return `promise 2: ${a.id} was answered v ${a.v} but sits at v ${first.feed[room]?.m[a.id]?.v}`
    }
  }
  // 3. unread counts.
  for (const s of all) {
    const other = all.find((x) => x.me !== s.me) as State
    for (const room of s.joined) {
      const mark = other.reads[`${s.me}~${room}`]?.v ?? ''
      const m = first.feed[room]?.m ?? {}
      const want = (first.orders[room] ?? []).filter((id) => m[id]?.from !== s.me && byV(m[id]?.v ?? '', mark) > 0).length
      if (s.unread[room] !== want) return `promise 3: ${s.me}'s unread count for ${room} is ${s.unread[room]}, but ${want} messages by others are after its read mark ${JSON.stringify(mark)}`
      const lastRead = [...(ans.get(s.me) ?? [])].reverse().find((a) => a.op === 'read' && a.room === room)
      if (lastRead?.ok === true && lastRead.mark !== mark) return `promise 3: ${s.me}'s last read of ${room} was answered done at mark ${JSON.stringify(lastRead.mark)}, but fero holds ${JSON.stringify(mark)}`
    }
  }
  return undefined
}

