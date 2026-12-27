/* The small C library of the DOOM cart: only what the game uses. Written for this port. */
#ifndef LIBC_H
#define LIBC_H
#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>
#include <limits.h>
void *memcpy(void *, const void *, size_t); void *memmove(void *, const void *, size_t); void *memset(void *, int, size_t); int memcmp(const void *, const void *, size_t);
size_t strlen(const char *); int strcmp(const char *, const char *); int strncmp(const char *, const char *, size_t); int strcasecmp(const char *, const char *); int strncasecmp(const char *, const char *, size_t);
char *strcpy(char *, const char *); char *strncpy(char *, const char *, size_t); char *strcat(char *, const char *); char *strchr(const char *, int); char *strrchr(const char *, int); char *strstr(const char *, const char *); char *strdup(const char *);
static inline int toupper(int c) { return c >= 'a' && c <= 'z' ? c - 32 : c; }
static inline int tolower(int c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
static inline int isspace(int c) { return c == ' ' || (c >= 9 && c <= 13); }
static inline int isdigit(int c) { return c >= '0' && c <= '9'; }
static inline int isprint(int c) { return c >= 32 && c < 127; }
static inline int abs(int x) { return x < 0 ? -x : x; }
int atoi(const char *); void *malloc(size_t); void *calloc(size_t, size_t); void free(void *); void *realloc(void *, size_t);
char *getenv(const char *); void exit(int) __attribute__((noreturn));
/* Files: "freedoom1.wad" is the level data in the accounts; everything else is a small file in the memory of the game (savegames). */
typedef struct file FILE; extern FILE *stderr, *stdout;
FILE *fopen(const char *, const char *); int fclose(FILE *); size_t fread(void *, size_t, size_t, FILE *); size_t fwrite(const void *, size_t, size_t, FILE *);
int fseek(FILE *, long, int); long ftell(FILE *); int feof(FILE *); int remove(const char *); int rename(const char *, const char *); int mkdir(const char *, int);
#define SEEK_SET 0
#define SEEK_CUR 1
#define SEEK_END 2
#define EISDIR 21
extern int errno;
/* The compiler cannot build functions with "...": the arguments travel in an array of 64-bit words instead. */
#define VA_1(x) (uint64_t)(x)
#define VA_2(x, ...) (uint64_t)(x), VA_1(__VA_ARGS__)
#define VA_3(x, ...) (uint64_t)(x), VA_2(__VA_ARGS__)
#define VA_4(x, ...) (uint64_t)(x), VA_3(__VA_ARGS__)
#define VA_5(x, ...) (uint64_t)(x), VA_4(__VA_ARGS__)
#define VA_6(x, ...) (uint64_t)(x), VA_5(__VA_ARGS__)
#define VA_7(x, ...) (uint64_t)(x), VA_6(__VA_ARGS__)
#define VA_8(x, ...) (uint64_t)(x), VA_7(__VA_ARGS__)
#define VA_9(x, ...) (uint64_t)(x), VA_8(__VA_ARGS__)
#define VA_PICK(a, b, c, d, e, f, g, h, i, NAME, ...) NAME
#define VA_WORDS(...) ((const uint64_t[]){0 __VA_OPT__(, VA_PICK(__VA_ARGS__, VA_9, VA_8, VA_7, VA_6, VA_5, VA_4, VA_3, VA_2, VA_1)(__VA_ARGS__))})
int fmt(char *out, size_t max, const char *f, const uint64_t *words);         /* words[0] is not used */
#define printf(...) ((void)0)
#define puts(x) ((void)(x))
#define putchar(x) ((void)(x))
#define fflush(x) ((void)(x))
#define fprintf(f, ...) ((void)(f))
#define snprintf(b, n, f, ...) fmt(b, n, f, VA_WORDS(__VA_ARGS__))
#define sprintf(b, f, ...) fmt(b, 1 << 20, f, VA_WORDS(__VA_ARGS__))
#endif
