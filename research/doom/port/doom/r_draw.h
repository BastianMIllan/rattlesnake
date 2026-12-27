//
// Copyright(C) 1993-1996 Id Software, Inc.
// Copyright(C) 2005-2014 Simon Howard
//
// This program is free software; you can redistribute it and/or
// modify it under the terms of the GNU General Public License
// as published by the Free Software Foundation; either version 2
// of the License, or (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// DESCRIPTION:
//	System specific interface stuff.
//


#ifndef __R_DRAW__
#define __R_DRAW__

#include "r_defs.h"
#include "i_video.h"

// Port: the arguments of the column and span functions lie in one struct of 64-bit words,
// so that one base register reaches all of them and no sign extension is needed.
struct drawargs
{
    lighttable_t *colormap; byte *source; byte *translation; long x, yl, yh, iscale, texturemid;
    lighttable_t *span_colormap; byte *span_source; long span_y, span_x1, span_x2, span_xfrac, span_yfrac, span_xstep, span_ystep;
};
extern struct drawargs drawargs;
#define dc_colormap drawargs.colormap
#define dc_source drawargs.source
#define dc_translation drawargs.translation
#define dc_x drawargs.x
#define dc_yl drawargs.yl
#define dc_yh drawargs.yh
#define dc_iscale drawargs.iscale
#define dc_texturemid drawargs.texturemid
#define ds_colormap drawargs.span_colormap
#define ds_source drawargs.span_source
#define ds_y drawargs.span_y
#define ds_x1 drawargs.span_x1
#define ds_x2 drawargs.span_x2
#define ds_xfrac drawargs.span_xfrac
#define ds_yfrac drawargs.span_yfrac
#define ds_xstep drawargs.span_xstep
#define ds_ystep drawargs.span_ystep

extern byte *ylookup[];
extern int columnofs[];

// Port: one wall or sprite column. frac holds the 7 whole and 16 fractional bits of the original at the top
// of a 64-bit word, so that the wrap at 128 costs nothing. Unrolled 8 times.
static inline void R_ColumnLoop (byte *dest, long count, const byte *source, const byte *colormap, uint64_t frac, uint64_t step)
{
#define PIX(k) dest[SCREENWIDTH*(k)] = colormap[source[frac >> 57]]; frac += step
    while (count >= 8) { PIX(0); PIX(1); PIX(2); PIX(3); PIX(4); PIX(5); PIX(6); PIX(7); dest += SCREENWIDTH*8; count -= 8; }
    if (count & 4) { PIX(0); PIX(1); PIX(2); PIX(3); dest += SCREENWIDTH*4; }
    if (count & 2) { PIX(0); PIX(1); dest += SCREENWIDTH*2; }
    if (count & 1) { PIX(0); }
#undef PIX
}

// Port: one row of a floor or ceiling, unrolled 8 times.
static inline void R_SpanLoop (byte *dest, long count, const byte *source, const byte *colormap, uint64_t xfrac, uint64_t yfrac, uint64_t xstep, uint64_t ystep)
{
    uint64_t position = ((xfrac << 10 & 0xffff0000) | (yfrac >> 6 & 0xffff)) << 32, step = ((xstep << 10 & 0xffff0000) | (ystep >> 6 & 0xffff)) << 32;
#define PIX(k) dest[k] = colormap[source[(position >> 58) | (position >> 36 & 0xfc0)]]; position += step
    while (count >= 8) { PIX(0); PIX(1); PIX(2); PIX(3); PIX(4); PIX(5); PIX(6); PIX(7); dest += 8; count -= 8; }
    if (count & 4) { PIX(0); PIX(1); PIX(2); PIX(3); dest += 4; }
    if (count & 2) { PIX(0); PIX(1); dest += 2; }
    if (count & 1) { PIX(0); }
#undef PIX
}





// first pixel in a column


// The span blitting interface.
// Hook in assembler or system specific BLT
//  here.
void 	R_DrawColumn (void);
void 	R_DrawColumnLow (void);

// The Spectre/Invisibility effect.
void 	R_DrawFuzzColumn (void);
void 	R_DrawFuzzColumnLow (void);

// Draw with color translation tables,
//  for player sprite rendering,
//  Green/Red/Blue/Indigo shirts.
void	R_DrawTranslatedColumn (void);
void	R_DrawTranslatedColumnLow (void);

void
R_VideoErase
( unsigned	ofs,
  int		count );




// start of a 64*64 tile image

extern byte*		translationtables;


// Span blitting for rows, floor/ceiling.
// No Sepctre effect needed.
void 	R_DrawSpan (void);

// Low resolution mode, 160x200?
void 	R_DrawSpanLow (void);


void
R_InitBuffer
( int		width,
  int		height );


// Initialize color translation tables,
//  for player rendering etc.
void	R_InitTranslationTables (void);



// Rendering function.
void R_FillBackScreen (void);

// If the view size is not full screen, draws a border around it.
void R_DrawViewBorder (void);



#endif
