"""all 500 instructions: text from the opcode number (x/y/z table) -> asm.py -> the same bytes"""
import subprocess,sys,random
r=['b','c','d','e','h','l','[hl]','a']; rp=['bc','de','hl','sp']; rp2=['bc','de','hl','af']; cc=['nz','z','nc','c']
alu=['add a,','adc a,','sub a,','sbc a,','and a,','xor a,','or a,','cp a,']; rot=['rlc','rrc','rl','rr','sla','sra','swap','srl']
def txt(op):
    x,y,z=op>>6,op>>3&7,op&7;p,q=y>>1,y&1
    if x==1: return ('halt',()) if op==0x76 else (f'ld {r[y]}, {r[z]}',())
    if x==2: return f'{alu[y]} {r[z]}',()
    if x==0:
        if z==0: return [('nop',()),('ld [$W], sp','w'),('stop',(0,)),('jr J','j')][y] if y<4 else (f'jr {cc[y-4]}, J','j')
        if z==1: return (f'add hl, {rp[p]}',()) if q else (f'ld {rp[p]}, $W','w')
        if z==2: m=['[bc]','[de]','[hl+]','[hl-]'][p]; return (f'ld a, {m}' if q else f'ld {m}, a',())
        if z==3: return f'{"dec" if q else "inc"} {rp[p]}',()
        if z==4: return f'inc {r[y]}',()
        if z==5: return f'dec {r[y]}',()
        if z==6: return f'ld {r[y]}, $B','b'
        return ['rlca','rrca','rla','rra','daa','cpl','scf','ccf'][y],()
    if z==0: return (f'ret {cc[y]}',()) if y<4 else [('ldh [$FFB], a','b'),('add sp, S','s'),('ldh a, [$FFB]','b'),('ld hl, sp + S','s')][y-4]
    if z==1: return (f'pop {rp2[p]}',()) if not q else (['ret','reti','jp hl','ld sp, hl'][p],())
    if z==2: return (f'jp {cc[y]}, $W','w') if y<4 else [('ldh [c], a',()),('ld [$W], a','w'),('ldh a, [c]',()),('ld a, [$W]','w')][y-4]
    if z==3: return {0:('jp $W','w'),6:('di',()),7:('ei',())}.get(y)
    if z==4: return (f'call {cc[y]}, $W','w') if y<4 else None
    if z==5: return (f'push {rp2[p]}',()) if not q else (('call $W','w') if p==0 else None)
    if z==6: return f'{alu[y]} $B','b'
    return f'rst ${y*8:02X}',()
src=['SECTION "t", ROMX[$4000], BANK[1]'];want=b'';n=0; rnd=random.Random(5)
for rep in range(20):
  for op in range(256):
    t=txt(op)
    if t is None: continue
    s,k=t; b=bytes([op]); n+=1
    if k=='w': v=rnd.randrange(65536); s=s.replace('$W',f'${v:04X}'); b+=v.to_bytes(2,'little')
    elif k=='b': v=rnd.randrange(256); s=s.replace('$FFB',f'$FF{v:02X}').replace('$B',f'${v:02x}'); b+=bytes([v])
    elif k in('s','j'):
        v=rnd.randrange(-128,128); s=s.replace('S',str(v)) if k=='s' else s.replace('J',f'@ + {v+2}'); b+=bytes([v&255])
    elif k: b+=bytes(k)
    if len(want)+len(b)>15000: break
    src.append(' '+s); want+=b
src.append('SECTION "u", ROMX[$4000], BANK[2]'); w2=b''
for op in range(256):
    x,y,z=op>>6,op>>3&7,op&7; src.append(' '+(f'{rot[y]} {r[z]}' if x==0 else f'{["","bit","res","set"][x]} {y}, {r[z]}')); w2+=bytes([0xCB,op]); n+=1
open('/tmp/at.asm','w').write('\n'.join(src)+'\n')
subprocess.run([sys.executable,'../asm.py','/tmp/at.asm','-o','/tmp/at.gbc'],check=True,stderr=subprocess.DEVNULL)
d=open('/tmp/at.gbc','rb').read(); ok=d[0x4000:0x4000+len(want)]==want and d[0x8000:0x8000+512]==w2
print('assembler:',n,'instructions,','all bytes right' if ok else 'WRONG'); sys.exit(not ok)
