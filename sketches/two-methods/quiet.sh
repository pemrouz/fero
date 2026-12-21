#!/bin/sh
# The authors' claim and rooms methods alone on the box, for their speed: sh quiet.sh <out.jsonl>
# Asked after the races: they shared the box with the crash runs, so their rates say little.
for i in 1 2 3 4 5 6 7 8; do for app in claim rooms; do
  HOT=1 node race.ts step a$i $app "$PWD/authors/a$i.ts" "$1"; HOT=1 node race.ts careful b$i $app "$PWD/authors/b$i.ts" "$1"
done; done
echo done
