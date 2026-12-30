"""machine tests with values from the documentation, and random pictures against a second renderer in Python"""
import subprocess,re,random,zlib,struct,os,sys
os.chdir(os.path.dirname(os.path.abspath(__file__)))
subprocess.run([sys.executable,'../asm.py','mach.asm','-o','/tmp/mach.gbc','-s','/tmp/mach.sym'],check=True,stderr=subprocess.DEVNULL)
bad=0;n=0
def call(l,*o):
    r=subprocess.run(['../gb','/tmp/mach.gbc','--call',l,'--limit','3000000',*o],capture_output=True,text=True); t=r.stdout
    m=re.search(r'(\d+) machine',t)
    if not m: print(l,r.stderr); return None
    g={k:int(v,16) for k,v in re.findall(r'\b(A|BC|DE|HL)=([0-9A-F]+)',t)}; g['cyc']=int(m.group(1)); g['mem']=re.sub(r'\s','',t.split('wList:')[1].split('watch')[0]) if 'wList:' in t else ''; return g
def want(name,got,exp):
    global bad,n; n+=1; ok=exp(got) if callable(exp) else got==exp
    if not ok: bad+=1
    print('%-44s %s %s'%(name,got,'ok' if ok else 'WRONG, want '+str(exp)))
near=lambda v,d=1:(lambda g:abs(g-v)<=d)
g=call('EiDelay'); want('EI acts after the next instruction (B,C)',g['BC'],0x0201)
want('EI DI: no interrupt',call('EiDi')['A'],0)
want('priority of the five interrupts',call('Prio','--peek','wList:5:-')['mem'],'0102030405')
want('HALT bug: next byte read twice',call('HaltBug')['A'],2)
want('HALT with IME: one interrupt, goes on',call('HaltIme')['A'],1)
for i,(t) in enumerate((256,4,16,64)): want('timer rate TAC=%d, 4 ticks of %d cycles (/10)'%(4+i,t),call('Rate%d'%i)['DE'],near(4*t/10+1,1.5))
want('DIV 10 steps of 64 cycles (/10)',call('DivRate')['DE'],near(64))
g=call('TmaReload'); want('TMA $80 at 4 cycles: 4 overflows in 2048',g['cyc'],near(2048+30,40))
for s,k in ((['--single'],1),([],2)):
    w='double' if k==2 else 'normal'
    want('frame, %s speed: 17556*%d cycles (/10)'%(w,k),call('FrameLen','--lcd',*s)['DE'],near(1755.6*k,2))
    want('100 lines, %s speed: 11400*%d (/10)'%(w,k),call('LineLen','--lcd',*s)['DE'],near(1140*k,2))
want('modes of two lines',call('Modes','--lcd','--peek','wList:6:-')['mem'],'020300020300')
want('STAT interrupt at LYC=50',call('StatLyc','--lcd')['BC']>>8,50)
want('VBlank interrupt at line',call('VblIrq','--lcd')['A'],144)
g=call('Gdma','--peek','wList:256:/tmp/g1','--peek','0/8100:256:/tmp/g2'); want('GDMA 256 bytes, $FF55 after',(g['A'],open('/tmp/g1','rb').read()==open('/tmp/g2','rb').read()),(255,True))
g=call('Hdma','--lcd','--peek','wList:64:/tmp/g1','--peek','0/8200:64:/tmp/g2'); want('HDMA 4 blocks in 4 HBlanks: line',(g['A'],open('/tmp/g1','rb').read()==open('/tmp/g2','rb').read()),(23,True))
g=call('Speed','--single'); want('KEY1 before/after the switch',(g['BC']>>8,g['A']),(0x7E,0xFE))
g=call('SerTime'); want('serial byte 1024 cycles (/10), nothing connected = $FF',(g['DE'],g['A']),lambda x:abs(x[0]-103)<=2 and x[1]==255)
open('/tmp/si','wb').write(b'\x11\x22\x33')
g=call('SerSlave','--serial-in','/tmp/si','--serial-out','/tmp/so','--peek','wList:3:-'); want('serial with the clock of the other side',(g['mem'],open('/tmp/so','rb').read().hex()),('112233','a0a1a2'))
g=call('JoyIrq','--keys','3:LEFT:9,3:START:9,3:A:9'); want('joypad interrupt, both halves (P1 values)',g['BC'],0xEDD6)
g=call('MbcBig'); want('MBC5 bank 300, bank 5, SVBK 0=1, echo RAM',(g['BC'],g['DE']),((300&255)<<8|5,0x7766))
# ---------- pictures
def model(v0,v1,oam,bp,op,scy,scx,wy,wx,lcdc):
    V=(v0,v1); rgb=lambda p,i:(p[2*i]|p[2*i+1]<<8)&0x7FFF; img=[]; wl=0
    def px(bank,ad,x,y): lo,hi=V[bank][ad+2*y],V[bank][ad+2*y+1]; return (lo>>(7-x)&1)+2*(hi>>(7-x)&1)
    for y in range(144):
        spr=[i for i in range(40) if oam[4*i]-16<=y<oam[4*i]-16+(16 if lcdc&4 else 8)][:10] if lcdc&2 else []; row=[]; w_here=lcdc&32 and y>=wy and wx<=166; 
        for x in range(160):
            if w_here and x>=wx-7: tx,ty,mp=x-(wx-7),wl,0x1C00 if lcdc&64 else 0x1800
            else: tx,ty,mp=(x+scx)%256,(y+scy)%256,0x1C00 if lcdc&8 else 0x1800
            c=mp+ty//8*32+tx//8; t,a=v0[c],v1[c]; ad=16*t if lcdc&16 else 16*(t+256 if t<128 else t)
            b=px(a>>3&1,ad,7-tx%8 if a&32 else tx%8,7-ty%8 if a&64 else ty%8); col=rgb(bp,4*(a&7)+b)
            for i in spr:
                sy,sx,t,sa=oam[4*i:4*i+4]
                if not sx-8<=x<sx: continue
                h=16 if lcdc&4 else 8; yy=y-sy+16; yy=h-1-yy if sa&64 else yy; xx=x-sx+8; xx=7-xx if sa&32 else xx
                if h==16: t=(t&254)+(yy>7)
                s=px(sa>>3&1,16*t,xx,yy%8)
                if s:
                    if not(lcdc&1 and b and (sa&128 or a&128)): col=rgb(op,4*(sa&7)+s)
                    break
            row.append(col)
        if w_here: wl+=1
        img.append(row)
    return img
def readpng(f):
    d=open(f,'rb').read(); p=8; z=b''
    while p<len(d):
        l,t=struct.unpack('>I4s',d[p:p+8]); b=d[p+8:p+8+l]; assert zlib.crc32(t+b)==struct.unpack('>I',d[p+8+l:p+12+l])[0]; p+=12+l
        if t==b'IDAT': z+=b
    r=zlib.decompress(z); return [[(r[y*481+1+3*x]>>3)|(r[y*481+2+3*x]>>3)<<5|(r[y*481+3+3*x]>>3)<<10 for x in range(160)] for y in range(144)]
rom=bytearray(open('/tmp/mach.gbc','rb').read()); rnd=random.Random(7); N=int(sys.argv[1]) if len(sys.argv)>1 else 40; pb=0; wins=0
for k in range(N):
    v0,v1,bp,op=(bytes(rnd.randrange(256) for _ in range(z)) for z in (8192,8192,64,64))
    if k%2: v0=bytes(b if rnd.random()<.5 else 0 for b in v0)
    oam=bytes(v for i in range(40) for v in (rnd.randrange(0,165) if k%3 else rnd.randrange(60,90),rnd.randrange(0,172),rnd.randrange(256),rnd.randrange(256)))
    reg=[rnd.randrange(256),rnd.randrange(256),rnd.choice((0,rnd.randrange(150))),rnd.randrange(0,170),0x80|rnd.randrange(128)]; wins+=bool(reg[4]&32)
    rom[0x3000:0x3000+293]=oam+bp+op+bytes(reg); rom[0x4000:0x6000]=v0; rom[0x8000:0xA000]=v1
    open('/tmp/sc.gbc','wb').write(rom); subprocess.run(['../gb','/tmp/sc.gbc','--frames','16','--png','15:/tmp/sc.png','--quiet'],check=True)
    a,b=readpng('/tmp/sc.png'),model(v0,v1,oam,bp,op,*reg); d=sum(p!=q for r,s in zip(a,b) for p,q in zip(r,s))
    if d: pb+=1; print('picture',k,d,'pixels differ',[hex(x) for x in reg]) 
print('random pictures: %d (%d with window), %d pixels each, %d different'%(N,wins,160*144,pb))
print('machine tests: %d, wrong: %d'%(n,bad)); sys.exit(bool(bad or pb))
