#!/usr/bin/env python3
"""Mechanical provenance check for a spec's Requested quotes.
Usage: check_quotes.py <spec.md> [more.md ...]
Finds every `>` quote block followed by a stamp paragraph starting with
`YYYY-MM-DD[ HH:MM], <Claude Code|Codex|Pi> session `<id>``, then checks that each
`…`-separated segment of the quote occurs verbatim (whitespace-normalised) in one of
that session's person messages (text, slash-command args, goal objectives) in the corpus,
and that the stamp's time matches that message's UTC minute when a time is given."""
import json,re,sys,os,glob,collections
D=os.environ.get('PROVENANCE_CORPUS') or os.path.join(os.path.dirname(os.path.abspath(__file__)),'..','..','..','tmp','provenance')
def norm(s): return re.sub(r'\s+',' ',s).strip()
by=collections.defaultdict(list)
for f in glob.glob(D+'/*-person.jsonl'):
    for l in open(f):
        r=json.loads(l)
        t=r['text']+'\n'+'\n'.join(i['text'] for i in r.get('injected',[]) if isinstance(i,dict))
        if r['kind']=='question': t=r['text']
        by[r['session']].append((norm(t),r['time'],r['id']))
        for s in r.get('also_in',[]) or []: by[s].append((norm(t),r['time'],r['id']))
STAMP=re.compile(r'^(\d{4}-\d{2}-\d{2})(?: (\d{2}:\d{2}))?,\s*(Claude Code|Codex|Pi) session `([0-9a-zA-Z-]+)`')
def blocks(md):
    lines=md.split('\n'); i=0; out=[]
    while i<len(lines):
        if lines[i].startswith('>'):
            q=[]
            while i<len(lines) and (lines[i].startswith('>') or (lines[i].strip()=='' and i+1<len(lines) and lines[i+1].startswith('>'))):
                q.append(re.sub(r'^>\s?','',lines[i])); i+=1
            j=i
            while j<len(lines) and lines[j].strip()=='' : j+=1
            out.append(('\n'.join(q),lines[j] if j<len(lines) else '',i)); continue
        i+=1
    return out
bad=0;ok=0;nostamp=0
for path in sys.argv[1:]:
    md=open(path).read()
    for q,stamp,ln in blocks(md):
        m=STAMP.match(stamp.strip())
        if not m: nostamp+=1; print(f'{path}:{ln}: quote without a valid stamp line: {stamp[:70]!r}'); continue
        date,hm,harn,sid=m.groups()
        q=q.replace('\\<','<')
        segs=[norm(s) for s in re.split(r'…|\.\.\.\s*$',q) if norm(s)]
        cands=by.get(sid,[])
        if not cands: bad+=1; print(f'{path}:{ln}: session {sid} not in corpus'); continue
        hit=None
        for t,tm,i in cands:
            if all(s in t for s in segs) and (not hm or tm==f'{date} {hm}') and tm.startswith(date): hit=i;break
        if hit: ok+=1
        else:
            any_text=[i for t,tm,i in cands if all(s in t for s in segs)]
            why='text found in '+','.join(any_text[:3])+' but time/date differs' if any_text else 'quote text not found verbatim in that session'
            bad+=1; print(f'{path}:{ln}: FAIL {why}: {q[:90]!r}')
print(f'checked ok={ok} fail={bad} no-stamp={nostamp}')
sys.exit(1 if bad or nostamp else 0)
