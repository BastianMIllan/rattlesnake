#!/usr/bin/env python3
"""Writes the unrolled parts of the signer as RGBDS source: field.inc, wram.inc, sha.inc, shasched.inc, shak.inc."""
L=2**252+27742317777372353535851937790883648493
out=[]
def e(*a):
    for s in a:
        for t in s.split(';'):
            t=t.strip()
            if t: out.append(t if t.endswith(':') else '    '+t)
def flush(fn):
    global out
    open(fn,'w').write('; made by gen.py, do not edit\n'+'\n'.join(out)+'\n'); out=[]
def rep(n,s):
    for _ in range(n): e(s)

# ---------- code that runs in WRAM bank 4 while table banks are mapped ----------
SETROW='and 7;or MULBANK;ld [$2000],a;ld a,c;rrca;rrca;and $3e;or $40;ld d,a'
def chain(name,const=None):
    if name: e(name+':')
    for j in range(32):
        if const is None: e('ld e,0;ld a,[de];adc a,[hl];ld [hl+],a')
        else:
            v=const>>(8*j)&255
            if v: e('ld e,%d;ld a,[de];adc a,[hl];ld [hl+],a'%v)
            else: e('ld a,[hl];adc a,0;ld [hl+],a')
e('SgMulCore:')
e('set 6,l;ld a,[hl];res 6,l;ld c,a',SETROW)
chain('SgMulLo')
e('ld a,0;adc a,0;ld [hl],a;inc d;ld a,l;sub 31;ld l,a')
chain('SgMulHi')
e('ld a,l;sub 32;ld l,a;cp 32;jp nz,SgMulCore','ld a,BANK(Sign);ld [$2000],a;ret')
# Montgomery reduction modulo L: P (64 bytes) -> P[32..63] and overflow in b
NP=(-pow(L,-1,256))%256
e('SgRedcCore:','ld hl,vP;ld b,0','SgRedcRow:')
e('ld a,%d;ld [$2000],a;ld d,%d;ld e,[hl];ld a,[de];ld c,a'%(24+(NP&7),0x40+2*(NP>>3)),SETROW)
chain('',L)
e('ld a,[hl];adc a,b;ld [hl],a;ld a,0;adc a,0;ld b,a;inc d;ld a,l;sub 31;ld l,a')
chain('',L)
e('ld a,b;adc a,0;ld b,a;ld a,l;sub 32;ld l,a;cp 32;jp nz,SgRedcRow','ld a,BANK(Sign);ld [$2000],a;ret')
# copy 32 table bytes from bank a, hl -> de, each byte ANDed with c
e('SgCopyRow:','ld [$2000],a;ld b,4','.l:'); rep(8,'ld a,[hl+];and c;ld [de],a;inc e')
e('dec b;jr nz,.l','ld a,BANK(Sign);ld [$2000],a;ret')
# ---------- inversion: parts that need table banks ----------
e('SgStep:','ld a,MISCBANK;ld [$2000],a;ld a,[vFG];ld l,a;ld h,$42;ld a,[hl];ld c,a',SETROW.replace('ld d,a','ld h,a'),
  'ld a,[vFG+68];ld l,a;ld e,[hl];ld a,MISCBANK;ld [$2000],a',
  'ld a,[vZeta];ld l,a;ld a,[vZeta+1];add a,$4b;ld h,a;ld b,[hl];add a,6;ld h,a;ld h,[hl];ld a,b;ld [$2000],a;ld l,e;ld de,vT14')
rep(12,'ld a,[hl];ld [de],a;inc e;inc h')
e('ld b,[hl];inc h;ld c,[hl];ld a,c;rla;sbc a,a;ld d,a;ld a,[vZeta+1];xor b;ld e,a;ld a,[vZeta];xor b;add a,c;ld [vZeta],a;ld a,e;adc a,d;ld [vZeta+1],a')
e('ld a,BANK(Sign);ld [$2000],a;ret')
e('SgMac:','ld a,[hl+];ld [$2000],a;ld a,[hl+];ld c,[hl];ld h,d;ld l,e;ld d,a;or a')
rep(34,'ld a,[bc];ld e,a;inc c;ld a,[de];adc a,[hl];ld [hl+],a')
e('ld a,l;sub 33;ld l,a;ld a,c;sub 34;ld c,a;inc d')
rep(33,'ld a,[bc];ld e,a;inc c;ld a,[de];adc a,[hl];ld [hl+],a')
e('ld a,BANK(Sign);ld [$2000],a;ret')
# start value m*p for d or e, so that the lowest byte of the sum becomes 0; hl = first of two entries, de = place
e('SgLow:','push de;ld b,HIGH(vDE)')
for i in range(2):
    e('ld a,[hl+];ld [$2000],a;ld d,[hl];inc l;ld c,[hl];inc l;ld a,[bc];ld e,a;ld a,[de]')
    e('push af' if i==0 else 'pop bc;add a,b')
e('ld l,a;ld a,MISCBANK;ld [$2000],a;pop de;ld h,$43;ld a,[hl];ld [de],a;inc e;inc h;ld a,[hl];ld [de],a;inc e;inc h;ld a,[hl]')
rep(29,'ld [de],a;inc e')
e('inc h;ld a,[hl];ld [de],a;inc e;inc h;ld a,[hl];ld [de],a;inc e;xor a;ld [de],a;ld a,BANK(Sign);ld [$2000],a;ret')
flush('wram.inc')

# ---------- field arithmetic in bank 16 ----------
e('SgLoadA:','ld de,vMA'); rep(32,'ld a,[hl+];ld [de],a;inc e'); e('ret')
e('SgPatchB:')
for j in range(32): e('ld a,[hl+];ld [SgMulLo+%d],a;ld [SgMulHi+%d],a'%(5*j+1,5*j+1))
e('ret')
e('SgZeroP:','ld hl,vP;xor a'); rep(32,'ld [hl+],a'); e('ld l,LOW(vP);ret')
e('SgReduce:','push de;ld hl,vP;ld bc,vP+32;ld d,HIGH(SgT38);or a')
rep(32,'ld a,[bc];ld e,a;inc c;ld a,[de];adc a,[hl];ld [hl+],a')
e('ld a,0;adc a,0;ld [vTop],a;inc d;ld hl,vP+1;ld bc,vP+32;or a')
rep(31,'ld a,[bc];ld e,a;inc c;ld a,[de];adc a,[hl];ld [hl+],a')
e('ld a,[bc];ld e,a;ld a,[de];ld b,a;ld a,[vTop];adc a,b;ld e,a;ld a,[de];ld b,a;dec d;ld a,[de];pop de;ld hl,vP')
e('add a,[hl];ld [de],a;inc e;inc l;ld a,[hl+];adc a,b;ld [de],a;inc e')
rep(30,'ld a,[hl+];adc a,0;ld [de],a;inc e')
e('sbc a,a;and 38;ld c,a;ld a,e;sub 32;ld e,a;ld a,[de];add a,c;ld [de],a;inc e;ld a,[de];adc a,0;ld [de],a;ret')
e('SgSplit:','scf'); rep(33,'ld a,[hl+];ld [bc],a;inc c;cpl;adc a,0;ld [de],a;inc e')
e('dec hl;ld a,[hl];rla;sbc a,a;ld [bc],a;dec e;ld a,[de];inc e;rla;sbc a,a;ld [de],a;ret')
def wrap(op,c):
    e('sbc a,a;and 38;ld e,a;ld a,c;sub 32;ld l,a;ld h,b')
    e('ld a,[hl];%s a,e;ld [hl+],a'%op); rep(31,'ld a,[hl];%s a,0;ld [hl+],a'%c)
    e('sbc a,a;and 38;ld e,a;ld a,c;sub 32;ld l,a;ld h,b;ld a,[hl];%s a,e;ld [hl],a;ret'%op)
e('SgFAdd:','or a'); rep(32,'ld a,[de];adc a,[hl];ld [bc],a;inc l;inc e;inc c'); wrap('add','adc')
e('SgFSub:','or a'); rep(32,'ld a,[de];sbc a,[hl];ld [bc],a;inc l;inc e;inc c'); wrap('sub','sbc')
flush('field.inc')

# ---------- SHA-512 ----------
S=0x08; TS1=0x48; TS0=0x50; TCH=0x58; TMJ=0x60; TXY=0x68; CY=0x00; WW=0x80   # offsets in page $D1
K=[]
def primes():
    n=2
    while 1:
        if all(n%q for q in range(2,int(n**.5)+1)): yield n
        n+=1
def iroot(n,k):
    lo,hi=0,1<<(n.bit_length()//k+1)
    while lo<hi:
        m=(lo+hi+1)//2
        if m**k<=n: lo=m
        else: hi=m-1
    return lo
g=primes(); pr=[next(g) for _ in range(80)]
K=[iroot(q<<192,3)&(2**64-1) for q in pr]; IV=[iroot(q<<128,2)&(2**64-1) for q in pr[:8]]
assert K[0]==0x428a2f98d728ae22 and IV[0]==0x6a09e667f3bcc908 and K[79]==0x6c44198c4a475817
PAGES={}; pagefn=[]
def page(name,f): PAGES[name]='HIGH(%s)'%name; pagefn.append((name,f))
def rotsum(src,outw,terms,special=None):
    """out[k] = xor of table[page][src[(k+j)%8]], bytes numbered from the lowest; terms (j,page offset), pages next to each other"""
    regs={}; seq=[]
    for k in range(8):
        t=special if (k==7 and special) else terms
        seq.append([((k+j)%8,pg) for j,pg in t])
    # direction alternates, so that h moves by one page
    order=[]; up=True
    for s in seq:
        s=sorted(s,key=lambda q:q[1],reverse=not up); up=not up; order.append(s)
    flat=[(k,i,b) for k,s in enumerate(order) for i,(b,_) in enumerate(s)]
    def nextuse(b,pos):
        for q in range(pos,len(flat)):
            if flat[q][2]==b: return q
        return 999
    h=None; pos=0
    for k,s in enumerate(order):
        # loads needed (all but the first term, which may go straight to l)
        need=[b for b,_ in s]
        for i,b in enumerate(need[1:]):
            if b in regs.values(): continue
            keep=set(need[1:])
            free=[r for r in 'bcde' if r not in regs]
            if free: r=free[0]
            else:
                c=[r for r in 'bcde' if regs[r] not in keep]
                r=max(c,key=lambda r:nextuse(regs[r],pos+len(s) if regs[r]!=need[0] else pos))
            e('ld a,[wS+%d];ld %s,a'%(src+7-b,r)); regs[r]=b
        for i,(b,pg) in enumerate(s):
            inv={v:r for r,v in regs.items()}
            if b in inv: e('ld l,'+inv[b])
            else:
                assert i==0; e('ld a,[wS+%d];ld l,a'%(src+7-b))
            if h is None: e('ld h,HIGH(%s)+%d'%(terms.tab,pg))
            elif pg!=h: e(*( ['inc h']*(pg-h) if pg>h else ['dec h']*(h-pg)))
            h=pg
            e('ld a,[hl]' if i==0 else 'xor [hl]')
            pos+=1
        e('ld [wS+%d],a'%(outw+7-k))
class T(list): pass
def terms(tab,l):
    t=T(l); t.tab=tab; return t
BS1=terms('SgTabS1',[(1,0),(2,1),(3,2),(5,3),(6,4)])
FS1=[lambda v:v>>6,lambda v:(v<<2)^(v>>2),lambda v:v<<6,lambda v:v>>1,lambda v:v<<7]
BS0=terms('SgTabS0',[(3,0),(4,1),(5,2)])
FS0=[lambda v:v>>4,lambda v:(v<<4)^(v>>2)^(v>>7),lambda v:(v<<6)^(v<<1)]
SS0=terms('SgTabG0',[(0,0),(1,1)]); SS0x=[(0,0),(1,2)]
FG0=[lambda v:(v>>1)^(v>>7),lambda v:(v<<7)^v^(v<<1),lambda v:(v<<7)^v]
SS1=terms('SgTabG1',[(0,0),(1,1),(2,2),(3,3),(7,4)]); SS1x=[(0,0),(2,2),(3,3),(7,4)]
FG1=[lambda v:(v<<3)^(v>>6),lambda v:v<<2,lambda v:v>>3,lambda v:v<<5,lambda v:v>>5]
def tabs(name,fs):
    e(name+':')
    for f in fs:
        for i in range(0,256,16): e('db '+','.join(str(f(v)&255) for v in range(i,i+16)))
R=['e','d','c','b']
def addlo(first):  # hl at the lowest byte
    for i,r in enumerate(R): e('ld a,[hl-];%s a,%s;ld %s,a'%('add' if i==0 else 'adc',r,r))
def addhi():
    for r in R: e('ld a,[hl-];adc a,%s;ld %s,a'%(r,r))
def ldw(o):
    e('ld l,LOW(wS)+%d'%o)
    for r in R: e('ld %s,[hl];dec l'%r)
def stw(o):
    e('ld l,LOW(wS)+%d'%o)
    for r in R[:-1]: e('ld [hl],%s;dec l'%r)
    e('ld [hl],b')
def rnd(i):
    s=[S+8*((j-i)%8) for j in range(8)]; a,b,c,d,ee,f,g,h=s
    rotsum(ee,TS1,BS1); rotsum(a,TS0,BS0)
    # Ch = ((f^g)&e)^g
    e('ld h,HIGH(wS);ld d,h;ld b,h;ld e,LOW(wS)+%d;ld c,LOW(wS)+%d;ld l,LOW(wS)+%d'%(f+7,TCH+7,g+7))
    for k in range(7,-1,-1):
        e('ld a,[de];dec e;xor [hl];ld l,LOW(wS)+%d;and [hl];ld l,LOW(wS)+%d;xor [hl];ld [bc],a;dec c;dec l'%(ee+k,g+k))
    # Maj = ((a^b)&(b^c))^b, the last a^b is kept in TXY
    e('ld e,LOW(wS)+%d'%(a+7))
    for k in range(7,-1,-1):
        e('ld l,LOW(wS)+%d;ld a,[de];dec e;xor [hl];ld c,a;ld l,LOW(wS)+%d;and [hl];ld [hl],c;ld l,LOW(wS)+%d;xor [hl];ld l,LOW(wS)+%d;ld [hl],a'%(b+k,TXY+k,b+k,TMJ+k))
    def ptrK(o): e('ld a,[wKH];ld h,a;ld l,%d'%o)
    def ptrW(o): e('ld h,HIGH(wS);ld a,[wWO];add a,%d;ld l,a'%o)
    ldw(h+7)
    for o in (TS1,TCH): e('ld l,LOW(wS)+%d'%(o+7)); addlo(1); e('push af')
    ptrK(8*i+7); addlo(1); e('push af'); ptrW(8*i+7); addlo(1); e('push af')
    e('ld l,LOW(wS)+%d'%(d+7))
    for n,r in enumerate(R): e('ld a,[hl];%s a,%s;ld [hl-],a'%('add' if n==0 else 'adc',r))
    e('sbc a,a;ld l,LOW(wS)+%d;ld [hl],a'%CY)
    for n,o in enumerate((TS0,TMJ)):
        e('ld l,LOW(wS)+%d'%(o+7)); addlo(1); e('sbc a,a;ld l,LOW(wS)+%d;ld [hl],a'%(CY+1+n))
    # the low half of h is still read as h[4..7] only, so the new word can go there
    stw(h+7)
    ldw(h+3)
    ptrW(8*i+3); e('pop af'); addhi(); ptrK(8*i+3); e('pop af'); addhi(); e('ld h,HIGH(wS)')
    for o in (TCH,TS1): e('ld l,LOW(wS)+%d;pop af'%(o+3)); addhi()
    e('ld l,LOW(wS)+%d;ld a,[hl];rla;ld l,LOW(wS)+%d'%(CY,d+3))
    for n,r in enumerate(R): e('ld a,[hl];adc a,%s;ld [hl-],a'%r)
    for n,o in enumerate((TS0,TMJ)):
        e('ld l,LOW(wS)+%d;ld a,[hl];rla;ld l,LOW(wS)+%d'%(CY+1+n,o+3)); addhi()
    stw(h+3)
e('SgRounds8:')
for i in range(8): rnd(i)
e('ret'); flush('sha.inc')
e('SECTION "sha tables", ROMX, BANK[SHABANK], ALIGN[8]')
tabs('SgTabS1',FS1); tabs('SgTabS0',FS0)
e('SgShaK:')
for q in range(10):
    for i in range(8): e('db '+','.join('$%02x'%b for b in K[8*q+i].to_bytes(8,'big')))
    if q<9: e('ds 192,0')
flush('shak.inc')
e('SgSched16:')
for t in range(16):
    w=lambda j:WW+8*((t+j)%16)
    rotsum(w(1),TS0,SS0,SS0x); rotsum(w(14),TS1,SS1,SS1x)
    e('ld h,HIGH(wS)'); ldw(w(0)+7)
    ops=(TS0,w(9),TS1)
    for o in ops: e('ld l,LOW(wS)+%d'%(o+7)); addlo(1); e('push af')
    stw(w(0)+7); ldw(w(0)+3)
    for o in reversed(ops): e('ld l,LOW(wS)+%d;pop af'%(o+3)); addhi()
    stw(w(0)+3)
e('ret')
e('SECTION "sha schedule tables", ROMX, BANK[SHABANK+1], ALIGN[8]')
tabs('SgTabG0',FG0); tabs('SgTabG1',FG1)
flush('shasched.inc')
e('SgShaIV:')
for v in IV: e('db '+','.join('$%02x'%b for b in v.to_bytes(8,'big')))
R_=2**256
for n,v in (('SgConstL',L),('SgConstR2',R_*R_%L),('SgConstR3',R_**3%L),('SgConstC',sum(512<<(10*w) for w in range(26)))):
    e(n+':'); e('db '+','.join('$%02x'%b for b in v.to_bytes(33,'little')))
flush('const.inc')
