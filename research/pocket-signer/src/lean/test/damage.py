# makes damaged messages out of real ones and some that are built by hand; writes bad.bin
import random, struct, sys
def load(f):
    d=open(f,'rb').read(); i=0; r=[]
    while i<len(d):
        n=struct.unpack_from('<H',d,i)[0]; r.append(d[i+2:i+2+n]); i+=2+n
    return r
def save(f,ms):
    with open(f,'wb') as h:
        for m in ms: h.write(struct.pack('<H',len(m))+m)
def hurt(rnd,m):
    b=bytearray(m); k=rnd.randrange(9)
    if k==0: b=b[:rnd.randrange(len(b)+1)]
    elif k==1: b+=rnd.randbytes(rnd.randint(1,40))
    elif k==2: i=rnd.randrange(len(b)); b[i]^=1<<rnd.randrange(8)
    elif k==3: b[rnd.randrange(min(8,len(b)))]=rnd.randrange(256)
    elif k==4: i=rnd.randrange(len(b)); del b[i]
    elif k==5: i=rnd.randrange(len(b)); b.insert(i,rnd.randrange(256))
    elif k==6:
        for _ in range(3): b[rnd.randrange(len(b))]=rnd.choice([0,1,127,128,129,255])
    elif k==7: i=rnd.randrange(len(b)); b[i:i]=b'\x80'       # longer form of a length
    else:                                                     # the part behind the keys
        i=rnd.randrange(len(b)//2,len(b)); b[i]=rnd.randrange(256)
    return bytes(b)
def cu(n):
    o=b''
    while True:
        if n<128: return o+bytes([n])
        o+=bytes([n&127|128]); n>>=7
if __name__=='__main__':
    n=int(sys.argv[2]); rnd=random.Random(11); real=load(sys.argv[1])
    out=[hurt(rnd,rnd.choice(real)) for _ in range(n)]
    out+=[rnd.randbytes(rnd.randint(0,300)) for _ in range(100)]
    out+=[bytes([v])+rnd.randbytes(rnd.randint(0,300)) for v in (0x80,0x81,0x82,0xff) for _ in range(25)]
    k=[rnd.randbytes(32) for _ in range(130)]
    # sizes at the border: long data, 4096 and 4097 bytes, 255 empty instructions in v1, lengths of 3 bytes
    for total in (4094,4095,4096,4097,5000):
        head=bytes([1,0,1,2])+k[0]+k[1]+k[2]+b'\x01'+bytes([1,0]); d=total-len(head)-2
        out.append(head+cu(d)+rnd.randbytes(d))
    out.append(b'\x81\x01\x00\x01'+bytes(4)+k[2]+bytes([255,2])+k[0]+k[1]+bytes([1,0,0,0])*255)
    out.append(b'\x81\x01\x00\x01'+bytes(4)+k[2]+bytes([255,2])+k[0]+k[1]+bytes([1,1,1,0])*255+bytes([0,7])*255)
    out.append(bytes([1,0,1,120])+b''.join(k[:120])+k[121]+b'\x00')
    out.append(bytes([1,0,1,2])+k[0]+k[1]+k[2]+b'\xff\xff\x03')
    out.append(bytes([1,0,1])+b'\xff\xff\x03'+k[0]+k[1]+k[2])
    out.append(bytes([1,0,1])+b'\x80\x10'+k[0]+k[1]+k[2])
    # lookup tables: every number of accounts around 256
    for w,r in ((200,54),(200,55),(127,127),(0,254),(254,0),(255,0),(128,126)):
        t=k[5]+cu(w)+rnd.randbytes(w)+cu(r)+rnd.randbytes(r); a=bytes([0,1,2,3,100,200,253,254,255])
        for q in (a,a[:-1],a[:-2]):
            out.append(b'\x80'+bytes([1,0,1,2])+k[0]+k[1]+k[2]+b'\x01'+bytes([1])+cu(len(q))+q+b'\x00\x01'+t)
    out.append(b'\x80'+bytes([1,0,1,2])+k[0]+k[1]+k[2]+b'\x00\x01'+k[3]+b'\x00\x00')
    save(sys.argv[3],out); print(len(out),'messages')
