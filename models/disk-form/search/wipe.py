# A person deletes data/ while servers run, as rm -rf does: one file at a time, the table's folder first and then the log,
# or the other way. A server that finds its hold gone asks LOG: does its own log file still have its name?
#   'after'  asked only when the hold is gone, as the page has it: log gone = stop whole; log there = this group is lost, go on
#   'round'  asked at every look: the log file has no name = stop whole, whatever the holds say
# Bad: a server answers a write while its log file has no name (nothing on disk holds the write), or no hold.
from collections import deque
def run(LOG,ORDER):
    # hold: 0 none, else maker's take id; logs: named? per server; rm: how far the delete is; server: (pc, take id)
    init=(1,(True,True),0,(('lead',1),('out',0)),2)
    par={init:None}; q=deque([init])
    def end(s,l):
        path=[l]; c=s
        while par[c]: path.append(par[c][1]); c=par[c][0]
        return len(par),path[::-1]
    while q:
        s=q.popleft(); hold,logs,rm,ps,nid=s; out=[]
        todo=('table','log0','log1') if ORDER=='table first' else ('log0','log1','table')
        if rm<3:
            x=todo[rm]
            out.append(((0 if x=='table' else hold,tuple(False if x=='log%d'%j else logs[j] for j in (0,1)),rm+1,ps,nid),'the delete removes '+{'table':"the table's folder",'log0':"S0's log file",'log1':"S1's log file"}[x]))
        for i in (0,1):
            pc,t=ps[i]
            def go(np,l,h=hold,k=nid): out.append(((h,logs,rm,tuple(np if j==i else ps[j] for j in (0,1)),k),'S%d %s'%(i,l)))
            if pc=='out' and hold==0 and nid<5: go(('lead',nid),'makes the folder and hold-1',h=nid,k=nid+1)
            elif pc=='lead': go(('hold',t),'writes a line and flushes it')
            elif pc=='hold':
                if hold==t: go(('log' if LOG=='round' else 'answer',t),'looks: hold-1 is its own')
                elif not logs[i]: go(('stopped',0),'looks: hold gone, log gone, stops whole')
                else: go(('out',0),'looks: hold gone, log there, loses this group alone')
            elif pc=='log': go(('answer',t) if logs[i] else ('stopped',0),'looks: its log file %s'%('has its name' if logs[i] else 'is gone, stops whole'))
            elif pc=='answer':
                # the log had gone before this write's look began: nothing the person did after the answer explains the loss
                go(('lead',t),'answers')
        for ns,l in out:
            i=int(l[1]) if l[0]=='S' else None
            if ns not in par: par[ns]=(s,l); q.append(ns)
        # bad: an answer given, with the log gone since before the line was flushed
        for i in (0,1):
            if ps[i][0]=='hold' and hold==ps[i][1] and not logs[i] and LOG=='after' and rm==3: return end(s,'S%d looks: hold-1 is its own, ANSWERS; its log file was deleted before'%i)
            if ps[i][0]=='answer' and not logs[i] and LOG=='round':
                # allowed only if the file went after the look at it: walk back to that look
                c=s; ok=False
                while par[c]:
                    if par[c][1]=='S%d looks: its log file has its name'%i: ok=True; break
                    c=par[c][0]
                if not ok: return end(s,'S%d ANSWERS'%i)
    return len(par),None
for L in ('after','round'):
    for O in ('table first','log first'):
        n,b=run(L,O); print('log file asked %-6s| %-12s| %6d states |'%(L,O,n),'fine' if b is None else 'BROKEN in %d steps'%len(b))
        if b: print('   '+'\n   '.join(b))
