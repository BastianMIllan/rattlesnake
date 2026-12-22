// Copyright 2026 The rattlesnake Authors
// SPDX-License-Identifier: Apache-2.0
//
// scan.cpp: compares the memory checks in machine code that Fang wrote with the check in ../specs/Code.antt, byte for byte.
//
//   g++ -O2 -std=c++17 -pthread -o scan scan.cpp
//   ./scan FOLDER/*.g2                 the files that the switch RS_DUMP=FOLDER writes; JOBS=8 ./scan ... for eight threads
//
// objdump (binutils) takes the machine code apart. The bytes to compare with are written down here a second time, by hand, from
// Intel's manual. Nothing is taken from the engine or from the proof. Every check has the instruction `rorx r10, r11, 13`, and
// in the code of a program Fang uses `rorx` for nothing else. So this program looks at every `rorx`, and names each one that
// is in no check. The routines that all programs share are not in these files.
//
// It does not say whether a load or store without a check should have one, and it sees only jumps with a fixed target.
// Exit status 0: all checks have the bytes of the theorems, and nothing in the second list was found.
#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <mutex>
#include <string>
#include <thread>
#include <unistd.h>
#include <vector>
using namespace std;
typedef uint8_t u8;
typedef uint32_t u32;
typedef uint64_t u64;
typedef long long ll;
typedef vector<u8> Bytes;

enum Counter {
    PROGRAMS, INSTRUCTIONS, CHECKS, SAME, ACCESSES, COMES_BACK, FROM_R10,
    OTHER_MOV, OTHER_BYTES, NO_CHECK, CONDITIONS, NOT_INSIDE, ACCESS_BYTES, JUMPS, UNREADABLE,
    COUNTERS
};
static const char* TITLES[COUNTERS] = {
    "programs",
    "instructions",
    "memory checks",
    "  with the bytes of `check`",
    "  with a load or store right behind it",
    "  with a cold path that calls a routine and comes back",
    "checks of an address that is made from the program's r10",
    "checks that begin with the other encoding of `mov` (89)",
    "checks with other bytes",
    "`rorx` instructions outside of any check",
    "checks against the conditions in `IsCheck`",
    "loads and stores against the conditions in `IsWithin` and `IsSource`",
    "loads and stores with other bytes than `load_from` and `store_to`",
    "jumps into a check, or past a check to its load or store",
    "places that objdump cannot read",
};

// ---- The bytes, by hand

struct Check { int base = -1; ll disp = 0, count = 0, gap = 0; bool writes = false; };
struct Access { bool store = false, constant = false; int size = 0, reg = 0, base = -1; ll disp = 0; u64 value = 0; };

static bool is_byte(ll x) { return x >= -128 && x <= 127; }
static void put(Bytes& o, initializer_list<int> bytes) { for (int x : bytes) o.push_back(x); }
static void number(Bytes& o, ll v, int size) { for (int i = 0; i < size; i++) o.push_back(v >> (8 * i)); }

static Bytes encode(const Check& c, bool other_mov) {
    Bytes o;
    int low = c.base & 7, high = c.base >> 3;
    if (c.disp) {
        put(o, { 0x4c | high, 0x8d, (is_byte(c.disp) ? 0x40 : 0x80) | 3 << 3 | low });  // lea r11, [base + disp]
        if (low == 4) put(o, { 0x24 });
        number(o, c.disp, is_byte(c.disp) ? 1 : 4);
    } else if (other_mov) {
        put(o, { 0x49 | high << 2, 0x89, 0xc0 | low << 3 | 3 });                        // mov r11, base
    } else {
        put(o, { 0x4c | high, 0x8b, 0xc0 | 3 << 3 | low });                             // mov r11, base
    }
    put(o, { 0xc4, 0x43, 0xfb, 0xf0, 0xd3, 0x0d });                                     // rorx r10, r11, 13
    put(o, { 0x41, 0x81, 0xe2, 0xff, 0xff, 0x3f, 0x00 });                               // and r10d, 0x3fffff
    put(o, { 0x4e, 0x63, 0x54, 0x97, 0x7c });                                           // movsxd r10, [rdi + r10*4 + 124]
    put(o, { 0x4e, 0x2b, 0x1c, 0x17 });                                                 // sub r11, [rdi + r10]
    int column = c.count == 4 ? 1 : c.count == 8 ? 2 : 0;
    ll last = column ? 0 : c.count - 1;
    if (last) {
        put(o, { 0x49, is_byte(last) ? 0x83 : 0x81, 0xc3 });                            // add r11, count - 1
        number(o, last, is_byte(last) ? 1 : 4);
        put(o, { 0x0f, 0x82 });                                                         // jb cold
        number(o, 5 + 6 + 5 + c.gap, 4);
    }
    put(o, { 0x4e, 0x3b, 0x5c, 0x17, (c.writes ? 40 : 16) + 8 * column });              // cmp r11, [rdi + r10 + limit]
    put(o, { 0x0f, 0x83 });                                                             // jae cold
    number(o, 5 + c.gap, 4);
    put(o, { 0x4e, 0x8b, 0x5c, 0x17, 0x08 });                                           // mov r11, [rdi + r10 + 8]
    return o;
}

// A load or store at [r11 + base + disp].
static Bytes encode(const Access& a) {
    Bytes o;
    int reg = a.constant ? 0 : a.reg;
    if (a.size == 2 && a.store) put(o, { 0x66 });
    put(o, { 0x41 | (a.size == 8) << 3 | (reg >> 3) << 2 | (a.base >> 3) << 1 });
    if (a.constant) put(o, { a.size == 1 ? 0xc6 : 0xc7 });
    else if (a.store) put(o, { a.size == 1 ? 0x88 : 0x89 });
    else if (a.size < 4) put(o, { 0x0f, a.size == 1 ? 0xb6 : 0xb7 });
    else put(o, { 0x8b });
    put(o, { (!a.disp ? 0 : is_byte(a.disp) ? 0x40 : 0x80) | (reg & 7) << 3 | 4, (a.base & 7) << 3 | 3 });
    if (a.disp) number(o, a.disp, is_byte(a.disp) ? 1 : 4);
    if (a.constant) number(o, a.value, min(a.size, 4));
    return o;
}

// ---- The text that objdump prints

static bool starts(const char* text, const char* with) { return !strncmp(text, with, strlen(with)); }

// The numbers of the registers, by their names in every width.
static map<string, int> all_registers() {
    const char* old[8] = { "ax", "cx", "dx", "bx", "sp", "bp", "si", "di" };
    const char* bytes[8] = { "al", "cl", "dl", "bl", "spl", "bpl", "sil", "dil" };
    map<string, int> m;
    for (int i = 0; i < 8; i++) {
        m[string("r") + old[i]] = m[string("e") + old[i]] = m[old[i]] = m[bytes[i]] = i;
        for (const char* width : { "", "d", "w", "b" }) m["r" + to_string(8 + i) + width] = 8 + i;
    }
    return m;
}

// Steps over a register and gives its number, or -1.
static int take_register(const char*& s) {
    static const map<string, int> REGISTERS = all_registers();
    const char* end = s;
    while (isalnum(*end)) end++;
    auto it = REGISTERS.find(string(s, end));
    s = end;
    return it == REGISTERS.end() ? -1 : it->second;
}

// Steps over "+0x10]", "-0x8]" or "]".
static bool take_displacement(const char*& s, ll& disp) {
    if (*s == '+' || *s == '-') {
        char* end;
        disp = (ll)strtoull(s + 1, &end, 16) * (*s == '-' ? -1 : 1);
        s = end;
    }
    return *s++ == ']';
}

// The first instruction of a check: "mov r11,rsi" or "lea r11,[rsi+0x10]", with some spaces behind the name.
static bool parse(const char* text, Check& c) {
    const char* s = text + 7;
    if (starts(text, "mov    r11,")) {
        s += 4;
        c.base = take_register(s);
        return c.base >= 0 && !*s;
    }
    if (!starts(text, "lea    r11,[")) return false;
    s += 5;
    c.base = take_register(s);
    return c.base >= 0 && take_displacement(s, c.disp) && c.disp;
}

// "mov rax,QWORD PTR [r11+rsi*1+0x10]" and the like.
static bool parse(const char* text, Access& a) {
    const char* m = strstr(text, "[r11+");
    if (!m || (!starts(text, "mov ") && !starts(text, "movzx "))) return false;
    m += 5;
    a.base = take_register(m);
    if (a.base < 0 || !starts(m, "*1")) return false;
    m += 2;
    if (!take_displacement(m, a.disp)) return false;
    a.size = strstr(text, "QWORD PTR") ? 8 : strstr(text, "DWORD PTR") ? 4 : strstr(text, "WORD PTR") ? 2 : 1;
    if (*m == ',') {
        a.store = true;
        m++;
        a.constant = *m == '0';
        if (a.constant) a.value = strtoull(m, nullptr, 16);
        else a.reg = take_register(m);
        return a.reg >= 0;
    }
    const char* to = text + strcspn(text, " ");
    while (*to == ' ') to++;
    a.reg = take_register(to);
    return a.reg >= 0;
}

// ---- One program

static Bytes read_file(const string& path) {
    FILE* f = fopen(path.c_str(), "rb");
    if (!f) { perror(path.c_str()); exit(2); }
    fseek(f, 0, SEEK_END);
    Bytes v(ftell(f));
    rewind(f);
    if (fread(v.data(), 1, v.size(), f) != v.size()) { perror(path.c_str()); exit(2); }
    fclose(f);
    return v;
}
static u32 word(const u8* p) { u32 x; memcpy(&x, p, 4); return x; }

class Program {
  public:
    u64 counts[COUNTERS] = {};
    string examples[COUNTERS];
    bool knows_outside;

    // The file: the number of instructions of the program, the number of blocks, first byte and end of the code; 24 bytes for
    // each block; the code.
    Program(const string& path) : name(path.substr(path.find_last_of('/') + 1)), file(read_file(path)) {
        begin = word(&file[8]);
        end = word(&file[12]);
        code = &file[16] + 24ull * word(&file[4]);
        count(PROGRAMS, begin);
        read_outside(path.substr(0, path.size() - 3) + ".ext");
        decode();
        find_jumps();
        count(INSTRUCTIONS, begin, lines.size());
        for (size_t i = 1; i < lines.size(); i++) if (starts(text(i), "rorx ")) look_at(i);
    }

  private:
    struct Line { u32 at; u32 text; };
    string name;
    Bytes file;
    u32 begin, end;
    const u8* code;
    vector<Line> lines;
    vector<char> texts;
    vector<u32> outside;  // where the calls and jumps end that go to code outside of this file
    vector<u32> targets;  // of the jumps and calls inside of this file

    const char* text(size_t i) const { return i < lines.size() ? &texts[lines[i].text] : ""; }
    u32 at(size_t i) const { return i < lines.size() ? lines[i].at : end; }
    bool has(u32 at, const Bytes& bytes) const { return at + bytes.size() <= end && equal(bytes.begin(), bytes.end(), code + at); }
    void count(Counter c, u32 at, u64 n = 1) {
        counts[c] += n;
        if (n && examples[c].empty()) examples[c] = name + ", byte " + to_string(at);
    }

    // The file KEY.ext: two addresses, a number, then as many pairs: the end of a call or jump, and its place in the shared code.
    void read_outside(const string& path) {
        knows_outside = !access(path.c_str(), R_OK);
        if (!knows_outside) return;
        Bytes d = read_file(path);
        for (u32 k = 0; k < word(&d[16]); k++) outside.push_back(word(&d[20 + 8 * k]));
        sort(outside.begin(), outside.end());
    }

    // Lines of objdump: "     1c0:\t4c 8b de \tmov    r11,rsi".
    void decode() {
        char scratch[] = "/tmp/scan.XXXXXX";
        FILE* w = fdopen(mkstemp(scratch), "wb");
        if (!w || fwrite(code + begin, 1, end - begin, w) != end - begin || fclose(w)) { perror(scratch); exit(2); }
        string command = "objdump -D -z -b binary -m i386:x86-64 -M intel --insn-width=16 --adjust-vma=" + to_string(begin) + " " + scratch;
        FILE* p = popen(command.c_str(), "r");
        char line[600];
        u32 next = begin;
        while (p && fgets(line, sizeof line, p)) {
            char* s;
            u32 here = strtoul(line, &s, 16);
            if (s == line || !starts(s, ":\t")) continue;
            const char* words = strchr(s + 2, '\t');
            u32 size = 0;
            for (s += 2; isxdigit(s[0]) && isxdigit(s[1]); s += 3) size++;
            if (here != next || !words || strstr(words, "(bad)")) count(UNREADABLE, here);
            next = here + size;
            if (!words) continue;
            lines.push_back({ here, (u32)texts.size() });
            texts.insert(texts.end(), words + 1, words + 1 + strcspn(words + 1, "\n"));
            while (texts.back() == ' ') texts.pop_back();
            texts.push_back(0);
        }
        if (p) pclose(p);
        unlink(scratch);
        if (next != end) count(UNREADABLE, next);
    }

    void find_jumps() {
        for (size_t i = 0; i < lines.size(); i++) {
            const char* s = text(i);
            const char* to = *s == 'j' || starts(s, "call") ? strstr(s, " 0x") : nullptr;
            if (to && !binary_search(outside.begin(), outside.end(), at(i + 1))) targets.push_back(strtoull(to + 1, nullptr, 16));
        }
        sort(targets.begin(), targets.end());
    }
    // How many jumps go to a byte from `from` on and before `to`.
    u64 jumps(u32 from, u32 to) const {
        return lower_bound(targets.begin(), targets.end(), to) - lower_bound(targets.begin(), targets.end(), from);
    }

    // Line i is a rorx. The numbers of the check are taken from the text, then all of its bytes are compared.
    void look_at(size_t i) {
        Check c;
        ll last = 0, limit = 0, cold = 0;
        size_t j = i + 4;
        if (sscanf(text(j), "add r11,0x%llx", &last) == 1) j += 2;
        if (sscanf(text(j), "cmp r11,QWORD PTR [rdi+r10*1+0x%llx]", &limit) != 1 || sscanf(text(j + 1), "jae 0x%llx", &cold) != 1) return count(NO_CHECK, at(i));
        size_t behind = j + 3;
        if (!strcmp(text(i - 1), "sub    r11,QWORD PTR [rdi-0x78]")) return count(FROM_R10, at(i));
        if (!parse(text(i - 1), c)) return count(NO_CHECK, at(i));
        c.writes = limit >= 40;
        ll column = (limit - (c.writes ? 40 : 16)) / 8;
        c.count = column == 1 ? 4 : column == 2 ? 8 : last + 1;
        c.gap = cold - at(behind);

        u32 from = at(i - 1), to = at(behind);
        count(CHECKS, from);
        Bytes same = encode(c, false), other_mov = encode(c, true);
        if (has(from, same) && from + same.size() == to) count(SAME, from);
        else if (has(from, other_mov) && from + other_mov.size() == to) count(OTHER_MOV, from);
        else return count(OTHER_BYTES, from);
        // `base` is not r10 or r11, 1 to 256 bytes, `gap` is not negative and fits.
        if (c.base == 10 || c.base == 11 || c.disp != (int)c.disp || c.count > 256 || c.gap < 0 || c.gap + 32 >= 1ll << 31) count(CONDITIONS, from);

        // The cold path is a call and a jump back.
        auto miss = lower_bound(lines.begin(), lines.end(), cold, [](const Line& a, ll b) { return a.at < b; });
        size_t m = miss - lines.begin();
        ll back = 0;
        bool comes_back = at(m) == cold && starts(text(m), "call ") && sscanf(text(m + 1), "jmp 0x%llx", &back) == 1 && back == to;
        if (comes_back) count(COMES_BACK, from);
        if (knows_outside) count(JUMPS, from, jumps(from + 1, to) + jumps(to, to + 1) - comes_back);

        Access a;
        if (!parse(text(behind), a)) return;  // another instruction comes first: only the theorem about the check fits
        count(ACCESSES, to);
        bool inside = a.base == c.base && a.disp >= c.disp && a.disp + a.size <= c.disp + c.count && (c.writes || !a.store);
        bool may_write = !a.store || a.constant || (a.reg != 10 && a.reg != 11);
        if (!inside || !may_write || a.base == 4 || c.gap < at(behind + 1) - to) count(NOT_INSIDE, to);
        Bytes bytes = encode(a);
        if (!has(to, bytes) || to + bytes.size() != at(behind + 1)) count(ACCESS_BYTES, to);
        if (knows_outside) count(JUMPS, to, jumps(to + 1, at(behind + 1)));
    }
};

int main(int argc, char** argv) {
    if (argc < 2) { fprintf(stderr, "scan FOLDER/*.g2\n"); return 2; }
    u64 counts[COUNTERS] = {};
    string examples[COUNTERS];
    int without_list = 0;
    mutex lock;
    atomic<int> next{ 1 };
    auto work = [&] {
        for (int f; (f = next++) < argc; ) {
            Program p(argv[f]);
            lock_guard<mutex> guard(lock);
            without_list += !p.knows_outside;
            for (int c = 0; c < COUNTERS; c++) {
                counts[c] += p.counts[c];
                if (examples[c].empty()) examples[c] = p.examples[c];
            }
        }
    };
    vector<thread> threads;
    for (int j = max(1, atoi(getenv("JOBS") ? getenv("JOBS") : "4")); j > 0; j--) threads.emplace_back(work);
    for (auto& t : threads) t.join();

    bool good = counts[CHECKS] && !without_list;
    for (int c = 0; c < COUNTERS; c++) {
        if (c == OTHER_MOV) printf("\nThese have to be zero:\n");
        printf("%-68s %12llu", TITLES[c], (unsigned long long)counts[c]);
        if (c >= OTHER_MOV && counts[c]) { good = false; printf("  %s", examples[c].c_str()); }
        putchar('\n');
    }
    if (without_list) printf("%d programs have no list of the jumps to shared code (KEY.ext). Their jumps were not looked at.\n", without_list);
    printf("\n%s\n", good ? "All checks have the bytes of the theorems." : "NOT ALL AS IT SHOULD BE.");
    return !good;
}
