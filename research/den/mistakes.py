#!/usr/bin/env python3
# mistakes.py [numbers]: would the proof notice a mistake in the program?
#
# This script puts the mistakes of mistakes.json into a copy of the program, one at a time, and checks all proofs against it. The check has to fail
# every time. Where only a step of a proof stumbled over a mistake, and not a statement, the entry repairs this step too. So it's the statement that
# has to refuse it.
#
# A check that fails shows that this mistake isn't covered by what we claim. It doesn't show that the claims are complete: for that, read them.
# It needs the same things in deps/ as check.sh. Each mistake takes about 15 seconds, all of them more than half an hour.
import json, os, re, shutil, subprocess, sys, tempfile
here = os.path.dirname(os.path.abspath(__file__)); antt = os.environ.get('ANTT', here + '/deps/rattle-src/antt/target/release/antt')
todo = [{'mistake': 'none: the real program', 'changes': []}] + json.load(open(here + '/mistakes.json', encoding='utf-8'))
only = [int(a) for a in sys.argv[1:]]; wrong = 0
for n, m in enumerate(todo):
    if only and n not in only: continue
    with tempfile.TemporaryDirectory() as tmp:
        for d in ('program', 'proof'): shutil.copytree(f'{here}/{d}', f'{tmp}/{d}')
        os.symlink(here + '/deps', tmp + '/deps')
        for c in m['changes']:
            s = open(f"{tmp}/{c['file']}", encoding='utf-8').read(); times = c.get('times', 1)
            if s.count(c['old']) != times: sys.exit(f"{n}: the place for this mistake isn't in {c['file']} {times} time(s)")
            open(f"{tmp}/{c['file']}", 'w', encoding='utf-8').write(s.replace(c['old'], c['new']))
        r = subprocess.run([antt, 'check', '--no-cache', '.'], cwd=tmp + '/proof', stdin=subprocess.DEVNULL, capture_output=True, text=True, env={**os.environ, 'ANTT_CACHE_DIR': tmp + '/cache'})
    where = sorted({f'{a}.antt: {b}' for a, b in re.findall(r'^(?:\./)?src/(\w+)\.antt:\d+:\d+: (?!warning)\w+: in `([\w-]+)`', r.stdout + r.stderr, re.M)})
    fine = (r.returncode == 0) == (n == 0); wrong += not fine
    print(n, m['mistake'], '->', 'accepted' if r.returncode == 0 else 'refused' + (' (' + ', '.join(where[:3]) + (', ...' if len(where) > 3 else '') + ')' if where else ''), '' if fine else '   <-- THIS IS WRONG', flush=True)
sys.exit(wrong != 0)
