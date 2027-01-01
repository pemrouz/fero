# 41: board

A board of lists and cards that several people edit at once. Each edit writes only the part it
changes, so two people can work on one card and both keep their edits.

```sh
fero run --servers 3    # terminal 1
node person.ts ann      # terminal 2
node person.ts bob      # terminal 3
```

Type this in Ann's terminal. A list and a card each have a short id, then a title:

```text ann types
list todo To do
list doing Doing
add tea todo Buy tea
add jam todo Make jam
move jam todo tea
```

The last line puts `jam` before `tea`. Both terminals print the board at each change:

```text the board
no lists yet
To do: -
To do: - | Doing: -
To do: tea "Buy tea" | Doing: -
To do: tea "Buy tea", jam "Make jam" | Doing: -
To do: jam "Make jam", tea "Buy tea" | Doing: -
```

Now both edit one card. Ann:

```text ann edits
rename tea Buy green tea
comment tea The shop shuts at 6
```

And Bob. With no card named, a move goes to the end of the list:

```text bob edits
move tea doing
tag tea shop
```

In the end both terminals print this. `show tea` prints the whole card.

```text the card both edited
To do: jam "Make jam" | Doing: tea "Buy green tea" (tags 1, comments 1)
```

`remove tea` takes the card away.

`fero ls cards` shows which server leads, and its pid. Kill it with `kill -9`, and go on typing. An
edit may wait a second or two while the others agree on a new leader.

## What to look at

All of it is in `person.ts`:

- `rename` writes one field. Writing the whole card back would also write back an old list, and
  undo a move that someone else just made.
- `move` changes the list and the place with one `op.merge`: both, or neither. If two people move
  a card at once, it ends where one of them put it.
- `{ if: { present: true } }` is there since a merge makes a row that is missing. Without it, a move
  could bring back half of a card that someone just removed.
- A card's place is a number between its neighbours' numbers, so a move writes no other card. After
  some 40 moves into the very same gap no number is left between, and two cards can share a place.
  They go by id, so everyone still sees one order.
- Each comment is a field with a name of its own, in the `comments` that `add` makes the card with.
  Two at once need no care at all.
- `tag` works out the new tags from the old ones with `set(fn)`. If someone else tags in between,
  fero reads again and runs the function again. After 8 tries it gives up with `conflict`.
- Two people who rename one card at the same moment write the same field: the later one stays.
- Nobody asks for the board. `connect` calls back at each change, whoever made it.
