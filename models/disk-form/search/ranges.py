# `start` names ranges of places in a log file, not a holder number in each line. One group, two servers, one log file each.
# A server may lose the group (or let it go) and take it again while lines it wrote under the older hold still wait in its
# queue. A line says its index in the group's log; a later line at an index replaces that one and all above, as Raft's does.
# FROM: what "my own lines begin at" is set to when a hold begins:
#   'written' the last place written to the file        'queued' the place after the last line queued
# Bad: a taker that reads now would not find every answered write. Every interleaving is walked.
from collections import deque
MAXN,MAXW=4,3
def replay(refs,logs):
    st=[]
    for (p,a,b) in refs:
        for (i,w) in logs[p][a:b]:
            if i<=len(st)+1: st=st[:i-1]+[w]
    return tuple(st)
def run(FROM):
    # logs per server; queue per server; waiting (hold n, w) per server; phase per server (pc,n,state,refs); starts: n -> (server, refs, from)
    P=(0,1)
    init=(((),()),((),()),((),()),(('out',0,(),()),('out',0,(),())),(),0,(),0)
    par={init:None}; q=deque([init])
    def view(starts,logs):
        if not starts: return (),()
        p,refs,a=starts[-1][1:]
        refs=refs+((p,a,len(logs[p])),)
        return replay(refs,logs),refs
    while q:
        s=q.popleft(); logs,que,wait,ps,starts,hold,ans,w=s; out=[]
        st,_=view(starts,logs)
        if not set(ans)<=set(st):
            path=['a taker now reads %s; answered were %s'%(list(st),list(ans))]; c=s
            while par[c]: path.append(par[c][1]); c=par[c][0]
            return len(par),path[::-1]
        for i in P:
            pc,n,mine,refs=ps[i]
            put=lambda t,v:tuple(v if j==i else t[j] for j in P)
            if pc=='out' and hold<MAXN: out.append(((logs,que,wait,put(ps,('read',hold+1,(),())),starts,hold+1,ans,w),'S%d takes hold-%d'%(i,hold+1)))
            elif pc=='read':
                below=tuple(x for x in starts if x[0]<n); m,r=view(below,logs)
                out.append(((logs,que,wait,put(ps,('begin',n,m,r)),starts,hold,ans,w),'S%d reads %s'%(i,list(m))))
            elif pc=='begin':
                a=len(logs[i])+(len(que[i]) if FROM=='queued' else 0)
                ns=tuple(sorted(starts+((n,i,refs,a),)))
                out.append(((logs,que,wait,put(ps,('lead',n,mine,())),ns,hold,ans,w),'S%d writes start-%d, its own lines from place %d'%(i,n,a+1)))
            elif pc=='lead':
                if w<MAXW: out.append(((logs,put(que,que[i]+((len(mine)+1,w+1,n),)),wait,put(ps,('lead',n,mine+(w+1,),())),starts,hold,ans,w+1),'S%d queues write %d at index %d'%(i,w+1,len(mine)+1)))
                out.append(((logs,que,wait,put(ps,('out',0,(),())),starts,hold,ans,w),'S%d is told hold-%d is lost, or lets it go'%(i,n))) if hold>n or True else None
            if que[i] and not wait[i]:
                k=1
                out.append(((put(logs,logs[i]+tuple((x,y) for x,y,_ in que[i][:k])),put(que,que[i][k:]),put(wait,tuple((z,y) for _,y,z in que[i][:k])),ps,starts,hold,ans,w),'S%d writes and flushes write %d'%(i,que[i][0][1])))
            if wait[i]:
                z,y=wait[i][0]; ok=hold==z and pc=='lead' and n==z
                out.append(((logs,que,put(wait,()),ps,starts,hold,tuple(sorted(ans+(y,))) if ok else ans,w),'S%d looks for hold-%d: %s'%(i,z,'answers write %d'%y if ok else 'lost, no answer')))
        for ns,l in out:
            if ns not in par: par[ns]=(s,l); q.append(ns)
    return len(par),None
for F in ('written','queued'):
    n,b=run(F); print('own lines begin after the last line %-8s| %8d states |'%(F,n),'fine' if b is None else 'BROKEN in %d steps'%len(b))
    if b: print('   '+'\n   '.join(b))
