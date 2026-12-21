#!/usr/bin/env python3
"""Holds one thread of a running process still, and lets it go (FRAME.md,
row 12): `hold.py <thread id> <ms>`. Only that thread stops; the others run
on. It is what a stuck thread looks like from outside, with no change to the
code under test. Linux, and a user who may trace the process.
"""
import ctypes
import os
import sys
import time

SEIZE, INTERRUPT, DETACH, WALL = 0x4206, 0x4207, 17, 0x40000000
libc = ctypes.CDLL(None, use_errno=True)
libc.ptrace.argtypes = [ctypes.c_long, ctypes.c_long, ctypes.c_void_p, ctypes.c_void_p]
libc.ptrace.restype = ctypes.c_long


def trace(req, tid):
    if libc.ptrace(req, tid, None, None) != 0:
        e = ctypes.get_errno()
        raise OSError(e, f"ptrace {req:#x} of {tid}: {os.strerror(e)}")


def hold(tid, ms):
    """Stops `tid` for `ms` milliseconds; gives how long it was still, in ms."""
    trace(SEIZE, tid)
    trace(INTERRUPT, tid)
    os.waitpid(tid, WALL)
    at = time.monotonic()
    time.sleep(ms / 1000)
    trace(DETACH, tid)
    return (time.monotonic() - at) * 1000


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("usage: hold.py <thread id> <ms>")
    print(f"held {sys.argv[1]} {hold(int(sys.argv[1]), float(sys.argv[2])):.1f} ms")
