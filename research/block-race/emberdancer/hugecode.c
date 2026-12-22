// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
/* Preloaded into the harness: its region for native code comes from a tmpfs with 2 MB pages instead of memfd_create (4 KB pages on this machine).
   The validator keeps the same region in a workspace on huge pages.  Nothing else changes. */
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>
int memfd_create( const char * name, unsigned flags ) {
  const char * d = getenv( "HUGE_CODE_DIR" );
  if( d && !strcmp( name, "jitcode" ) ) return open( d, O_TMPFILE | O_RDWR | O_CLOEXEC, 0600 );
  return (int)syscall( SYS_memfd_create, name, flags );
}
