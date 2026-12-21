#!/bin/sh
# Three rounds of each app in both forms, in turn: sh speed.sh <out.jsonl> [apps] [variants] [rounds]
for round in ${4:-1 2 3}; do for app in ${2:-stock claim rooms order slow}; do for v in ${3:-step careful}; do
  timeout 120 node speed.ts $app $v $round "$1" || echo "$app $v $round failed"
done; done; done
echo done
