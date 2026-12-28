# A real `.fero/` folder, to look at

This is what `.fero/` holds after this example's two runs: start the server, run the client, Ctrl-C,
and the same once more. It is a copy to read, and fero never opens it. Two things differ from the
real one: this README is added, and each `journal` file is cut from 64 MB to 4 KB. What was cut is
empty room.

```text
.fero/                      129 MB
  .gitignore                keeps the folder out of your commits
  project.json              which project the rows are of                                text
  1/                        the first run. A second one beside it is 2/, a named one try/
    run.json                the server's address                                        text
    log                     what fero run printed                                       text
    m1/                     server 1
      project               the project's name again, as hex
      e2/                   the server's second start, the newest
        journal-2-17        THE ROWS, as a log of every write       1.2 KB in 64 MB     binary
        boot-2              how this start follows the one before                       binary
        node-2-0 to -4      each core thread's settings, for a replay                   text, one long line
        tape-2-0-0 to -4-0  all each core thread was told, for a replay                 binary
      retired-1/            the first start, kept. The same 12 files
        journal-1-1         the rows written then                   1.2 KB in 64 MB     binary
        ...
```

While the server runs there are three more files in `m1/`: `lock`, which keeps a second server out,
and in `e2/` `spare` and `reserve`, 64 MB each and empty: room made ahead, so that a write never
waits for it.

## The files that are text

`project.json`

```json
{
  "project": "01-first-write-4851a67d",
  "folder": "/home/you/fero/examples/01-first-write"
}
```

`1/run.json`

```json
{
  "hosts": [
    "127.0.0.1:25827"
  ]
}
```

`1/log`

```text
2026-12-28T14:40:20.115Z  01-first-write  1 server on this computer, rows kept in .fero/1
2026-12-28T14:40:21.279Z  1               up
2026-12-28T14:40:21.280Z  ready           in 1.2 s
2026-12-28T14:40:21.786Z  stopped         in 0.0 s
2026-12-28T14:40:22.160Z  01-first-write  1 server on this computer, rows kept in .fero/1
2026-12-28T14:40:23.382Z  1               up
2026-12-28T14:40:23.382Z  ready           in 1.2 s
2026-12-28T14:40:23.960Z  stopped         in 0.0 s
```

`1/m1/project`

```text
30312d66697273742d77726974652d3438353161363764
```

## The rows, printed

The two `journal` files hold 32 entries. Two are the client's writes:

```text
#15  14:40:21.466  shop  tea  { price: 3, stock: 10 }     the first run
#31  14:40:23.638  shop  tea  { price: 3, stock: 10 }     the second run
```

Two more note that a client came (#13 and #29). The other 28 are fero's own: who leads each group,
and how far its log is safe.

No command prints this from the folder yet. With the server up, `fero get shop` prints the rows.
