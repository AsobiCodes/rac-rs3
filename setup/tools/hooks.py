"""Functions our own code names (hooks, tests, tables): hooks.py SRC GEN SAME LEVEL OUT   A hook runs only at the entry of a COMPILED function, so these must be in every list.
Every hex number in src/rac3 (and the engine, the oracle) that is the entry of a function in the boot program or in ANY level counts; a level function counts
for LEVEL when LEVEL holds the same code (template) somewhere. Too many is harmless, one too few is a hook that silently never runs."""
import pickle, re, sys
from pathlib import Path
src, gen, same, lev, out = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3], int(sys.argv[4]), sys.argv[5]
num = set()
for d in ('rac-rs/src/rac3',) if sys.argv[6:] == ['direct'] else ('rac-rs/src/rac3', 'rac-rs/src/engine', 'runtime/oracle/src'):
    for f in (src / d).rglob('*.rs'):
        for x in re.findall(r'0x([0-9a-fA-F_]{5,10})\b', f.read_text(encoding='utf-8', errors='replace')): num.add(int(x.replace('_', '') or '0', 16))
T = pickle.load(open(same, 'rb'))   # template -> [(level, entry)]
at = {}
for t, l in T.items():
    for x, e in l: at.setdefault(e, set()).add(t)
ent = {int(m, 16) for d in (gen / 'rec').iterdir() if re.match(r'r3boot|r3l%d_' % lev, d.name) for m in re.findall(r'\npub fn \w*?([0-9a-f]{5,8})\b', (d / 'src/lib.rs').read_text(encoding='utf-8'))}
direct = num & ent; twins = {e for n in num for t in at.get(n, ()) for x, e in T[t] if x == lev} & ent
if sys.argv[6:] == ['direct']: twins = set()
Path(out).write_text(''.join('%x\n' % e for e in sorted(direct | twins))); print('%d numbers, %d functions here, named %d, twins of named ones %d, together %d' % (len(num), len(ent), len(direct), len(twins - direct), len(direct | twins)))
