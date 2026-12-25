/* Runs fd_mldsa44_verify on a file of cases (../common/src/case.rs) and writes one answer for each:
   1 accepted, 0 refused, 2 the key or the signature has a wrong size (the function takes fixed
   sizes, so this is the caller's to check). */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "fd_mldsa44.h"

int main( int argc, char ** argv ) {
  if( argc<3 ) return 2;
  FILE * f = fopen( argv[1], "rb" );
  if( !f ) return 2;
  fseek( f, 0, SEEK_END );
  long n = ftell( f );
  rewind( f );
  unsigned char * d = malloc( (size_t)n+1 );
  if( fread( d, 1, (size_t)n, f )!=(size_t)n ) return 2;
  fclose( f );

  unsigned char * out = malloc( (size_t)n/20+1 );
  size_t k = 0;
  long   p = 0;
  while( p<n ) {
    uint32_t l[4]; /* key, context, message, signature */
    memcpy( l, d+p+4, 16 );
    p += 20;
    unsigned char * q[4]; /* each part in a buffer of its own size, so that a tool can see a read past its end */
    for( int i=0; i<4; i++ ) {
      q[i] = malloc( l[i] ? l[i] : 1 );
      memcpy( q[i], d+p, l[i] );
      p += l[i];
    }
    if( l[0]!=FD_MLDSA44_PK_SZ || l[3]!=FD_MLDSA44_SIG_SZ ) out[k++] = 2;
    else out[k++] = fd_mldsa44_verify( q[0], q[3], q[2], l[2], q[1], l[1] )==FD_MLDSA44_SUCCESS;
    for( int i=0; i<4; i++ ) free( q[i] );
  }

  f = fopen( argv[2], "wb" );
  if( !f || fwrite( out, 1, k, f )!=k ) return 2;
  return fclose( f )!=0;
}
