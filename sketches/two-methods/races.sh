#!/bin/sh
# Every author's methods under the races: sh races.sh <out.jsonl>
for i in 1 2 3 4 5 6 7 8; do for app in stock claim rooms order slow; do
  node race.ts step a$i $app "$PWD/authors/a$i.ts" "$1"; node race.ts careful b$i $app "$PWD/authors/b$i.ts" "$1"
done; done
echo done
