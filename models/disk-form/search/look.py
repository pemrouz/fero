# The look as two stats: hold-(n+1) is absent, hold-n is the file I keep open. A holds 1. B and C may take 2 and 3,
# read the log, and clean away holds below their own. Every interleaving is walked. Bad: A answers a write that a
# taker did not read. FIRST: which stat comes first. CLEAN: 'low' deletes the lowest hold first, 'high' the highest.
import sys
def run(FIRST, CLEAN):
    # state: A step, stat results, files present, next number, takers' pcs, log flushed, who read before the flush
    seen=set(); bad=None; stack=[((0,None,None,frozenset({1}),2,('idle','idle'),False,False),())]
    while stack:
        s,t=stack.pop()
        if s in seen: continue
        seen.add(s); a,up,me,files,nx,tk,fl,missed=s
        def go(ns,l): stack.append((ns,t+(l,)))
        if a==0: go((1,up,me,files,nx,tk,True,missed),'A flushes')
        elif a in(1,2):
            what=FIRST if a==1 else ('mine' if FIRST=='next' else 'next')
            if what=='next': go((a+1,2 not in files,me,files,nx,tk,fl,missed),'A: hold-2 absent? %s'%(2 not in files))
            else: go((a+1,up,1 in files,files,nx,tk,fl,missed),'A: hold-1 mine? %s'%(1 in files))
        elif a==3 and up and me and missed:
            if bad is None or len(t)<len(bad): bad=t+('A answers',)
        for i in (0,1):
            p=tk[i]; w=lambda q:tuple(q if j==i else tk[j] for j in (0,1))
            if p=='idle' and nx<=3: go((a,up,me,files|{nx},nx+1,w(('read',nx)),fl,missed),'taker makes hold-%d'%nx)
            elif isinstance(p,tuple) and p[0]=='read': go((a,up,me,files,nx,w(('clean',p[1])),fl,missed or not fl),'taker %d reads the log'%p[1])
            elif isinstance(p,tuple) and p[0]=='clean':
                low=[f for f in files if f<p[1]]
                if low and p[1]==nx-1:
                    f=min(low) if CLEAN=='low' else max(low)
                    go((a,up,me,files-{f},nx,tk,fl,missed),'taker %d deletes hold-%d'%(p[1],f))
    return len(seen),bad
for F in('next','mine'):
    for C in('low','high'):
        n,b=run(F,C); print('stat hold-(n+1) first' if F=='next' else 'stat hold-n first   ','| clean the',C+'est first |',n,'states |','fine' if b is None else 'BROKEN: '+' > '.join(b))
