# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# held.py WINDOW ... : what the engines did with each program, against the check that is proven in Lean. Where the loader stopped before it looked at the code, nothing is counted
import sys,collections
ENGINES=['Agave without the upgrade',"Anza's version",'Fang, as the AI built it','Fang, corrected',"Toly's engine, as the AI built it","Toly's engine, corrected"]
same=collections.Counter(); bad=collections.Counter(); n=rejected=0
for d in sys.argv[1:]:
    v,c,z=[[l for l in open(d+'/lean/'+f).read().splitlines() if l] for f in ('verdict.txt','cases.txt','did.txt')]; assert len(v)==len(c)==len(z)
    for verdict,case,did in zip(v,c,z):
        did=did.split(' ')
        if not all(x in ('accept','reject') for x in did): continue
        assert verdict in ('accept','reject'),case; n+=1; rejected+=verdict=='reject'
        for e,x in zip(ENGINES,did): same[e]+=x==verdict; bad[e,case.split(' ')[0]]+=x!=verdict
print('%s programs examined, %s of them to reject'%(format(n,','),format(rejected,',')))
for e in ENGINES[1:]: print('%-36s %6s of %s as the proven check says%s'%(e,format(same[e],','),format(n,','),''.join('; %s different at %s'%(k,m) for (g,m),k in sorted(bad.items()) if g==e and k)))
