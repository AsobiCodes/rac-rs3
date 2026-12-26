"""dev: the lists of all maps from all profile runs. hot_all.py SRC GEN SAME RUNS OUT [--pct 99.9]   writes OUT/NN.txt and OUT/boot.txt
A function counts with its largest share of the work in any run of its own map, or of another map that holds the same code. Always in: hooked functions
(hooks.py) and loop heads with a fast path of ours. Left to the interpreter: what no run used, and giants (> 10 s to compile) with under 0.1 % of the work."""
import argparse, bisect, collections, os, pickle, re, subprocess, sys
from pathlib import Path
ap = argparse.ArgumentParser(); [ap.add_argument(x, type=Path) for x in ('src', 'gen', 'same', 'runs', 'out')]; ap.add_argument('--pct', type=float, default=99.9); ap.add_argument('--hooks', type=Path, help='lines of ORACLE_HOOK_LIST: level, kind, name, entry, end'); a = ap.parse_args()
LEV = [*range(1, 15), *range(16, 25), *range(26, 37), 39]; T = pickle.load(open(a.same, 'rb')); a.out.mkdir(exist_ok=True); tm = {(x, e): t for t, l in T.items() for x, e in l}
TB = {}   # a shared function is only a wrapper: its real size is that of the common body
for d in (a.gen / 'rec').glob('r3sh_*'):
    for b in re.split(r'\n(?=pub fn )', (d / 'src/lib.rs').read_text(encoding='utf-8'))[1:]:
        m = re.match(r'pub fn (t_\d+)', b)
        if m: TB[m[1]] = (len(re.findall(r'^0x\w+ => \{', b, re.M)), len(b))
def scan(pat):   # entry -> (cost, instructions, must)
    r = {}
    for d in (a.gen / 'rec').iterdir():
        if not re.match(pat, d.name): continue
        for b in re.split(r'\n(?=pub fn )', (d / 'src/lib.rs').read_text(encoding='utf-8'))[1:]:
            m = re.match(r'pub fn \w*?([0-9a-f]{5,8})\b', b)
            if m: n = len(re.findall(r'^0x\w+ => \{', b, re.M)); k = len(b); w = re.search(r'rec_r3sh_\d+::(t_\d+)\(', b[:400]); n, k = TB.get(w[1], (n, k)) if w else (n, k); r[int(m[1], 16)] = (4e-5 * n * n + k / 6e4, bool(re.search(r'c\.ff\(|_ff\(', b)))
    return r
boot = scan(r'r3booth?_'); F = {l: scan(r'r3l%d_' % l) for l in LEV}; own = collections.defaultdict(dict); tw = {}; bt = {}; seen = collections.Counter()
for d in sorted(a.runs.iterdir()):
    if not (d / 'fn.hist.tsv').exists() or not (d / 'err.txt').exists(): continue
    lv = set(re.findall(r'(?:loading|running) level (\d+)', (d / 'err.txt').read_text(errors='replace')))
    if len(lv) != 1 or int(next(iter(lv))) not in F: print('left out', d.name, sorted(lv)); continue
    l = int(lv.pop()); es = sorted([*boot, *F[l]]); c = collections.Counter(); seen[l] += 1
    for ln in open(d / 'fn.hist.tsv'):
        p = ln.split()
        if len(p) > 2 and re.match(r'^[0-9a-f]+$', p[0]): i = bisect.bisect(es, int(p[0], 16)) - 1; i >= 0 and c.update({es[i]: int(p[2])})
    t = sum(c.values()) or 1
    for e, n in c.items():
        if e in F[l]:
            own[l][e] = max(own[l].get(e, 0), n / t); k = tm.get((l, e))
            if k: tw[k] = max(tw.get(k, 0), n / t)
        else: bt[e] = max(bt.get(e, 0), n / t)
def pick(share, costs, must):
    t = sum(share.values()) or 1; c = 0; s = set(must)
    for e, n in sorted(share.items(), key=lambda x: -x[1] / costs[x[0]][0]):
        if c / t * 100 >= a.pct: break
        if costs[e][0] > 10 and n < 0.001: c += n; continue   # counted, or the tail would be searched for a replacement
        s.add(e); c += n
    return s
NOT = {(13, 0x4d5e38)}   # named in our sources for ANOTHER map (22), looked at by hand; a giant here
allb = set(); EX = None
SIG = {(l, int(m[1].replace('_', ''), 16)) for f in (a.src / 'rac-rs/src/rac3').rglob('*.rs') for m in re.finditer(r'0x([0-9a-fA-F_]{5,8})\s*,\s*0x[0-9a-fA-F]{1,5}\s*,\s*0x[0-9a-fA-F_]{12,20}', f.read_text(encoding='utf-8')) for l in LEV} if a.hooks else ()   # address, length, checksum = a hook of ours
if a.hooks:   # the exe's own list, carried to every map that holds the same code; besides it the addresses our sources name for this very map
    EX = {(int(p[0]), int(p[3], 16)) for p in (x.split('\t') for x in a.hooks.read_text().splitlines()) if len(p) > 3}; ET = {tm[k] for k in EX if k in tm}
for l in LEV:
    sh = {e: max(own[l].get(e, 0), tw.get(tm.get((l, e)), 0)) for e in F[l]}; sh = {e: n for e, n in sh.items() if n}
    h = a.out / 'h.tmp'; subprocess.run([sys.executable, '-I', '-B', str(Path(__file__).with_name('hooks.py')), str(a.src), str(a.gen), str(a.same), str(l), str(h), *(['direct'] if EX is not None else [])], check=True, stdout=subprocess.DEVNULL); hk = {int(x, 16) for x in h.read_text().split()} - {e for x, e in NOT if x == l}; h.unlink()
    if EX is not None: hk |= {e for x, e in EX if x == l or e in boot} | {e for t in ET for x, e in T[t] if x == l}
    for e in hk: e in F[l] and F[l][e][0] > 10 and print('   giant only because our sources name it: map %02d %x, %.0f units' % (l, e, F[l][e][0]))
    if EX is not None: hk = {e for e in hk if e in boot or e in F[l] and (F[l][e][0] <= 10 or (l, e) in SIG)}; print('   named %d functions, %.0f units; used in runs %d, %.0f units' % (len(hk), sum(F[l][e][0] for e in hk if e in F[l]), len(sh), sum(F[l][e][0] for e in sh)))
    s = pick(sh, F[l], {e for e in hk if e in F[l]} | {e for e, x in F[l].items() if x[1]}); allb |= {e for e in hk if e in boot}
    (a.out / ('%02d.txt' % l)).write_text(''.join('%x\n' % e for e in sorted(s))); print('map %02d: %d runs, %d of %d functions, compile units %.0f of %.0f' % (l, seen[l], len(s), len(F[l]), sum(F[l][e][0] for e in s), sum(x[0] for x in F[l].values())), flush=True)
s = pick(bt, boot, allb | {e for e, x in boot.items() if x[1]}); (a.out / 'boot.txt').write_text(''.join('%x\n' % e for e in sorted(s))); print('boot: %d of %d functions, units %.0f' % (len(s), len(boot), sum(boot[e][0] for e in s)))
