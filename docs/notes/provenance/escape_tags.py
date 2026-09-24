#!/usr/bin/env python3
"""Escape `<tag>`-looking text inside quote blocks (lines starting with `>`), outside code spans, so Markdown renders it: `<` -> `\\<`. Idempotent."""
import re,sys
for p in sys.argv[1:]:
    out=[];n=0
    for l in open(p).read().split('\n'):
        if l.startswith('>'):
            parts=re.split(r'(`[^`]*`)',l)
            for i in range(0,len(parts),2):
                new=re.sub(r'(?<!\\)<(?=[A-Za-z/!?])',r'\\<',parts[i])
                if new!=parts[i]: n+=1
                parts[i]=new
            l=''.join(parts)
        out.append(l)
    open(p,'w').write('\n'.join(out)); print(p.split('/')[-1],n,'lines escaped')
