import re,sys
rom=open(sys.argv[2],'rb').read(); pc=None; n=0; bad=0; acc=False
exp=b''
for l in open(sys.argv[1]):
    m=re.search(r';=([0-9A-F ]*)$',l.rstrip('\n'))
    if m:
        exp+=bytes.fromhex(m.group(1)); n+=1
got=rom[0x150:0x150+len(exp)]
for i,(a,b) in enumerate(zip(exp,got)):
    if a!=b: print('first difference at %04X want %s got %s'%(0x150+i,exp[max(0,i-4):i+8].hex(' '),got[max(0,i-4):i+8].hex(' '))); bad=1; break
print(n,'lines',len(exp),'bytes','BAD' if bad else 'ok')
logo=rom[0x104:0x134]; rows=['']*8
for h in range(2):
    for c in range(12):
        a,b=logo[h*24+c*2],logo[h*24+c*2+1]
        for r,v in enumerate((a>>4,a&15,b>>4,b&15)): rows[h*4+r]+=format(v,'04b').replace('0',' ').replace('1','#')
print('\n'.join(rows))
print('header sum',hex(rom[0x14d]),'far',rom[5*0x4000:5*0x4000+4].hex(' '))
