# Sketch: agents building apps on fero v5

**Throwaway.** A sketch from the top-down track: it tries whether a coding agent, given a short
guide, can build small apps on fero v5 as it stands, and where it gets stuck. Nothing here is
product code, a promise or a gate. It is not checked by the repo's walls, type check or tests,
and it may stop working as the code moves on. Its findings are in [FINDINGS.md](FINDINGS.md).

| Folder | What it is |
|---|---|
| [guide/SKILL.md](guide/SKILL.md) | The agent guide: how to build, run and replay an app on fero v5 today, and what is not built. |
| [bookings/](bookings/NOTES.md) | Room bookings with racing clients: no double booking. |
| [stock/](stock/NOTES.md) | Stock, orders and a job queue with workers, one killed mid-job. |
| [chat/](chat/NOTES.md) | Group chat with live posts and unread counts, and a local page that shows the project. |
| [agentlog/](agentlog/NOTES.md) | An agent's tool log and shared memory, with a backtest of a changed deriver. |

Each app's `NOTES.md` says how to run it and what its agent hit. Each needs what the guide's
section 1 asks for (data linked, the addon built), and runs from its own folder:

```sh
node check.ts      # 3 servers, the clients, a leader killed; ends ok or FAIL
```
