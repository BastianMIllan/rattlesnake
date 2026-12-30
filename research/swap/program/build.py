# python3 build.py config                  prints src/Config.antt, made from config.json
# python3 build.py join COMPILED.so OUT     takes the code out of the compiler's file, puts buying and selling (trade.py) behind it, and writes OUT.so and OUT.lst
import sys, os, re, struct, hashlib
sys.dont_write_bytecode = True; sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import trade as h
C = h.CONFIG; words = lambda b: struct.unpack('<4Q', b)
def config():
    n = lambda name, v, why='': (f'-- {why}\n' if why else '') + f'abbrev pub {name} : ℕ\n{name} = {v}\n'
    four = lambda l, b, why: ''.join(n(f'{l}{i}', w, why if i == 0 else '') for i, w in enumerate(words(b)))
    t = '-- MADE BY build.py FROM config.json, don\'t change anything here. The numbers of the swap.\nfrom Prim.Native.Nat use ℕ\n\n'
    t += n('MAGIC', int.from_bytes(b'rattswap', 'little'), '"rattswap"') + n('SEED', int.from_bytes(b'authorit', 'little'), '"authorit", the first eight bytes of the authority\'s seed. The ninth is "y" (121), the tenth is the bump')
    t += n('BUMP', h.BUMP, 'the bump of the authority, and the authority itself: the address that belongs to these ten bytes and this program') + four('A', h.AUTH, h.b58(h.AUTH))
    t += n('DEPOSIT', C['deposit'], 'the account\'s own deposit') + n('FEE_LP', C['fee_liquidity'], 'the fees in ten-thousandths: liquidity, project, creator') + n('FEE_PROJECT', C['fee_project']) + n('FEE_CREATOR', C['fee_creator'])
    t += four('P', h.un58(C['project']), 'the one address that gets the project\'s fee: ' + C['project']) + n('LOCKED', C['locked_shares'], 'so many shares are never given out') + n('RENT0', C['rent_empty_account'], 'an account without data needs so many lamports to stay') + n('TENK', 10000, 'fees are counted in ten-thousandths')
    t += four('C', h.TOKEN, 'the classic Token program') + four('K', h.TOKEN22, 'Token-2022')
    assert min(C['fee_liquidity'], C['fee_project'], C['fee_creator']) >= 0 and C['fee_liquidity'] + C['fee_project'] + C['fee_creator'] < 1000, 'fees out of range'
    return t
def join(compiled, out):
    f = open(compiled, 'rb').read(); size = struct.unpack_from('<Q', f, 96)[0]; code = f[120:120 + size]; assert f[:4] == b'\x7fELF' and struct.unpack_from('<Q', f, 72)[0] == 120 and size % 8 == 0
    a = h.program(); a.labels[h.START] = -(size // 8); hand = a.bytes(); at = size // 8
    so = h.elf(h.ro, code + hand, at); open(out + '.so', 'wb').write(so)
    open(out + '.lst', 'w', encoding='utf8', newline='\n').write(f'the file\'s instructions 0 to {at - 1}: open, add, remove, fees, by the compiler from program/src/Swap.antt. It starts at {at}, which is number 0 here:\n' + re.sub(r'(?m)^the first instruction of the compiler\'s part:\n', '', a.listing()))
    print(f'{os.path.basename(out)}.so {len(so)} bytes, {at} + {len(hand) // 8} instructions, starts at {at}, sha256 {hashlib.sha256(so).hexdigest()}')
    print(f'program {C["program"]}, authority {h.b58(h.AUTH)}, bump {h.BUMP}')
if sys.argv[1] == 'config': sys.stdout.reconfigure(encoding='utf8', newline='\n'); sys.stdout.write(config())
else: join(sys.argv[2], sys.argv[3])
