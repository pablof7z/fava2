#!/usr/bin/env python3
"""Extract the user's own typed words (author == person), his slash-command arguments and goal objectives, and AskUserQuestion answers from digdig archives (~/.digdig/workspaces/<ws>/sessions/*/digdig.json) into <out>/{fava2,predecessors}-person.jsonl.
Usage: build.py [workspace=fava] [out=<repo>/tmp/provenance]. Long messages are expanded from their [attachmentN] placeholders. Forked-session copies are folded into one row (also_in). Each row carries the last agent message before it (preceding_agent_message) so a bare "yes" can be recorded with what it answered."""
import json,glob,os,sys,datetime
ws=sys.argv[1] if len(sys.argv)>1 else 'fava'
out=sys.argv[2] if len(sys.argv)>2 else os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','..','..','tmp','provenance')
os.makedirs(out,exist_ok=True)
root=os.path.expanduser(f'~/.digdig/workspaces/{ws}/sessions')
HARN={'claude-code':'Claude Code','codex':'Codex','pi':'Pi'}
def utc(t): return datetime.datetime.fromtimestamp(t,datetime.timezone.utc).strftime('%Y-%m-%d %H:%M')
rows=[]
for p in glob.glob(root+'/*/digdig.json'):
    d=json.load(open(p))
    sid=d['session']['id']; cwd=d['session'].get('cwd') or ''
    h=HARN.get(d['harness'],d['harness'])
    sess=os.path.basename(os.path.dirname(p))
    last_agent=''
    for e in d['events']:
        if e['type']=='message' and e['message']['role']=='assistant':
            t='\n'.join(c.get('text','') for c in e['message'].get('content',[]) if c.get('type')=='text').strip()
            if t: last_agent=t
        if e['type']=='message' and e['message']['role']=='user' and e['message'].get('author')=='person':
            m=e['message']
            text='\n'.join(c.get('text','') for c in m.get('content',[]) if c.get('type')=='text')
            import re
            inj=[]
            for i in m.get('injected',[]):
                t=i.get('part',{}).get('text','')
                if i['kind']=='command':
                    inj.append(dict(kind='slash-command',text=t))
                elif i['kind']=='codex_internal_context':
                    mo=re.search(r'<objective>(.*?)</objective>',t,re.S)
                    if mo: inj.append(dict(kind='codex-goal-objective',text=mo.group(1).strip()))
                elif i['kind']=='interrupted':
                    inj.append(dict(kind='interrupted',text=t))
            if not text.strip() and not inj: continue
            att=m.get('attachments') or {}
            full=text
            for name,a in att.items():
                full=full.replace('['+name+']',a.get('text',''))
            rows.append(dict(kind='message',time=utc(e['time']),ts=e['time'],harness=h,session=sid,archive=sess,cwd=cwd,seq=e['seq'],text=full,shown=text,injected=inj,attachments=sorted(att),preceding_agent_message=last_agent[-1500:]))
        elif e['type']=='question':
            rows.append(dict(kind='question',time=utc(e['time']),ts=e['time'],harness=h,session=sid,archive=sess,cwd=cwd,seq=e['seq'],text=json.dumps(e,ensure_ascii=False)))
rows.sort(key=lambda r:(r['ts'],r['session'],r['seq']))
seen={}
dd=[]
for r in rows:
    k=(r['ts'],r['kind'],r['text'],json.dumps(r.get('injected'),sort_keys=True))
    if k in seen:
        seen[k].setdefault('also_in',[]).append(r['session']); continue
    seen[k]=r; dd.append(r)
rows=dd
f2=[r for r in rows if '/Work/fava2' in r['cwd']]
rest=[r for r in rows if '/Work/fava2' not in r['cwd']]
for name,rs in (('fava2',f2),('predecessors',rest)):
    with open(f'{out}/{name}-person.jsonl','w') as fh:
        for i,r in enumerate(rs): r['id']=f'{name[0]}{i+1:05d}'; fh.write(json.dumps(r,ensure_ascii=False)+'\n')
    print(name,len(rs),'messages',sum(1 for r in rs if r['kind']=='message'),'questions',sum(1 for r in rs if r['kind']=='question'),rs[0]['time'],'..',rs[-1]['time'])
