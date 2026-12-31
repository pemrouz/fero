# 22: servers by hand

`fero run` gives each server its address, its place among the others and its folder. Here you give
them yourself. You need this when something other than `fero run` starts several servers.

```sh
node server.ts 1      # terminal 1
node server.ts 2      # terminal 2
node server.ts 3      # terminal 3
node client.ts        # terminal 4
```

```text client.ts
visits: 1
```

Stop one server, by Ctrl-C or by `kill -9`, and run the client again: it counts on. Then start the
server again with the same command. Nothing does that for you now.

## What to look at

- `hosts` is the list of all the servers, in the same order in every server. `me` is a server's own
  place in it, from 0.
- `dir` is where a server keeps its rows. It must be there, and it is that server's alone.
- At the very first start one server keeps the rows alone. About a second after all three are up each
  has its copy, and from then on any one can die.
- `project` is the name your servers and clients share. Write the same one on both sides: a client
  with a wrong one waits, for now, and is not told why.
- The client gets the whole list too, and finds its way when a server is gone. A client that opens
  several resources gives it at each open.
- On Ctrl-C a server stops cleanly by itself. After a crash, start it again the same way. It first
  makes sure that the old process is gone, since one server at a time holds a table in a folder.
- Each of these can also be a flag or a variable, such as `--fero.dir=/srv/shop`. That is how
  `fero run` gives them to a server file that has none of them.
- `fero ls` does not show these servers: it knows those whose folder `fero` picked.
- **Never delete one server's folder while the others run.** To start from nothing, stop all three
  and delete `data/`.
