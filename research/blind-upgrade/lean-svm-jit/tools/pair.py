# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# pair.py RECORD LINES WINDOW ... : the results of Agave or Fang next to those of lean-svm-jit: outcome, compute units, balance of the payer
import sys,collections
from window import Window,LOADER,u32,u64
# the names that this engine has for the ways in which a program can fail to finish
ALSO={('ProgramFailedToComplete',x) for x in 'OutOfCompute SyscallAbort ExecutionOverrun AccessViolation InvalidCallTarget CallDepthExceeded'.split()}|{('ComputationalBudgetExceeded','OutOfCompute')}
total=same=empty=0; other=collections.Counter()
for d in sys.argv[3:]:
    w=Window(d); size={k:len(v) for k,v in w.data.items()}; paid=collections.Counter()
    for i,((a,ua,pa),(o,u,p)) in enumerate(zip(w.results(d+'/'+sys.argv[1]),w.results(d+'/'+sys.argv[2]))):
        for program,acc,data in w.transactions[i]:
            if program!=LOADER or a!='ok': continue
            tag=u32(data)
            if tag==2: w.programs.add(acc[2]); size[acc[1]]=45+u64(data,4)
            if tag==6: size[acc[0]]+=u32(data,4)
            # At an upgrade Agave 4.5.1 pays back the rent of the room that the new program doesn't need. The loader of 4.3.2, which this engine follows, keeps it
            if tag==3: new=size[acc[2]]-37+45; paid[acc[3]]+=(size[acc[0]]-new)*w.rent; size[acc[0]]=new
        program,acc,data=w.transactions[i][-1]; total+=1
        if program==LOADER and u32(data)==3: pa-=paid[acc[3]]
        if (a==o or (a,o) in ALSO) and ua==u and pa==p: same+=1
        # a call of an account in which no program is, because its deployment was refused. Both fail, and this engine reports it before the transaction starts, with or without the upgrade
        elif (a,o)==('UnsupportedProgramId','InvalidProgramForExecution') and program not in w.programs: empty+=1
        else: other[w.names[i].split(' ')[0],a,o,'' if ua==u else 'other units','' if pa==p else 'other balance']+=1
print('%s transactions: %s the same, %s calls of a program that was refused before, %s different'%tuple(format(x,',') for x in (total,same,empty,total-same-empty)))
for k,v in other.most_common(8): print('%8d  %s'%(v,' | '.join(x for x in k if x)))
