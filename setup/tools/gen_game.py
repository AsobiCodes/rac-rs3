"""PS2 code of the player's own disc -> Rust source: gen_game.py ISO OUT RUNTIME [--jobs N]
RUNTIME = folder with src/rc3/stubs.txt and the interface crate core. A finished level leaves OUT/state/<level>.ok, so a second run goes on."""
import argparse, os, re, shutil, subprocess as sp, sys, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
HERE = Path(__file__).resolve().parent
LEVELS = (*range(1, 15), *range(16, 25), *range(26, 37), 39)
def main():
    ap = argparse.ArgumentParser(); ap.add_argument('iso'); ap.add_argument('out', type=Path); ap.add_argument('runtime', type=Path)
    ap.add_argument('--jobs', type=int, default=2); ap.add_argument('--levels', default=''); ap.add_argument('--hot', default=''); ap.add_argument('--hotdir', default=''); ap.add_argument('--chunk', default='24000'); ap.add_argument('--no-share', action='store_true')
    a = ap.parse_args(); out = a.out.resolve(); st = out / 'state'; st.mkdir(parents=True, exist_ok=True)
    levels = [int(x) for x in a.levels.split(',')] if a.levels else list(LEVELS)
    gen = [sys.executable, '-I', '-X', 'utf8', str(HERE / 'recgen_iso.py')]
    common = ['--iso', a.iso, '--out', str(out), '--oracle', str(a.runtime), '--stubs', str(a.runtime / 'src/rc3/stubs.txt'), '--no-comments', '--compact',
              '--shared-slow', '--outline-mem', '--direct-mem', '--vu-guard', '--skin-ff', '--ee-opt', 'turbo']
    total = len(levels) + 3; n = 0
    def run(name, cmd):
        ok = st / (name + '.ok')
        if ok.exists(): return
        with open(st / (name + '.log'), 'wb') as f:
            rc = sp.run([str(c) for c in cmd], stdout=f, stderr=sp.STDOUT, stdin=sp.DEVNULL, creationflags=getattr(sp, 'CREATE_NO_WINDOW', 0)).returncode
        if rc: sys.exit('ERROR: The game code could not be read from the disc image (%s, see %s).\n%s' % (name, st / (name + '.log'), (st / (name + '.log')).read_bytes()[-1500:].decode('utf-8', 'replace')))
        ok.touch()
    def hot(l):   # the list of one map; no list = all its functions
        f = Path(a.hotdir) / ('boot.txt' if l < 0 else '%02d.txt' % l) if a.hotdir else a.hot
        return ['--only', str(f)] if f and Path(f).is_file() else []
    def tick():
        nonlocal n; n += 1; print('progress %d/%d' % (n, total), flush=True)
    bounds = st / 'boot.tsv'
    run('boot', [*gen, *common, '--level', '-1', '--bounds', HERE / 'rc3_fn_bounds.tsv', '--trim-ends', '--hole-chunk', '300', '--runtime-entry', '0x13dbe4', '--dump-bounds', bounds, *hot(-1), *(['--chunk', a.chunk] if a.hot or a.hotdir else [])]); tick()
    def one(l):
        run('level%d' % l, [*gen, *common, '--level', l, '--keep-boot', '--bounds', bounds, '--chunk', a.chunk, *hot(l)]); tick()
    with ThreadPoolExecutor(a.jobs) as p: list(p.map(one, levels))
    if not a.no_share: run('share', [sys.executable, '-I', '-X', 'utf8', HERE / 'share_iso.py', '--rec', out / 'rec', '--min-insns', '12', '--chunk', '6000',   # pieces of about 20 s; the same functions in fewer pieces (24000, up to 0.6.0) make libraries that do the same, so the word in install.py stays
                   '--jobs', a.jobs, '--first', ','.join(map(str, levels[:4]))]); tick()
    run('blocks', [sys.executable, '-I', '-X', 'utf8', '-B', HERE / 'blocks.py', out / 'rec', a.jobs])
    run('facade', [*gen, '--facade-only', '--out', out, '--oracle', a.runtime]); tick()
if __name__ == '__main__': main()
