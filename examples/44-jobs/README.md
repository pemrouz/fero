# 44: jobs

Several workers share a list of jobs, and each job is done once, whoever dies on the way. A worker
takes a job by writing over the version it saw, so of all who try only one gets it.

```sh
fero run --servers 3  # terminal 1
node worker.ts ann    # terminal 2
node worker.ts bob    # terminal 3
```

Now add three jobs. Each is a label to print, for an address. The last has no address, so its
label can never be made:

```sh
node add.ts Pune Cairo ''      # terminal 4
```

```text the jobs
Q7X2M4KD added: a label for 'Pune'
8HV0R3TN added: a label for 'Cairo'
C5JZ9E1W added: a label for ''
Q7X2M4KD done: TO PUNE, by ann on try 1
8HV0R3TN done: TO CAIRO, by bob on try 1
C5JZ9E1W failed after 3 tries
```

Next, pause a worker in the middle of a job. Ann's first line shows its pid. Add eight jobs, and
stop ann for five seconds:

```sh
node add.ts 1 2 3 4 5 6 7 8 &
sleep 1; kill -STOP 4242; sleep 5; kill -CONT 4242
```

A job has a deadline of three seconds. Bob takes Ann's job when it has passed, and does it. When
ann goes on it does not know that, and tries to write its label:

```text ann
ann takes 2GNB6YPA, try 1
ann is too late for 2GNB6YPA: conflict
```

Try `kill -9` too, on a worker, or on a server: `fero ls jobs` shows their pids. The jobs still end.

## What to look at

- A job is one row: its `state` is `waiting`, `taken`, `done` or `failed`. Each step is one write of
  the whole row, so no crash leaves a job half taken.
- A worker's every write says `{ if: { version } }`: it lands only if nobody has written the row since. That
  keeps two workers from taking one job, and a late worker from writing over a newer result.
- `add.ts` waits for each job's end with `get({ when })`: it gives the row once your test says yes.
- A worker that dies says nothing. The others see that its job is still `taken` past the deadline,
  and one of them takes it. So the deadline must be longer than the work.
- A late worker's result still counts if nobody has taken the job again.
- The third try is the last. The next worker to take the job writes `failed`.
- The **result** is written once, but the work may run twice, as Ann's did. If the work does
  something outside fero, such as a payment, give it the job's id, so the second can be told apart.
- Every worker watches every job, the ended ones too. A real list would remove those after a while.
