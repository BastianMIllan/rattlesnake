import ctypes as C, random, sys, hashlib, time, os
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey as K
from cryptography.hazmat.primitives.serialization import Encoding as En, PublicFormat as Pf
d=os.path.dirname(os.path.abspath(__file__))
lib=C.CDLL(d+'/sm83.so'); lib.sm_new.restype=C.c_void_p; lib.sm_call.restype=C.c_long
lib.sm_call.argtypes=[C.c_void_p,C.c_int,C.c_int,C.c_char_p,C.c_long]
for n in ('sm_reset','sm_poke','sm_peek','sm_sv','sm_bank','sm_ticks','sm_settick','sm_minsp','sm_prof'): getattr(lib,n).argtypes=[C.c_void_p]+{'sm_reset':[C.c_int],'sm_poke':[C.c_int,C.c_int,C.c_char_p,C.c_int],'sm_peek':[C.c_int,C.c_int,C.c_char_p,C.c_int],'sm_settick':[C.c_int],'sm_prof':[C.c_void_p]}.get(n,[])
lib.sm_ticks.restype=C.c_long; lib.sm_path.restype=C.c_uint64; lib.sm_path.argtypes=[C.c_void_p]
lib.sm_setsv.argtypes=[C.c_void_p,C.c_int]
class M:
    def __init__(s,rom=d+'/test.gbc',sym=d+'/test.sym'):
        r=open(rom,'rb').read(); s.m=lib.sm_new(r,len(r)); s.sym={}
        for l in open(sym):
            if ':' in l[:4]:
                a,n=l.split()[:2]; b,x=a.split(':'); s.sym[n]=(int(b,16),int(x,16))
        s.reset(1)
    def reset(s,seed):
        lib.sm_reset(s.m,seed); a=s.sym['TestTick'][1]; s.poke(0,s.sym['wTick'][1],a.to_bytes(2,'little')); lib.sm_settick(s.m,a)
    def poke(s,b,a,x): lib.sm_poke(s.m,b,a,bytes(x),len(x))
    def peek(s,b,a,n):
        q=C.create_string_buffer(n); lib.sm_peek(s.m,b,a,q,n); return q.raw
    def call(s,n,regs=None):
        b,a=s.sym[n]; s.r=C.create_string_buffer(bytes(regs or 8),8); c=lib.sm_call(s.m,b if b<200 and a<0xD000 else 16,a,s.r,2*10**9)
        assert c>0,(n,c,hex(-c%100000)); return c
    def msg(s,m): s.poke(0,0xC000,len(m).to_bytes(2,'little')); s.poke(1,0xD000,m)
    def seed(s,x): s.poke(3,0xD060,x); s.poke(3,0xD250,b'SEED'+b'....')
