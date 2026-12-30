"""does cputest.py notice wrong cores? 12 single changes in gb.c, each must compile and must be found"""
import subprocess,sys,os
os.chdir(os.path.dirname(os.path.abspath(__file__))); src=open('../gb.c').read(); found=0
L=[('A > 0x99))','A > 0x9A))'),('(v & 15) == 15 ? fH','(v & 15) == 14 ? fH'),('(HL ^ v ^ r) & 0x1000','(HL ^ v ^ r) & 0x800'),('(SP & 255) + e) > 255','(SP & 255) + e) > 256'),
('pop() & 0xFFF0','pop()'),('case 0xE8: t = imm(); tick(); tick();','case 0xE8: t = imm(); tick();'),('case 1: F = (F & fC) | fH','case 1: F = fH'),('A = rot(1, A); F &= fC;','A = rot(1, A);'),
('wr(w, SP & 255); wr(w + 1, SP >> 8)','wr(w + 1, SP >> 8); wr(w, SP & 255)'),('F = (F & fZ) | (~F & fC)','F = (~F & fC)'),('r = (v & 128) | v >> 1','r = v >> 1'),
('wr(--SP, v >> 8); wr(--SP, v & 255);','wr(--SP, v & 255); wr(--SP, v >> 8);')]
for a,b in L:
    assert src.count(a)==1,(src.count(a),a)
    open('/tmp/mut.c','w').write(src.replace(a,b)); subprocess.run(['gcc','-O1','-DFLAT','-w','-o','/tmp/mut','/tmp/mut.c'],check=True)
    r=subprocess.run([sys.executable,'cputest.py','/tmp/mut','4'],capture_output=True,text=True); ok=r.returncode==1 and 'TOTAL' in r.stdout; found+=ok
    if not ok: print('NOT FOUND',b,r.stderr[-300:])
print('wrong cores found: %d of %d'%(found,len(L)))
