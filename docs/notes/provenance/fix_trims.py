#!/usr/bin/env python3
"""Mark unmarked quote trims with … (rule: shorten a quote only with …).
Usage: fix_trims.py [--check] spec.md ...   (--check: only report, exit 1 if any unmarked)"""
import json,re,sys,os,glob,collections
D=os.environ.get('PROVENANCE_CORPUS') or os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','..','..','tmp','provenance')
def norm(s): return re.sub(r'\s+',' ',s).strip()
def unwrap(t):
    t=t.strip()
    changed=True
    while changed:
        changed=False
        for pat in (r'^<command-message>.*?</command-message>\s*',r'^<command-name>.*?</command-name>\s*',r'^<command-args>\s*',r'^<tg-message[^>]*>\s*'):
            t2=re.sub(pat,'',t,count=1,flags=re.S)
            if t2!=t: t=t2; changed=True
        for pat in (r'\s*</command-args>\s*$',r'\s*</tg-message>\s*$'):
            t2=re.sub(pat,'',t,count=1,flags=re.S)
            if t2!=t: t=t2; changed=True
    return t.strip()
by=collections.defaultdict(list)
for f in glob.glob(D+'/*-person.jsonl'):
    for l in open(f):
        r=json.loads(l)
        parts=[r['text']]+[i['text'] for i in r.get('injected',[]) if isinstance(i,dict)]
        if r['kind']=='question': parts=[r['text']]
        for p in parts:
            for s in [r['session']]+(r.get('also_in') or []):
                by[s].append((norm(p),r['time']))
STAMP=re.compile(r'^(\d{4}-\d{2}-\d{2})(?: (\d{2}:\d{2}))?,\s*(Claude Code|Codex|Pi) session `([0-9a-zA-Z-]+)`')
check='--check' in sys.argv
files=[a for a in sys.argv[1:] if not a.startswith('--')]
unmarked=0;changed_files=0
for path in files:
    lines=open(path).read().split('\n'); i=0; edits=[]
    while i<len(lines):
        if lines[i].startswith('>'):
            start=i
            while i<len(lines) and (lines[i].startswith('>') or (lines[i].strip()=='' and i+1<len(lines) and lines[i+1].startswith('>'))): i+=1
            end=i  # exclusive
            j=end
            while j<len(lines) and lines[j].strip()=='': j+=1
            m=STAMP.match(lines[j].strip()) if j<len(lines) else None
            if not m: continue
            date,hm,harn,sid=m.groups()
            qlines=[re.sub(r'^>\s?','',l) for l in lines[start:end]]
            q='\n'.join(qlines).replace('\\<','<')
            segs=[norm(s) for s in re.split(r'…',q)]
            nonempty=[s for s in segs if s]
            if not nonempty: continue
            lead_marked=q.lstrip().startswith('…'); trail_marked=q.rstrip().endswith('…')
            first,last=nonempty[0],nonempty[-1]
            cand=None
            for t,tm in by.get(sid,[]):
                if all(s in t for s in nonempty) and tm.startswith(date) and (not hm or tm==f'{date} {hm}'): cand=t;break
            if cand is None: continue
            cand=unwrap(cand)
            need_lead=(not lead_marked) and not cand.startswith(first)
            need_trail=(not trail_marked) and not cand.endswith(last)
            drop_lead=lead_marked and cand.startswith(first)
            drop_trail=trail_marked and (cand.endswith(last) or cand.rstrip(' .')==last.rstrip(' .'))
            # allow trailing punctuation-only differences
            if need_trail and cand.rstrip(' .')[-len(last.rstrip(' .')):]==last.rstrip(' .') and cand.rstrip(' .').endswith(last.rstrip(' .')): need_trail=False
            if need_lead or need_trail or drop_lead or drop_trail:
                unmarked+=1
                edits.append((start,end,need_lead,need_trail,drop_lead,drop_trail))
            continue
        i+=1
    if not check and edits:
        for start,end,lead,trail,dl,dt in reversed(edits):
            if dl:
                lines[start]=re.sub(r'^(>\s?)…\s?',r'\1',lines[start],count=1)
                if lines[start].strip()=='>' : lines[start]=lines[start]
            if dt:
                lines[end-1]=re.sub(r'\s?…\s*$','',lines[end-1])
            if lead:
                l=lines[start]; body=re.sub(r'^>\s?','',l)
                lines[start]='> … '+body if body.strip() else '> …'
            if trail:
                l=lines[end-1]
                while l.strip() in ('>',) and end-2>=start: end-=1; l=lines[end-1]
                lines[end-1]=l.rstrip()+' …'
        open(path,'w').write('\n'.join(lines)); changed_files+=1
    print(f'{os.path.basename(path)}: {len(edits)} quotes {"need" if check else "fixed"} marks')
print('total unmarked',unmarked)
sys.exit(1 if check and unmarked else 0)
