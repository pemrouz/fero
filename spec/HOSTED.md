# What a host needs from the engine

A checklist, not a design (V5-65, question 2). The hosted version, "fero deploy", is slice 9, after the first build. Until then each slice's page checks this list at its start and says, in a line, whether it makes any need harder. A need it makes harder is a card.

The needs are DESIGN-V5 6.1's (design branch), from "fero deploy: the journey", a page kept outside this repo. "Where" names the slice or record that meets each today, or says it is not placed *(checked against the ledger and slices.json, 2026-12-20)*.

| # | Need | On v5 (the design record) | Where |
|---|---|---|---|
| 1 | the `fero` command and the npm build | L5 | the packed install (spec/SHELL.md 2.13) and the command for one machine are built; `deploy` and its words are the hosted stage's ([cli/DESIGN.md](../cli/DESIGN.md) 1.2) |
| 2 | file, scale and size from the file | node-scope config | config, slice 4 (`config-cascade`) |
| 3 | a box directory of names, runs and folders | one project is one cluster | not placed |
| 4 | a caught-up signal | lag of log and fold, per group | the hand-back's caught-up test, slice 2 (`handback.1`); lag as numbers, slice 4 (OPS-08) |
| 5 | a full restart, and one after one-by-one stops | each group elects once a majority is back | one server's restart is built (the first example); restart time is a slice 2 pin |
| 6 | a joining copy skips its seed | the seed applied once, at creation | slice 2 (`genesis-conditional-create.4`) |
| 7 | listen and advertised addresses apart; bracketed IPv6 | the member record holds both | not placed; slice 1 listens on 127.0.0.1 only (`links.6`) |
| 8 | TLS for clients, one public address | L0 transport and the cluster's CA | slice 7 (the door) |
| 9 | a client leaves a server whose writes are shut | `moved` and `cluster.writable` | `moved` is built; `cluster.writable` is not placed |
| 10 | the supervisor sets the secret over the call | a layer above the call | not placed |
| 11 | a new version's contract reported before it joins | the allowed-hash list | the code identity over the whole bundle, slice 2 (NOTES 40); the list is not placed |
| 12 | no deleted row comes back | one log per group; markers only inside snapshot layers | one log per group is built; snapshots, slice 2 |
| 13 | refuse writes with a reason while reads go on | the write gate; a memory bound | the write gate, slice 2 (`meta-catalog.4`); the memory guard, slice 4 |
| 14 | group commit | one journal per process | built (spec/SHELL.md 2.3) |
| later | rolling a contract change; state larger than memory; `fero migrate` from v4 | allowed hashes; cold rows from snapshots; v4's files to v5 snapshots | not placed; `migrate` in slice 8 rewrites rows, not v4's files |

What slice 9 adds beyond the list: the object-store tier, restore and forks (18 records in `later.json`), sleep and wake, log replicas that top a small project up to three voters, and the roll driven by the platform. Many projects in one process rests on NOTES D (card 0003, question 4).
