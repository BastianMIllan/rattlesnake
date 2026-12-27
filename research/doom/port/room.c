#include "abi.h"
/* Our own small test game: walk with the arrow keys (0xad up, 0xaf down, 0xac left, 0xae right). */
#define W 320
#define H 200
__attribute__((section(".header"),used)) struct header head={0x31475352}; static u8 pal[768]; static struct sound snd[64]; static u8 held[256]; u8 screen[W*H]; static u8 tex[64*64]; static i32 sine[1024+256]; static u32 frame=0; static i32 px=3*65536+30000,py=3*65536+30000; static u32 ang=100;
static int made; static const char map[]="1111111111111111100000000000000110100010001000111000000000000001100000000000000110000000000000011010001000100011100000000000000110000000000000011000011101100001101000100010001110000000000000011000000000000001100000000000000110100010001000111111111111111111";
static void shade_near(int x,int y0,int y1,int t,int u){for(int y=y0;y<y1;y++)screen[y*W+x]=tex[((((y-y0)*64/(y1-y0+1))&63)<<6)|u]+t;}
static void shade_far(int x,int y0,int y1,int t,int u){for(int y=y0;y<y1;y++)screen[y*W+x]=(tex[((((y-y0)*64/(y1-y0+1))&63)<<6)|u]>>1)+t;}
static void (*painter[2])(int,int,int,int,int)={shade_near,shade_far};
static void make(void){for(int i=0;i<4096;i++)tex[i]=(u8)(((i&63)^(i>>6))+32);i64 s=0,c=65536;for(int i=0;i<1280;i++){sine[i]=(i32)s;i64 n=s+((c*402)>>16);c=c-((n*402)>>16);s=n;}for(int i=0;i<256;i++){pal[i*3]=i;pal[i*3+1]=i*3/4;pal[i*3+2]=i/2;} head.screen=(u32)((u64)screen-RAM); head.palette=(u32)((u64)pal-RAM); head.sounds=(u32)((u64)snd-RAM); made=1;}
__attribute__((section(".text.entrypoint"))) u64 entrypoint(const u8*input){
 if(!made)make(); struct piece acc[8]; int n; const u8*ix=walk(acc,8,&n); u32 keys=*(const u32*)(ix+12); for(u32 i=0;i<keys;i++)held[ix[17+2*i]]=ix[16+2*i];
 frame=++head.pictures; if(held[0xac])ang=(ang-6)&1023; if(held[0xae])ang=(ang+6)&1023; if(held[0xad]){px+=sine[ang+256]>>4;py+=sine[ang]>>4;} if(held[0xaf]){px-=sine[ang+256]>>4;py-=sine[ang]>>4;}
 for(int x=0;x<W;x++){u32 a=(ang+(x-160)/2)&1023;i64 dx=sine[a+256]>>4,dy=sine[a]>>4,cx=px,cy=py;int d=0,side=0;
  for(;d<900;d++){cx+=dx>>2;if(map[((cy>>16)&15)*16+((cx>>16)&15)]=='1'){side=0;break;}cy+=dy>>2;if(map[((cy>>16)&15)*16+((cx>>16)&15)]=='1'){side=1;break;}}
  int h=(int)(22000/(d+1));if(h>W)h=W;int y0=100-h/2,y1=100+h/2;if(y0<0)y0=0;if(y1>H)y1=H;
  for(int y=0;y<y0;y++)screen[y*W+x]=(u8)(y>>2);
  painter[d>200](x,y0,y1,side*70+60,(int)(((side?cx:cy)>>10)&63));
  for(int y=y1;y<H;y++)screen[y*W+x]=(u8)(200-y/4);}
 return 0;}
i64 __divdi3(i64 a,i64 b){u64 x=a<0?-(u64)a:a,y=b<0?-(u64)b:b,q=x/y;return (a<0)!=(b<0)?-(i64)q:(i64)q;}
