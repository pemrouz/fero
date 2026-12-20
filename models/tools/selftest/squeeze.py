"""The self test's HEAVY wrapper: a command to run TLC under.

It runs the command it is given. But in a run folder that SQUEEZE names
(as folder=how, several split by spaces) it makes the run fail first:
  start  java is given an option it does not know, so the JVM cannot start;
  oom    java is given 3 MB of heap, so TLC runs out of memory;
  slow   it waits an hour, so the run passes any time limit.
"""
import os
import sys
import time

cmd = sys.argv[1:]
how = dict(x.split('=', 1) for x in os.environ.get('SQUEEZE', '').split()).get(
    os.path.basename(os.getcwd()))
if how == 'start':
    cmd = cmd[:1] + ['-XX:+MutantsNoSuchOption'] + cmd[1:]
elif how == 'oom':
    k = cmd.index('tlc2.TLC')
    cmd = cmd[:k] + ['-Xmx3m'] + cmd[k:]
elif how == 'slow':
    time.sleep(3600)
os.execvp(cmd[0], cmd)
