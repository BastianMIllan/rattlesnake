# Copyright 2026 The rattlesnake Authors
# SPDX-License-Identifier: Apache-2.0
#
# window.py : reads a set of test transactions, the records of Agave and Fang, and the lines that `oneby` writes
import struct
LOADER=bytes.fromhex('02a8f6914e88a1b0e210153ef763ae2b00c2b93d16c124d2c0537a1004800000')      # BPFLoaderUpgradeab1e11111111111111111111111
RENT=bytes.fromhex('06a7d517192c5c51218cc94c3d4af17f58daee089ba1fd44e3dbd98a00000000')
ERRORS='GenericError InvalidArgument InvalidInstructionData InvalidAccountData AccountDataTooSmall InsufficientFunds IncorrectProgramId MissingRequiredSignature AccountAlreadyInitialized UninitializedAccount UnbalancedInstruction ModifiedProgramId ExternalAccountLamportSpend ExternalAccountDataModified ReadonlyLamportChange ReadonlyDataModified DuplicateAccountIndex ExecutableModified RentEpochModified NotEnoughAccountKeys AccountDataSizeChanged AccountNotExecutable AccountBorrowFailed AccountBorrowOutstanding DuplicateAccountOutOfSync Custom InvalidError ExecutableDataModified ExecutableLamportChange ExecutableAccountNotRentExempt UnsupportedProgramId CallDepth MissingAccount ReentrancyNotAllowed MaxSeedLengthExceeded InvalidSeeds InvalidRealloc ComputationalBudgetExceeded PrivilegeEscalation ProgramEnvironmentSetupFailure ProgramFailedToComplete ProgramFailedToCompile Immutable IncorrectAuthority'.split()
def short(b,q):
    v=s=0
    while True:
        c=b[q]; q+=1; v|=(c&127)<<s; s+=7
        if c<128: return v,q
def transaction(b,q):
    """where a transaction of the oldest format ends, and its instructions: [(program, accounts, data)]"""
    m,q=short(b,q); q+=64*m; assert not b[q]&128; m,q=short(b,q+3); keys=[b[q+32*i:q+32*i+32] for i in range(m)]; m,q=short(b,q+32*m+32); out=[]
    for _ in range(m):
        program=keys[b[q]]; c,q=short(b,q+1); accounts=[keys[x] for x in b[q:q+c]]; c,q=short(b,q+c); out.append((program,accounts,b[q:q+c])); q+=c
    return q,out
def u32(b,q=0): return struct.unpack_from('<I',b,q)[0]
def u64(b,q=0): return struct.unpack_from('<Q',b,q)[0]
def blocks(w):
    """[(slot, [bytes of a transaction])]"""
    rows=open(w+'/slots.idx','rb').read(); raw=open(w+'/blocks.bin','rb').read(); out=[]
    for i in range(1,len(rows)//384):
        r=rows[384*i:384*i+384]
        if r[16]&1: continue                                                        # a slot without a block
        b=raw[u64(r,24):u64(r,24)+u64(r,32)]; n=u32(b); k=(4+4*n+7)//8*8; t=[]
        for l in struct.unpack_from('<%dI'%n,b,4):
            p=b[k:k+l]; k+=l; q=8
            for _ in range(u64(p)):
                m=u64(p,q+40); q+=48
                for _ in range(m): e,_x=transaction(p,q); t.append(p[q:e]); q=e
        assert len(t)==u32(r,48); out.append((u64(r),t))
    return out
class Window:
    def __init__(self,w):
        self.names=[l.split(' ',1)[1] for l in open(w+'/names.txt').read().splitlines()]; self.n=len(self.names)
        self.transactions=[transaction(t,0)[1] for _slot,ts in blocks(w) for t in ts]; assert len(self.transactions)==self.n
        index=open(w+'/accounts.idx','rb').read(); raw=open(w+'/accounts.bin','rb').read(); self.data={}; self.programs=set()
        for i in range(0,len(index),104):
            r=index[i:i+104]
            if r[93]: self.data[r[:32]]=raw[u64(r,80):u64(r,80)+u32(r,88)]
            if r[92]: self.programs.add(r[:32])
        self.rent=u64(self.data[RENT])                                              # lamports for a byte
    def results(self,f):
        """[(outcome, compute units, balance of the payer afterwards)]"""
        if f.endswith('.txt'):
            out=[]
            for l in open(f).read().splitlines(): u,p,o=l.split(' ',2); out.append((o[8:-1] if o.startswith('Builtin(') else o,int(u),int(p)))
        else:
            b=open(f,'rb').read(); k=len(b)-72*self.n; out=[]
            for i in range(self.n):
                r=b[k+72*i:k+72*i+72]; e=r[1:1+r[0]]; o='ok' if not e else ERRORS[u32(e,5)] if u32(e)==8 else 'transaction error %d'%u32(e); out.append((o,u32(r,32),u64(r,24)))
        assert len(out)==self.n; return out
