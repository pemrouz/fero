# Taking by "list the folder, make the highest + 1": the list and the make are two steps, and old holds are deleted, lowest
# first, by a holder that has read. Every interleaving of three servers is walked, to hold-5. Bad: a server answers a write
# that the holder of a higher number, which has read already, did not read; or two servers each pass their look at once.
# AGAIN: after the make, list again; a higher hold there means this one is lost.
# KEEP: how many holds below its own a holder leaves standing.
import sys
from collections import deque
MAX=5
def run(AGAIN,KEEP):
    # files: hold numbers -> maker's take id; each server: (pc, n, take id, what it saw) ; w: flushed writes as (take id), reads: take id -> set seen
    init=(frozenset({(1,0)}),(('lead',1,0),('idle',0,0),('idle',0,0)),1,frozenset(),frozenset({(0,frozenset())}))
    par={init:None}; q=deque([init])
    while q:
        s=q.popleft(); files,ps,nid,log,reads=s; F=dict(files); R=dict(reads); hi=max(F)
        out=[]
        for i,p in enumerate(ps):
            pc,n,t=p
            def go(np,lab,files=files,nid=nid,log=log,reads=reads): out.append(((files,tuple(np if j==i else ps[j] for j in range(3)),nid,log,reads),'S%d %s'%(i,lab)))
            if pc=='idle' and hi<MAX: go(('listed',hi,0),'lists: hold-%d is the highest'%hi)
            elif pc=='listed':
                if n+1 in F: go(('idle',0,0),'finds hold-%d there, starts over'%(n+1))
                elif nid<6: go(('made' if AGAIN else 'read',n+1,nid),'makes hold-%d'%(n+1),files=files|{(n+1,nid)},nid=nid+1)
            elif pc=='made':
                if hi>n: go(('idle',0,0),'lists again: hold-%d is higher, lost'%hi)
                else: go(('read',n,t),'lists again: its own is the highest')
            elif pc=='read': go(('lead',n,t),'reads the log, begins hold-%d'%n,reads=reads|{(t,log)})
            elif pc=='lead':
                low=[f for f in F if f<n-KEEP]
                if low and F.get(n)==t: go(p,'deletes hold-%d'%min(low),files=frozenset(x for x in files if x[0]!=min(low)))
                if t not in log: go(('look1',n,t),'writes a line and flushes it',log=log|{t})
                go(('idle',0,0),'lets hold-%d go'%n)
            elif pc=='look1': go(('look2' if n+1 not in F else 'idle',n if n+1 not in F else 0,t if n+1 not in F else 0),'looks: hold-%d %s'%(n+1,'absent' if n+1 not in F else 'there, lost'))
            elif pc=='look2':
                if F.get(n)!=t: go(('idle',0,0),'looks: hold-%d is not its own, lost'%n)
                else:
                    # answered: every take with a higher number that has read must have read this line
                    miss=[m for m,x in F.items() if m>n and x in R and t not in R[x]]
                    if miss:
                        path=['S%d looks: hold-%d is its own, ANSWERS; the holder of hold-%d never read that line'%(i,n,miss[0])]; c=s
                        while par[c]: path.append(par[c][1]); c=par[c][0]
                        return len(par),path[::-1]
                    go(('lead',n,t),'looks: hold-%d is its own, answers'%n)
        for ns,l in out:
            if ns not in par: par[ns]=(s,l); q.append(ns)
    return len(par),None
for A in (False,True):
    for K in (0,1):
        n,b=run(A,K); print('list again after the make: %-5s| holds left below its own: %d | %8d states |'%(A,K,n),'fine' if b is None else 'BROKEN in %d steps'%len(b))
        if b: print('   '+'\n   '.join(b))
