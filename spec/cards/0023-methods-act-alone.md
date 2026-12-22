# Question 23. Does a method on a row act as if it ran alone there?

**Answered 2026-12-22: A, it acts alone** (V5-69 in [DECISIONS](../../docs/DECISIONS.md)). It changes the answer to [card 0007](0007-methods.md) (V5-43 item 3) for a method called on a row or a partition; a method called on the root stays as card 0007 has it. It is the owner's under V5-40: it is the shape of a public call, and its rules need room.

[Card 0007](0007-methods.md) weighed an awaited handler against a synchronous step that holds its row. A review of the core on 2026-12-21 named a third form it never weighed: a handler written with `await`, whose reads are checked at the end and which runs again if one of them changed. Both were then built as a throwaway on the real core and measured by a page fixed before any code ([SKETCHES](../SKETCHES.md) 2).

The same rule, that two bookings of a room never overlap, in each form:

```ts
// A: acts alone
async book({ id, from, to }, ctx) {
  const all = await ctx.at.get()
  if (bookings(all).some((b) => b.from < to && from < b.to)) throw new Error('taken')
  ctx.at[id].set({ from, to })
}

// B: as V5-43 has it
async book({ room, id, from, to }, ctx) {
  for (;;) {
    const guard = await ctx.at.guard.get({ version: true })
    if (bookings(await ctx.at.get()).some((b) => b.from < to && from < b.to)) throw new Error('taken')
    try {
      return await ctx.batch([
        { key: [room, 'guard'], value: { last: id }, if: guard.value ? { version: guard.version } : { absent: true } },
        { key: [room, id], value: { from, to } },
      ])
    } catch (e) { if (e.code !== 'conflict') throw e }
  }
}
```

## The choice

- **A. It acts alone.** What the method reads cannot change under it, and its writes land together with its answer or not at all. If something it read did change, it runs again before anyone sees the first run.
  - The case for it: the first code an author would write is the right code. A rule holds against every other write to the same rows, whoever made it: in 300 tries aimed at the gap, B's method stored a booking over one already there in 267 and A's in none. (Those tries never met A's own gap. A harder set, run on 2026-12-22 after the answer, gave 628 of 1,600 for B and none for A.) One busy room answered 3.4 times B's calls a second; elsewhere, with no other writers, the two were within about a fifth of each other *(measured, provisional)*.
  - The case against: about 9 new rules, some in the kernel's judge, and roughly 2,000 lines more in slice 4 *(a guess)*. The method's code may run more than once. It reads and writes only the row or the partition it was called on, and may not wait for anything outside: of the 25 handlers card 0007 counted, at least 4 read other rows and 1 waits for an outside answer, and each of those needs a method on the root in front of it.
- **B. Keep the plan** (V5-43 item 3). Each write lands on its own, and an author keeps a rule with conditions, ops, `set(fn)`, a batch and a shared row that every such write changes.
  - The case for it: nothing new to build or to prove. It is as safe when the code is right: 8 coding agents wrote 40 methods in each form, and none broke a rule. A method may wait for anything.
  - The case against: a rule over many rows holds only among writers that know its shared row. Its authors wrote 142 lines where A's wrote 104.

**How it was read.** Four bars were fixed before the first run. A met three: safe, fast enough, no caller left waiting. It missed the fourth, which needed B's authors to break at least 1 method in 10; they broke none. So the bars named no winner, and the card said that its recommendation of A was the builder's own view.

## What the answer costs

At most 9 rules, `method-steps.1` to `.9`, all in slice 4: 6 in L2 and 3 in L4. Slice 4 stood at its cap, and L2 and L4 at theirs. The least raise that holds them: L2 from 115 to 120, L4 from 107 to 110, slice 4 from 144 to 153, and the whole from 838 to 846, so the whole stays the sum of the layers (V5-25). The headroom stays 5 %.

budget 0023: layers L0 86 L1 218 L2 120 L3 146 L4 110 L5 110 D 56 | slices S0 0 S1 265 S2 137 S3 58 S4 153 S5 78 S6 84 S7 22 S8 54 | whole 846 | headroom 5 %
