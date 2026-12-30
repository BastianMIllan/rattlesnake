# compare.py: are the numbers and instructions that the proof talks about the ones in ../swap.so? The proof has the first bytes of the file (the headers and the read-only data) and the instructions of the
# part for trades twice, in trade/src/File.antt and Code.antt, and in compiled/src/Hand.antt. The instructions are read out of swap.so again here and compared, word by word.
# The compiled part isn't written down there: it's the compiler's result for ../program/src/Swap.antt, and check.sh builds the file again to see that swap.so has it.
import hashlib, os, re, struct, sys
os.chdir(os.path.dirname(os.path.abspath(__file__)))
f = open('../swap.so', 'rb').read(); u = lambda o: struct.unpack_from('<Q', f, o)[0]
at, size, start = u(128), u(152), (u(24) - u(136)) // 8   # where the code is, how long it is, and the number of the instruction where the program starts
ALU = {0: 'aadd', 1: 'asub', 2: 'amul', 3: 'adiv', 4: 'aor', 5: 'aand', 6: 'alsh', 7: 'ashr', 9: 'amod', 10: 'axor', 11: 'amov', 12: 'asar'}
JMP = {1: 'jeq', 2: 'jgt', 3: 'jge', 4: 'jset', 5: 'jne', 6: 'jsgt', 7: 'jsge', 10: 'jlt', 11: 'jle', 12: 'jslt', 13: 'jsle'}
SIZE = {0x18: 8, 0x10: 1, 0x08: 2, 0: 4}
def instructions(t):  # in svm-antt's words
    o, i = [], 0
    while i < len(t):
        op, regs, off, imm = struct.unpack_from('<BBHI', t, i); d, s, kind = regs & 15, regs >> 4, op & 7; x = f'(reg {s})' if op & 8 else f'(imm {imm})'; i += 8
        if op == 0x18: high = struct.unpack_from('<I', t, i + 4)[0]; o += [f'lddw {d} {imm + (high << 32)}', f'lddw2 {high}']; i += 8
        elif op == 0x05: o.append(f'ja {off}')
        elif op == 0x85: o.append(f'call {imm}' if s == 1 else f'syscall {imm}')
        elif op == 0x95: o.append('exit')
        else:
            try: o.append({7: lambda: f'alu64 {ALU[op >> 4]} {d} {x}', 5: lambda: f'jmp {JMP[op >> 4]} {d} {x} {off}', 1: lambda: f'ldx {SIZE[op & 0x18]} {d} {s} {off}', 3: lambda: f'stx {SIZE[op & 0x18]} {d} {s} {off}'}[kind]())
            except KeyError: o.append('unknown')   # nothing that the proof knows
    return o
def said(file, word):
    found = re.findall(rf'^{word} = \[(.*?)\]', open(file, encoding='utf8').read(), re.M | re.S); assert len(found) == 1, file
    return [x.strip() for x in found[0].split(',')]
if __name__ == '__main__':
    assert at + size == len(f); wrong = 0; hand = instructions(f[at + 8 * start:])
    print(f'the bytes: swap.so has {len(f)} bytes, SHA-256 {hashlib.sha256(f).hexdigest()}')
    for one, first, two, code in (('trade/src/File.antt', 'file', 'trade/src/Code.antt', 'codeL'), ('compiled/src/Hand.antt', 'front', 'compiled/src/Hand.antt', 'hand')):
        b, c = bytes(map(int, said(one, first))), said(two, code); same = b == f[:at] and c == hand; wrong += not same
        print(f'  {one.split("/")[0]}: the first {len(b)} bytes and the last {len(c)} of the {size // 8} instructions are', 'the same as in the file' if same else 'DIFFERENT from the file')
    sys.exit(wrong > 0)
