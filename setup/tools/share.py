"""[R3G2] Interpreted share of a run from ORACLE_FNPROF's <path>.hist.tsv (pc samples ins) and the spans of the compiled functions
(rc3cold_rec RC3REC_SPANS: 'entry end' hex per line). usage: python -I share.py HIST.tsv SPANS.txt"""
import bisect
import sys

spans = sorted(tuple(int(x, 16) for x in l.split()) for l in open(sys.argv[2]) if l.strip())
los = [s[0] for s in spans]
tot = {'compiled': 0, 'interp boot': 0, 'unpacker 0x800000..': 0, 'other': 0}
top = {}
for l in open(sys.argv[1]):
    p = l.split()
    if len(p) < 3 or not p[0][0].isalnum():
        continue
    try:
        pc, ins = int(p[0], 16), int(p[2])
    except ValueError:
        continue
    i = bisect.bisect_right(los, pc) - 1
    if i >= 0 and spans[i][0] <= pc < spans[i][1]:
        k = 'compiled'
    elif 0x800000 <= pc < 0x900000:
        k = 'unpacker 0x800000..'
    elif 0x100000 <= pc < 0x700000:
        k = 'interp boot'
        top[pc] = top.get(pc, 0) + ins
    else:
        k = 'other'
    tot[k] += ins
n = sum(tot.values()) or 1
for k, v in tot.items():
    print('%-22s %12d  %5.2f %%' % (k, v, 100.0 * v / n))
b = tot['compiled'] + tot['interp boot'] or 1
print('boot program only: interpreted %.2f %%' % (100.0 * tot['interp boot'] / b))
for pc, v in sorted(top.items(), key=lambda kv: -kv[1])[:15]:
    print('  interp pc %06x %10d' % (pc, v))
