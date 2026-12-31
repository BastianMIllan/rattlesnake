# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# cases.py WINDOW OUT RESULTS ... : every program that the loader gets in a window, and what each engine did with it. The first results are from Agave without the
# upgrade, which accepts all of these programs; the second ones from Anza's version
import sys,os,hashlib
from window import Window,LOADER,u32,u64
d,out=map(os.path.abspath,sys.argv[1:3]); w=Window(d); R=[[o for o,_u,_p in w.results(f)] for f in sys.argv[3:]]; os.makedirs(out+'/programs',exist_ok=True)
NAME={2:'deployWithMaxDataLen',3:'upgrade',6:'extendProgram'}; D=w.data
with open(out+'/cases.txt','w') as cases, open(out+'/did.txt','w') as did:
    for i in range(w.n):
        for program,acc,data in w.transactions[i]:
            tag=u32(data) if program==LOADER else None
            if tag not in NAME: continue
            code=D[acc[0]][45:]+bytes(u32(data,4)) if tag==6 else D[acc[3 if tag==2 else 2]][37:]
            f=out+'/programs/'+hashlib.sha256(code).hexdigest()[:24]
            if not os.path.exists(f): open(f,'wb').write(code)
            nothing=tag!=2 and acc[1] not in w.programs                              # its deployment was refused, so there is nothing to upgrade
            if tag==2 and R[1][i]=='ok': w.programs.add(acc[2])
            cases.write('%s %s\n'%(NAME[tag],f))
            did.write(('no-program' if nothing else ' '.join({'ok':'accept','InvalidAccountData':'reject'}.get(r[i],'other') for r in R))+'\n')
            if R[0][i]=='ok': D[acc[1 if tag==2 else 0]]=bytes(45)+code+bytes(max(0,u64(data,4)-len(code)) if tag==2 else 0)
