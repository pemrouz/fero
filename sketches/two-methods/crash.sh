#!/bin/sh
# The crash runs of one form: sh crash.sh <step|careful> <kills.jsonl> <pay.jsonl> [times]
[ "$3" = "" ] || timeout 1500 node pay.ts $1 ${4:-10} "$3"
for app in stock claim rooms order slow; do timeout 900 node kill.ts $app $1 ${4:-10} "$2" 300 || echo "$app $1 failed"; done
echo "done $1"
