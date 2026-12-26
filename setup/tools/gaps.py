"""Interpreted instructions per GAP between compiled functions (which uncompiled code is hot).
Usage: python -I gaps.py PROF.hist.tsv SPANS.txt [top]"""
import sys, bisect
hist, spans = sys.argv[1], sys.argv[2]
top = int(sys.argv[3]) if len(sys.argv) > 3 else 25
sp = sorted(tuple(int(x, 16) for x in l.split()[:2]) for l in open(spans) if l.strip() and not l.startswith('#'))
starts = [s for s, _ in sp]
gaps = {}
tot = 0
for l in open(hist):
    if l.startswith('#'):
        continue
    p = l.split()
    pc = int(p[0], 16); ins = int(p[2])
    if not (0x100000 <= pc < 0x700000):
        continue
    tot += ins
    i = bisect.bisect_right(starts, pc) - 1
    if i >= 0 and pc < sp[i][1]:
        continue
    lo = sp[i][1] if i >= 0 else 0x100000
    hi = sp[i + 1][0] if i + 1 < len(sp) else 0x700000
    g = gaps.setdefault((lo, hi), [0, pc, pc])
    g[0] += ins; g[1] = min(g[1], pc); g[2] = max(g[2], pc)
it = sum(g[0] for g in gaps.values())
print('interpreted %d of %d = %.2f %%, %d gaps' % (it, tot, 100.0 * it / (tot or 1), len(gaps)))
for (lo, hi), g in sorted(gaps.items(), key=lambda kv: -kv[1][0])[:top]:
    print('gap %06x..%06x  hot %06x..%06x  %12d  %5.2f %%' % (lo, hi, g[1], g[2], g[0], 100.0 * g[0] / (tot or 1)))
