# 04: guards

Two people read a price, and both change it. Whose change stays? With a **guard**, a write lands
only if the row is still as its writer thinks. Else it is refused, and the writer knows.

```sh
fero run            # terminal 1
node client.ts      # terminal 2
```

```text client.ts
ann adds tea: done
bob adds tea: conflict
bob sets 4: done
ann sets 5: conflict
ann sets 5, from 4: done
doubled three times: 40
```

## What to look at

A write takes one guard, as `if`:

| `if` | The write lands only if |
|---|---|
| `{ absent: true }` | there is no such row. Good for adding, and for "who came first" |
| `{ present: true }` | there is one |
| `{ version }` | the row has not changed since you read that version |
| `{ equals: value }` | the row, or the field you write, holds exactly this |

- Every write gives a row a new **version**. `get({ version: true })` reads the row with its
  version, and a write's answer has it too: `(await tea.set(...)).version`.
- `tea.price.set((price) => price * 2)` does all of this for you: it reads, calls your function,
  writes with a guard, and starts again if someone was faster. Your function may run more than
  once, so let it only work out the new value.
