#!/bin/sh
# The dials of the step, one changed at a time, and the runs RESULTS.md gave only in words:
#   sh dials.sh <out.txt>
one() { echo "# $1"; shift; timeout 90 node one.ts "$@" || echo failed; }
{
for i in 1 2 3; do
  one 'as built' rooms step 4000
  one 'no line' rooms step 4000 1 '{"line":false}'
  one 'committed reads' rooms step 4000 1 '{"reads":"committed"}'
done
one 'other writers: as built' stock step 4000 1 '{}' 500
one 'other writers: committed reads' stock step 4000 1 '{"reads":"committed"}' 500
one 'other writers: the control, no check' stock step 4000 1 '{"check":false}' 500
one 'a big partition: as built' rooms step 4000 1 '{}' 500 5000
one 'a big partition: no hold' rooms step 4000 1 '{"hold":0}' 500 5000
one 'a big partition: the plan' rooms careful 4000 1 '{}' 500 5000
echo '# a writer that does not know the shared row'
node outsider.ts step 300
node outsider.ts careful 300
} > "$1" 2>&1
echo done
