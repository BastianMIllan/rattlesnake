# png.py IN.ppm OUT.png : 320x200 to 640x480 (nearest neighbour), or a contact sheet: png.py -s OUT.png IN.ppm...
import sys,zlib,struct
def rd(f):
    b=open(f,'rb').read(); h=b.index(b'255\n')+4; return b[h:]
def wr(f,w,h,rows):
    c=lambda t,d: struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d))
    open(f,'wb').write(b'\x89PNG\r\n\x1a\n'+c(b'IHDR',struct.pack('>IIBBBBB',w,h,8,2,0,0,0))+c(b'IDAT',zlib.compress(b''.join(b'\0'+r for r in rows),9))+c(b'IEND',b''))
def row(p,y,k): r=p[y*960:y*960+960]; return b''.join(r[i:i+3]*k for i in range(0,960,3))
if sys.argv[1]=='-s':
    fs=[rd(f) for f in sys.argv[3:]]; n=4; rows=[]
    while len(fs)%n: fs.append(bytes(192000))
    for i in range(0,len(fs),n): rows+=[b''.join(p[y*960:y*960+960] for p in fs[i:i+n]) for y in range(200)]
    wr(sys.argv[2],320*n,len(rows),rows)
else:
    p=rd(sys.argv[1]); wr(sys.argv[2],640,480,[row(p,y*200//480,2) for y in range(480)])
