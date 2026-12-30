"""Same length, other keys and messages: is every instruction and every cycle the same? Also SetSeed, SetTestKey, no hook, the demo messages."""
from t import *
import glob
from bulk import one
random.seed(11); m=M()
for l in (0,1,150,300,1232,4096):
    a=set(); b=set()
    for i in range(40):
        s=random.choice([bytes(32),b'\xff'*32,random.randbytes(32),random.randbytes(32)]); x=random.choice([bytes(l),b'\xff'*l,random.randbytes(l)])
        m.reset(i+1); m.seed(s); m.msg(x); b.add((m.call('PublicKey'),lib.sm_path(m.m))); lib.sm_setsv(m.m,1); a.add((m.call('Sign'),lib.sm_path(m.m)))
        assert m.peek(3,0xD000,64)==K.from_private_bytes(s).sign(x)
    assert len(a)==len(b)==1; print('length %4d: 40 keys and messages, one instruction path, %d cycles = %.2f s; key making %.2f s'%(l,list(a)[0][0],list(a)[0][0]/2097152,list(b)[0][0]/2097152))
m.reset(9); s=random.randbytes(32); m.poke(0,0xC200,s); m.call('SetSeed',bytes([0,0,0,0,0xC2,0,0,0])); m.msg(b'hello'); lib.sm_setsv(m.m,1); m.call('Sign'); assert m.peek(3,0xD000,64)==K.from_private_bytes(s).sign(b'hello')
lib.sm_setsv(m.m,5); m.call('SetTestKey'); assert lib.sm_sv(m.m)==5; m.call('Sign'); assert m.peek(3,0xD000,64)==K.from_private_bytes(bytes(range(32))).sign(b'hello')
m.poke(0,m.sym['wTick'][1],bytes(2)); m.call('Sign'); assert m.peek(3,0xD000,64)==K.from_private_bytes(bytes(range(32))).sign(b'hello'); print('SetSeed, SetTestKey, no hook: right')
n=0
for f in sorted(glob.glob(d+'/../ui/demos/*.bin')): one(m,bytes(range(32)),open(f,'rb').read()[:4096]); n+=1
print(n,'demo messages of the ui: right')
