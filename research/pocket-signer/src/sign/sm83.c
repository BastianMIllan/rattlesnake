// Small own SM83 core for the tests of the signer (independent of the emulator in src/tools). Counts machine cycles.
// MBC5 ROM banks, CGB WRAM banks. No interrupts, no video.
#include <stdint.h>
#include <string.h>
#include <stdlib.h>
typedef uint8_t u8; typedef uint16_t u16; typedef uint64_t u64;
typedef struct { u8 *rom; long n; u8 wram[8][4096]; u8 hi[256]; u8 sram[8192]; int bank, sv; u64 cyc; u64 ticks; u8 r[8]; u8 f; u16 sp, pc; int err; u16 tick; u16 minsp; u64*prof; u64 path; } M;
static u8 rd(M*m,u16 a){
  if(a<0x4000) return m->rom[a];
  if(a<0x8000){ long o=(long)m->bank*0x4000+(a-0x4000); return o<m->n?m->rom[o]:0xff; }
  if(a>=0xA000&&a<0xC000) return m->sram[a-0xA000];
  if(a>=0xC000&&a<0xD000) return m->wram[0][a-0xC000];
  if(a>=0xD000&&a<0xE000) return m->wram[m->sv?m->sv:1][a-0xD000];
  if(a==0xFF70) return m->sv|0xF8;
  if(a>=0xFF00) return m->hi[a&255];
  m->err=1; return 0xff; }
static void wr(M*m,u16 a,u8 v){
  if(a>=0x2000&&a<0x3000){ m->bank=(m->bank&256)|v; return; }
  if(a>=0x3000&&a<0x4000){ m->bank=(m->bank&255)|((v&1)<<8); return; }
  if(a<0x8000){ m->err=2; return; }
  if(a>=0xA000&&a<0xC000){ m->sram[a-0xA000]=v; return; }
  if(a>=0xC000&&a<0xD000){ m->wram[0][a-0xC000]=v; return; }
  if(a>=0xD000&&a<0xE000){ m->wram[m->sv?m->sv:1][a-0xD000]=v; return; }
  if(a==0xFF70){ m->sv=v&7; return; }
  if(a>=0xFF00){ m->hi[a&255]=v; return; }
  m->err=3; }
#define B r[0]
#define C r[1]
#define D r[2]
#define E r[3]
#define H r[4]
#define Lr r[5]
#define A r[7]
#define FZ 128
#define FN 64
#define FH 32
#define FC 16
static u16 g2(M*m,int i){ return m->r[2*i]<<8|m->r[2*i+1]; }
static void s2(M*m,int i,u16 v){ m->r[2*i]=v>>8; m->r[2*i+1]=v; }
static u8 gr(M*m,int i){ if(i==6){ m->cyc++; return rd(m,g2(m,2)); } return m->r[i]; }
static void sr(M*m,int i,u8 v){ if(i==6){ m->cyc++; wr(m,g2(m,2),v); } else m->r[i]=v; }
static void alu(M*m,int op,u8 v){ int a=m->A,c=(m->f>>4)&1,t; switch(op){
  case 0:c=0; case 1:t=a+v+c; m->f=((t&255)?0:FZ)|(((a&15)+(v&15)+c>15)?FH:0)|(t>255?FC:0); m->A=t; break;
  case 2:case 7:c=0; case 3:t=a-v-c; m->f=((t&255)?0:FZ)|FN|(((a&15)-(v&15)-c<0)?FH:0)|(t<0?FC:0); if(op!=7)m->A=t; break;
  case 4:m->A&=v; m->f=(m->A?0:FZ)|FH; break; case 5:m->A^=v; m->f=m->A?0:FZ; break; case 6:m->A|=v; m->f=m->A?0:FZ; break; } }
static u8 rot(M*m,int op,u8 v){ int c=(m->f>>4)&1,o; u8 t; switch(op){
  case 0:o=v>>7;t=v<<1|o;break; case 1:o=v&1;t=v>>1|o<<7;break; case 2:o=v>>7;t=v<<1|c;break; case 3:o=v&1;t=v>>1|c<<7;break;
  case 4:o=v>>7;t=v<<1;break; case 5:o=v&1;t=(v>>1)|(v&128);break; case 6:o=0;t=v<<4|v>>4;break; default:o=v&1;t=v>>1; }
  m->f=(t?0:FZ)|(o?FC:0); return t; }
static u8 im(M*m){ m->cyc++; return rd(m,m->pc++); }
static u16 im2(M*m){ u8 l=im(m); return l|im(m)<<8; }
static void push(M*m,u16 v){ wr(m,--m->sp,v>>8); wr(m,--m->sp,v); if(m->sp<m->minsp)m->minsp=m->sp; }
static u16 pop(M*m){ u8 l=rd(m,m->sp++); return l|rd(m,m->sp++)<<8; }
static int cc(M*m,int i){ int z=m->f>>7,c=(m->f>>4)&1; return i==0?!z:i==1?z:i==2?!c:c; }
static void step(M*m){
  u16 pc0=m->pc; int bk=m->bank; u64 c0=m->cyc; m->path=(m->path^pc0)*0x9E3779B97F4A7C15ull; m->path^=m->path>>29;
  u8 o=rd(m,m->pc++); m->cyc++; int x=o>>6,y=(o>>3)&7,z=o&7;
  if(x==1){ if(o==0x76){m->err=4;return;} sr(m,y,gr(m,z)); }
  else if(x==2) alu(m,y,gr(m,z));
  else if(x==0) switch(z){
    case 0: if(y==0)break; if(y==1){u16 a=im2(m);wr(m,a,m->sp);wr(m,a+1,m->sp>>8);m->cyc+=2;break;} if(y==2){m->err=5;break;}
      { int8_t d=im(m); if(y==3||cc(m,y-4)){m->pc+=d;m->cyc++;} } break;
    case 1: if(o&8){ u16 h=g2(m,2),v=(y>>1)==3?m->sp:g2(m,y>>1); int t=h+v; m->f=(m->f&FZ)|(((h&4095)+(v&4095)>4095)?FH:0)|(t>65535?FC:0); s2(m,2,t); m->cyc++; }
      else { u16 v=im2(m); if((y>>1)==3)m->sp=v; else s2(m,y>>1,v);} break;
    case 2: { int q=y>>1; u16 a=q==0?g2(m,0):q==1?g2(m,1):g2(m,2); if(o&8)m->A=rd(m,a); else wr(m,a,m->A); if(q==2)s2(m,2,a+1); if(q==3)s2(m,2,a-1); m->cyc++; } break;
    case 3: { int q=y>>1; int s=(o&8)?-1:1; if(q==3)m->sp+=s; else s2(m,q,g2(m,q)+s); m->cyc++; } break;
    case 4: { u8 v=gr(m,y)+1; m->f=(m->f&FC)|(v?0:FZ)|((v&15)?0:FH); sr(m,y,v);} break;
    case 5: { u8 v=gr(m,y)-1; m->f=(m->f&FC)|(v?0:FZ)|FN|((v&15)==15?FH:0); sr(m,y,v);} break;
    case 6: { u8 v=im(m); sr(m,y,v);} break;
    case 7: if(y<4){ m->A=rot(m,y,m->A); m->f&=FC; }
      else if(y==4){ int a=m->A,c=m->f&FC; if(m->f&FN){ if(c)a-=0x60; if(m->f&FH)a-=6; } else { if(c||a>0x99){a+=0x60;c=FC;} if((m->f&FH)||(m->A&15)>9)a+=6; } m->A=a; m->f=(m->A?0:FZ)|(m->f&FN)|c; }
      else if(y==5){ m->A=~m->A; m->f|=FN|FH; } else if(y==6) m->f=(m->f&FZ)|FC; else m->f=(m->f&FZ)|((m->f&FC)^FC); break; }
  else switch(z){
    case 0: if(y<4){ m->cyc++; if(cc(m,y)){m->pc=pop(m);m->cyc+=3;} } else if(y==4){u8 a=im(m);wr(m,0xff00|a,m->A);m->cyc++;} else if(y==6){u8 a=im(m);m->A=rd(m,0xff00|a);m->cyc++;}
      else { int8_t d=im(m); int s=m->sp; m->f=(((s&15)+(d&15)>15)?FH:0)|(((s&255)+(d&255)>255)?FC:0); if(y==5){m->sp=s+d;m->cyc+=2;} else {s2(m,2,s+d);m->cyc++;} } break;
    case 1: if(o&8){ if(y==1||y==3){m->pc=pop(m);m->cyc+=3;} else if(y==5)m->pc=g2(m,2); else {m->sp=g2(m,2);m->cyc++;} }
      else { u16 v=pop(m); m->cyc+=2; if((y>>1)==3){m->A=v>>8;m->f=v&0xf0;} else s2(m,y>>1,v);} break;
    case 2: if(y<4){ u16 a=im2(m); if(cc(m,y)){m->pc=a;m->cyc++;} } else if(y==4){wr(m,0xff00|m->C,m->A);m->cyc++;} else if(y==6){m->A=rd(m,0xff00|m->C);m->cyc++;}
      else { u16 a=im2(m); if(y==5)wr(m,a,m->A); else m->A=rd(m,a); m->cyc++; } break;
    case 3: if(y==0){m->pc=im2(m);m->cyc++;} else if(y==1){ u8 b=im(m); int bx=b>>6,by=(b>>3)&7,bz=b&7; u8 v=gr(m,bz);
        if(bx==0)sr(m,bz,rot(m,by,v)); else if(bx==1)m->f=(m->f&FC)|FH|((v>>by&1)?0:FZ); else if(bx==2)sr(m,bz,v&~(1<<by)); else sr(m,bz,v|1<<by); }
      else if(y==6||y==7){} else m->err=5; break;
    case 4: if(y<4){ u16 a=im2(m); if(cc(m,y)){push(m,m->pc);m->pc=a;m->cyc+=3;} } else m->err=5; break;
    case 5: if(o&8){ if(y==1){u16 a=im2(m);push(m,m->pc);m->pc=a;m->cyc+=3;} else m->err=5; } else { push(m,(y>>1)==3?(m->A<<8|m->f):g2(m,y>>1)); m->cyc+=3; } break;
    case 6: alu(m,y,im(m)); break;
    case 7: push(m,m->pc); m->pc=y*8; m->cyc+=3; break; }
  if(m->prof){ long k= pc0<0x4000?pc0 : pc0<0x8000? (long)bk*0x4000+pc0-0x4000 : m->n+pc0; m->prof[k]+=m->cyc-c0; }
}
M* sm_new(const u8*rom,long n){ M*m=calloc(1,sizeof(M)); m->rom=malloc(n); memcpy(m->rom,rom,n); m->n=n; return m; }
void sm_reset(M*m,int seed){ u8*q=(u8*)m->wram; unsigned s=seed; for(unsigned i=0;i<sizeof m->wram;i++){ s=s*1103515245u+12345; q[i]=s>>16; } memset(m->hi,0,256); m->cyc=0; m->err=0; m->sv=1; }
void sm_poke(M*m,int wb,int addr,const u8*d,int n){ for(int i=0;i<n;i++){ int a=addr+i; if(a<0xD000)m->wram[0][a-0xC000]=d[i]; else m->wram[wb][a-0xD000]=d[i]; } }
void sm_peek(M*m,int wb,int addr,u8*d,int n){ for(int i=0;i<n;i++){ int a=addr+i; d[i]=a<0xD000?m->wram[0][a-0xC000]:m->wram[wb][a-0xD000]; } }
// regs: B C D E H L - A
long sm_call(M*m,int bank,int addr,u8*regs,long max){ m->bank=bank; if(regs)memcpy(m->r,regs,8); m->sp=0xFFFE; m->minsp=0xFFFE; push(m,0x0008); m->pc=addr; m->cyc=0; m->path=0; m->ticks=0;
  while(m->pc!=0x0008){ if(m->pc==m->tick)m->ticks++; step(m); if(m->err)return -m->err*100000L-m->pc; if((long)m->cyc>max)return -99; } if(regs)memcpy(regs,m->r,8); return m->cyc; }
int sm_sv(M*m){return m->sv;} int sm_bank(M*m){return m->bank;} long sm_ticks(M*m){return m->ticks;} void sm_settick(M*m,int a){m->tick=a;} int sm_minsp(M*m){return m->minsp;}
void sm_prof(M*m,u64*p){m->prof=p;}
void sm_setsv(M*m,int v){m->sv=v;}
u64 sm_path(M*m){return m->path;}
