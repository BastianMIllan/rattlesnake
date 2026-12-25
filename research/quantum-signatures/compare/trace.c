// Runs a program one instruction at a time and counts the kinds of instruction that it executes
// inside its own file (not in shared libraries).
//
//     trace OUT PROGRAM [ARGUMENT..]
//
// writes one line for each address: offset in the file's memory, kind, how often. Kinds:
//     L        no vector prefix (this includes SSE)
//     1, 2     VEX prefix, 128 and 256 bits: AVX, AVX2, and also BMI, which counts as 128
//     3, 4, 5  EVEX prefix, 128, 256 and 512 bits: AVX-512

#define _GNU_SOURCE
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ptrace.h>
#include <sys/user.h>
#include <sys/wait.h>
#include <unistd.h>

#define SLOTS (1u << 22) // a hash table from address to kind and count

static unsigned long address[SLOTS];
static unsigned long count[SLOTS];
static char kind[SLOTS];

static char kind_of(const unsigned char *code) {
  switch (code[0]) {
  case 0xc5:
    return code[1] & 4 ? '2' : '1';
  case 0xc4:
    return code[2] & 4 ? '2' : '1';
  case 0x62:
    return "3455"[code[3] >> 5 & 3];
  default:
    return 'L';
  }
}

int main(int argc, char **argv) {
  if (argc < 3) return 2;

  // Both processes on one processor: that is ten times faster.
  cpu_set_t one;
  CPU_ZERO(&one);
  CPU_SET(sched_getcpu(), &one);
  sched_setaffinity(0, sizeof one, &one);

  pid_t child = fork();
  if (child == 0) {
    ptrace(PTRACE_TRACEME, 0, 0, 0);
    execv(argv[2], argv + 2);
    _exit(127);
  }
  int status;
  waitpid(child, &status, 0);
  if (WIFEXITED(status)) return 127;

  // Where the program's file lies in memory
  char line[512];
  const char *slash = strrchr(argv[2], '/');
  const char *name = slash ? slash + 1 : argv[2];
  unsigned long low = 0, high = 0;
  snprintf(line, sizeof line, "/proc/%d/maps", child);
  FILE *maps = fopen(line, "r");
  if (!maps) return 1;
  while (fgets(line, sizeof line, maps)) {
    unsigned long from, to;
    if (strstr(line, name) && sscanf(line, "%lx-%lx", &from, &to) == 2) {
      if (!low) low = from;
      high = to;
    }
  }
  fclose(maps);

  struct user_regs_struct registers;
  while (!ptrace(PTRACE_GETREGS, child, 0, &registers)) {
    unsigned long at = registers.rip;
    if (at >= low && at < high) {
      unsigned slot = at * 0x9e3779b97f4a7c15ul >> 42;
      while (address[slot] && address[slot] != at) slot = (slot + 1) & (SLOTS - 1);
      if (!address[slot]) {
        unsigned long code = ptrace(PTRACE_PEEKTEXT, child, at, 0);
        address[slot] = at;
        kind[slot] = kind_of((unsigned char *)&code);
      }
      count[slot]++;
    }
    if (ptrace(PTRACE_SINGLESTEP, child, 0, 0)) break;
    if (waitpid(child, &status, 0) < 0 || !WIFSTOPPED(status)) break;
  }

  FILE *out = fopen(argv[1], "w");
  if (!out) return 1;
  for (unsigned i = 0; i < SLOTS; i++)
    if (address[i]) fprintf(out, "%lx %c %lu\n", address[i] - low, kind[i], count[i]);
  fclose(out);
  return WIFEXITED(status) ? WEXITSTATUS(status) : 1;
}
