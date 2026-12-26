"""Compiles generated parts with rustc alone (no cargo, no crates.io) and links them to one library.
A part whose source, flags and compiler are unchanged is not compiled again, so a stopped run goes on. The number of compilers at work follows
the free memory. Library use: build(...); dev use: build_parts.py bench GEN TOOLCHAIN WORK [levels]"""
import ctypes, hashlib, json, os, re, subprocess as sp, sys, threading, time
from pathlib import Path
TARGET = 'x86_64-pc-windows-gnullvm'
K = ctypes.windll.kernel32
class M(ctypes.Structure):
    _fields_ = [('n', ctypes.c_ulong), ('load', ctypes.c_ulong)] + [(x, ctypes.c_ulonglong) for x in ('total', 'free', 'pt', 'pf', 'vt', 'vf', 'ex')]
def free_gb():
    m = M(); m.n = ctypes.sizeof(M); K.GlobalMemoryStatusEx(ctypes.byref(m)); return min(m.free, m.pf) / 2**30
class PMC(ctypes.Structure):
    _fields_ = [('cb', ctypes.c_ulong), ('pf', ctypes.c_ulong)] + [(x, ctypes.c_size_t) for x in ('pws', 'ws', 'a', 'b', 'c', 'd', 'pu', 'ppu')]
def peak(p):
    c = PMC(); c.cb = ctypes.sizeof(c); ctypes.windll.psapi.GetProcessMemoryInfo(ctypes.c_void_p(int(p._handle)), ctypes.byref(c), c.cb); return c.ppu / 2**30
def now(p):   # what a compiler at work has taken so far
    c = PMC(); c.cb = ctypes.sizeof(c); ctypes.windll.psapi.GetProcessMemoryInfo(ctypes.c_void_p(int(p._handle)), ctypes.byref(c), c.cb); return c.pu / 2**30
def cpu(p):
    t = [ctypes.c_ulonglong() for _ in range(4)]; K.GetProcessTimes(ctypes.c_void_p(int(p._handle)), *map(ctypes.byref, t)); return (t[2].value + t[3].value) / 1e7
class PE(ctypes.Structure):
    _fields_ = [('size', ctypes.c_ulong), ('use', ctypes.c_ulong), ('pid', ctypes.c_ulong), ('heap', ctypes.c_void_p), ('mod', ctypes.c_ulong), ('threads', ctypes.c_ulong), ('parent', ctypes.c_ulong), ('pri', ctypes.c_long), ('flags', ctypes.c_ulong), ('name', ctypes.c_wchar * 260)]
SHARE = {'game': 1 / 3, 'prepare': 1 / 2}   # of the processors, while somebody plays / while the game prepares its shaders for the first start; both leave the compilers behind in priority
def place(u):
    """(priority, processors) for work beside u (user()). A low priority alone is not enough: two threads share one core, and a compiler on the other half of the
    game's core slowed the game to about half its speed (6 cores). So the last cores are ours, the rest is free for the game."""
    me, all_ = ctypes.c_size_t(), ctypes.c_size_t(); K.GetProcessAffinityMask(ctypes.c_void_p(-1), ctypes.byref(me), ctypes.byref(all_)); m = me.value
    if u and m: c = [i for i in range(64) if m >> i & 1]; m = sum(1 << i for i in c[-ours(u, len(c)):])
    return 0x40 if u else 0x4000, m
def calm(h, u):
    p, m = place(u); h = ctypes.c_void_p(int(h))
    if m: K.SetProcessAffinityMask(h, ctypes.c_size_t(m))
    K.SetPriorityClass(h, p)
def ours(u, n):   # an even number: both halves of a core on the same side
    return min(n, max(2, int(n * SHARE[u]) // 2 * 2))
GAME = 'rac3-play.exe'
def about(pid):   # (path, command line) of a process, None where Windows does not say
    K.OpenProcess.restype = ctypes.c_void_p; h = ctypes.c_void_p(K.OpenProcess(0x1000, 0, pid))
    if not h: return None, None
    try:
        b = ctypes.create_unicode_buffer(1024); n = ctypes.c_ulong(1024); path = b.value if K.QueryFullProcessImageNameW(h, 0, b, ctypes.byref(n)) else None; line = None
        raw = ctypes.create_string_buffer(70000); n = ctypes.c_ulong()
        if ctypes.windll.ntdll.NtQueryInformationProcess(h, 60, raw, len(raw), ctypes.byref(n)) == 0:   # 60 = the command line: length in bytes, then a pointer to the text (it lies in raw)
            line = ctypes.wstring_at(ctypes.c_void_p.from_buffer(raw, ctypes.sizeof(ctypes.c_void_p)).value, ctypes.c_ushort.from_buffer(raw).value // 2)
        return path, line
    finally: K.CloseHandle(h)
def kind(path, line, root):
    """what one running game means for us: 'game' = somebody plays, 'prepare' = the launcher's --prepare, None = a game of another folder. In doubt: somebody plays"""
    if path and root:   # an update works in a folder inside the game's folder, so every folder above counts as well
        d = os.path.normcase(os.path.dirname(os.path.abspath(path)))
        if d not in [os.path.normcase(str(x)) for x in (Path(root).resolve(), *Path(root).resolve().parents)]: return None
    return 'prepare' if line and re.search(r'(?:^|\s)--prepare(?:\s|$)', line) else 'game'
_seen = {}
def user(root=None):   # who else needs the processors: 'game', 'prepare' or None; looked up every 2 s at most
    if time.time() - _seen.get(root, (0, None))[0] > 2:
        K.CreateToolhelp32Snapshot.restype = ctypes.c_void_p; h = ctypes.c_void_p(K.CreateToolhelp32Snapshot(2, 0)); e = PE(); e.size = ctypes.sizeof(PE); r = set(); ok = K.Process32FirstW(h, ctypes.byref(e))
        while ok:
            if e.name.lower() == GAME: r.add(kind(*about(e.pid), root))
            ok = K.Process32NextW(h, ctypes.byref(e))
        K.CloseHandle(h); _seen[root] = (time.time(), 'game' if 'game' in r else 'prepare' if 'prepare' in r else None)
    return _seen[root][1]
try: SECONDS = {n: int(v) for n, v in map(str.split, Path(__file__).with_name('seconds.txt').read_text().splitlines())}
except (OSError, ValueError): SECONDS = {}
class Stopped(Exception): pass   # somebody else's fault ended the whole installation
class Broken(SystemExit): pass   # a piece could not be compiled or linked, or pieces are missing: may come from damaged work of an earlier run
def plain(l):   # the compiler's own readable text out of its JSON line
    try: return json.loads(l)['rendered']
    except (ValueError, KeyError, TypeError): return l
class Builder:
    dead = False; procs = ()
    def __init__(s, tc, out, opt=3, jobs=5, keep=2.0, low=True, flags=(), stop=lambda: False, polite=True, root=None):
        s.every = {}; s.later = []; s.low = low; s.takes = {}; s.costs = {}; s.texts = {}; s.first = set(); s.prep = threading.Lock()   # later: pieces of the next libraries in the order they are begun; takes: what the compilers at work will need: name -> [GB, process]
        s.stop = stop; s.polite = polite; s.root = root; s.was = None; s.keys = {}; s.fly = set(); s.th = []; s.procs = set()   # polite: fewer and idle compilers while the game of the folder root is open
        s.rustc = Path(tc) / 'bin/rustc.exe'; s.out = Path(out); s.out.mkdir(parents=True, exist_ok=True); s.opt = opt; s.jobs = jobs; s.keep = keep
        s.env = {k: v for k, v in os.environ.items() if not re.match(r'(RUST|CARGO)', k, re.I)}
        s.env['PATH'] = os.pathsep.join([str(Path(tc) / 'bin'), str(Path(tc) / 'lib/rustlib/x86_64-pc-windows-gnu/bin'), s.env['PATH']])
        s.flags = ['--target', TARGET, '-Copt-level=%s' % opt, '-Ccodegen-units=1', '-Cembed-bitcode=no', '-Clinker=rust-lld', '-Clinker-flavor=ld.lld', '-Clink-self-contained=yes',
                   '-Ctarget-feature=+crt-static', '-L', 'dependency=' + str(s.out), '--cap-lints=allow', '--error-format=json', '--json=artifacts', '-Cllvm-args=-grow-region-complexity-budget=1000', *flags]
        s.stat = {}; s.cond = threading.Condition(threading.RLock()); s.meta = set(); s.done = set(); s.run = 0; s.err = None
        s.ver = sp.run([str(s.rustc), '-vV'], capture_output=True, text=True, env=s.env, creationflags=sp.CREATE_NO_WINDOW).stdout
    def key(s, src, deps, extra):
        h = hashlib.sha256(json.dumps([s.ver, s.flags[:9], extra, sorted(s.keys[d] for d in deps)]).encode()); files = [Path(src)] if Path(src).name != 'lib.rs' or '\\rec\\' in str(src) else sorted(Path(src).parent.rglob('*.rs'))
        for f in files:   # the code read from the disc stays as it is while a builder lives
            if '\\rec\\' not in str(f): h.update(f.read_bytes()); continue
            if f not in s.texts:
                b = f.read_bytes(); s.texts[f] = hashlib.sha256(b).digest(), len(b)
                s.costs[str(f)] = s.weigh(b.decode('utf-8'), f)
            h.update(s.texts[f][0])
        return h.hexdigest()
    def need(s, name, src):
        """GB a compiler takes at its highest. Measured over all 588 pieces: 0.16 + 0.1 per MB of text, half of them below 0.21, nine of ten below 0.37, the highest 0.78;
        what one takes above this comes out of `keep`."""
        t = s.texts.get(Path(src)); return 0.25 + 0.17 * t[1] / 1e6 if t else 0.65 if name == 'ee_oracle' else 0.35
    def one(s, name, src, deps, edition, kind, extra, env):
        f = s.out / ('lib%s.rlib' % name if kind == 'rlib' else name + '.dll'); mark = s.out / (name + '.key')
        k = s.keys[name]
        made = lambda p: p.is_file() and p.stat().st_size > 0
        if made(f) and (kind != 'rlib' or made(f.with_suffix('.rmeta'))) and mark.exists() and mark.read_text() == k:   # a piece that uses this one reads its .rmeta
            with s.cond: s.meta.add(name); s.done.add(name); s.fly.discard(name); s.run -= 1; s.cond.notify_all()
            return
        if mark.exists(): mark.unlink()
        cmd = [str(s.rustc), '--crate-name', name, '--edition', edition, '--crate-type', kind, str(src), '--emit=metadata,link' if kind == 'rlib' else '--emit=link', '--out-dir', str(s.out), *s.flags, *extra]
        if kind == 'rlib': cmd += ['-Cmetadata=' + name]
        for d in deps: cmd += ['--extern', '%s=%s' % (d, s.out / ('lib%s.%s' % (d, 'rmeta' if kind == 'rlib' else 'rlib')))]
        rsp = s.out / (name + '.args'); rsp.write_text('\n'.join(cmd[1:]), encoding='utf-8'); t = time.time()
        p = sp.Popen([cmd[0], '@' + str(rsp)], stdin=sp.DEVNULL, stdout=sp.DEVNULL, stderr=sp.PIPE, env=dict(s.env, **env), creationflags=sp.CREATE_NO_WINDOW | (sp.IDLE_PRIORITY_CLASS if s.polite and user(s.root) else 0 if name in s.first else sp.BELOW_NORMAL_PRIORITY_CLASS), text=True, encoding='utf-8', errors='replace'); msg = []
        with s.cond:
            s.procs.add(p); u = s.was; s.takes.setdefault(name, [0.35, None])[1] = p
            if s.dead: p.kill()
        if u: calm(p._handle, u)
        for l in p.stderr:
            if '"artifact"' in l and '"metadata"' in l:
                with s.cond: s.meta.add(name); s.cond.notify_all()
            elif '"level":"error"' in l or not l.startswith('{'): msg.append(l)
        rc = p.wait(); s.stat[name] = (time.time() - t, cpu(p), peak(p))
        with s.cond:
            s.run -= 1; s.procs.discard(p)
            if rc: s.err = s.err or '%s: exit %d %s' % (name, rc, ''.join(map(plain, msg))[-2500:])
            else: mark.write_text(k); rsp.unlink(); s.meta.add(name); s.done.add(name); s.fly.discard(name)
            s.cond.notify_all()
    def cost(s, src):   # longest first
        if str(src) not in s.costs: s.costs[str(src)] = s.weigh(Path(src).read_text(encoding='utf-8'), src)
        return s.costs[str(src)]
    def weigh(s, t, src):   # the seconds measured once (seconds.txt, only a hint for the order), else text size, and the square of the blocks of its big functions
        n = 'rec_' + Path(src).parts[-3] if '\\rec\\' in str(src) else ''
        if n in SECONDS: return SECONDS[n]
        return 0.5 if SECONDS and len(t) < 2e6 else len(t) / 6e4 + 4e-5 * sum(len(re.findall(r'^0x\w+ => \{', b, re.M)) ** 2 for b in re.split(r'\n(?=pub fn )', t))
    def limit(s):   # how many compilers may work now
        u = user(s.root) if s.polite else None
        if u != s.was:   # those at work make room at once, or take everything again
            s.was = u
            with s.cond: l = list(s.procs)
            for p in l: calm(p._handle, u)
        return u, min(s.jobs, ours(u, os.cpu_count() or 4)) if u else s.jobs
    def room(s, n):   # is there memory for one more, with what those at work have not taken yet?
        with s.cond: owed = sum(max(0, g - (now(p) if p else 0)) for g, p in s.takes.values())
        return free_gb() - owed >= s.keep + s.need(n, s.every[n][0])
    def offer(s, parts):
        """Pieces of a further library (parts as in build): begun only while nothing of the library being built can be begun, those offered first come first. They may still be
        at work when build() returns; the next build() takes them over, close() waits for them."""
        with s.prep:
            new = {n: p for n, p in parts.items() if n not in s.every and p[3] == 'rlib'}
            for n, (src, deps, ed, kind, ex, env) in new.items(): s.keys[n] = s.key(src, deps, [ed, kind, ex, sorted(env.items())])
            l = sorted(new, key=lambda n: -s.cost(new[n][0]))
            with s.cond: s.every.update(new); s.later += l; s.cond.notify_all()
    def end(s):   # ends the compilers at work
        with s.cond:
            s.dead = True
            for p in s.procs: p.kill()
        for x in s.th: x.join()
        s.th = []
    def close(s):   # waits for the pieces that were begun ahead; after a fault nobody needs them
        if s.err or s.stop(): s.end()
        for x in s.th: x.join()
        s.th = []
        if s.err and not s.stop(): raise Broken('The game code could not be compiled. ' + s.err)
    def build(s, parts, say=print, low=True):
        """parts: name -> (source, [deps], edition, kind, extra flags, environment), in a possible order. low: below the normal priority"""
        every = s.every
        with s.prep:
            for n, p in parts.items():
                src, deps, ed, kind, ex, env = p; k = s.key(src, deps, [ed, kind, ex, sorted(env.items())])
                with s.cond:
                    if n not in s.fly and s.keys.get(n) != k: s.meta.discard(n); s.done.discard(n)
                    s.keys[n] = k; every[n] = p
            with s.cond:
                todo = [n for n in parts if n not in s.fly and n not in s.done]; s.later = [n for n in s.later if n not in parts]; s.first = set() if low else set(todo)
        todo.sort(key=lambda n: (every[n][3] != 'rlib', -s.cost(every[n][0])))
        t0 = time.time(); last = -1; told = 0; made = lambda: sum(n in s.done for n in parts); fit = lambda n: all(d in s.meta for d in every[n][1]) if every[n][3] == 'rlib' else made() == len(parts) - 1   # the link needs every part finished
        while made() < len(parts) and not s.err and not s.stop():
            u, most = s.limit(); n = None
            with s.cond:
                if s.run < most + (0 if u else 2): n = next((x for x in todo if fit(x)), None)   # two places more, so that the library being built does not wait behind the next ones
                if not n and s.run < most: n = next((x for x in s.later if fit(x)), None)
                if n and s.run >= (1 if u == 'game' else 2) and not s.room(n): n = None
                if n: (todo if n in todo else s.later).remove(n); s.run += 1; s.fly.add(n); s.takes[n] = [s.need(n, every[n][0]), None]
                else: s.cond.wait(0.3)
            if n: x = threading.Thread(target=s.piece, args=(n, *every[n])); x.start(); s.th.append(x)
            k = made()
            if k != last or time.time() - told > 5: last = k; told = time.time(); say('progress %d/%d %d' % (last, len(parts), told - t0))
        if s.stop() or s.err: s.close()
        if s.stop(): raise Stopped()
        s.th = [x for x in s.th if x.is_alive()]
        return time.time() - t0
    def piece(s, name, *a):
        try: s.one(name, *a)
        except Exception as e:   # a thread that ends without a word would leave the build waiting for ever
            with s.cond: s.err = s.err or '%s: %s' % (name, e); s.run -= 1
        with s.cond: s.fly.discard(name); s.takes.pop(name, None); s.cond.notify_all()
def gen_parts(gen, core, lib_rs, groups):
    order = re.findall(r'register\((rec_\w+)::FNS\)', (gen / 'game/src/lib.rs').read_text(encoding='utf-8')); top = [c for c in order if re.sub(r'_\w+$', '', c[4:]) in groups]; parts = {'ee_core': (core / 'src/lib.rs', [], '2021', 'rlib', [], {})}
    def add(c):
        if c in parts: return
        deps = [d.replace('-', '_') for d in re.findall(r'^([\w-]+) = \{ path', (gen / 'rec' / c[4:] / 'Cargo.toml').read_text(encoding='utf-8'), re.M)]
        for d in deps: add(d)
        parts[c] = (gen / 'rec' / c[4:] / 'src/lib.rs', deps, '2021', 'rlib', [], {})
    for g in groups:   # every crate of a wanted group is named, or the library would come out without this code and nobody would say so
        there = {p.name for p in (gen / 'rec').glob(g + '_*') if re.fullmatch(re.escape(g) + r'_\d+', p.name)}; named = {c[4:] for c in top if re.sub(r'_\w+$', '', c[4:]) == g}
        if not named or named != there: raise Broken('The game code read from the disc is not complete: %s, %d of %d parts are named' % (g, len(named & there), len(there | named)))
    for c in top: add(c)
    return parts, top
def bench():
    gen, tc, work = (Path(x).resolve() for x in sys.argv[2:5]); root = Path(__file__).resolve().parents[1]
    parts, top = gen_parts(gen, root / 'lib/runtime/core', None, tuple((sys.argv[7] if len(sys.argv) > 7 else 'r3boot,r3booth,r3l1').split(','))); sets = work / 'sets.rs'; work.mkdir(parents=True, exist_ok=True)
    sets.write_text('static DISC: [u8; 20] = [0; 20];\nstatic SETS: &[&[ee_core::rec::Fn]] = &[\n%s];\n' % ''.join('%s::FNS,\n' % c for c in top), encoding='utf-8')
    parts['rac3_game'] = (root / 'lib/game/src/lib.rs', [c for c in parts], '2024', 'cdylib', [], {'RAC3_GAME_SETS': str(sets)})
    jobs = int(sys.argv[6]) if len(sys.argv) > 6 else 5
    for opt, extra in [(o, []) for o in (sys.argv[5] if len(sys.argv) > 5 else '3,1,2,0').split(',')]:
        b = Builder(tc, work / ('o%s' % opt), opt, jobs=jobs, keep=1.0, flags=extra); t = b.build(parts, lambda s: None); r = b.stat
        with open(root / 'logs/bench.log', 'a') as f:
            s = 'opt %s: %d parts wall %.0f s (%d jobs), compile cpu %.0f s, longest %.0f s, peak one %.2f GB, link %.0f s, dll %.0f MB' % (opt, len(parts), t, jobs, sum(x[1] for x in r.values()), max(x[0] for n, x in r.items() if n != 'rac3_game'), max(x[2] for x in r.values()), r.get('rac3_game', (0,))[0], (b.out / 'rac3_game.dll').stat().st_size / 2**20)
            print(s, flush=True); f.write(s + '\n'); json.dump(r, open(b.out / 'stat.json', 'w'))
if __name__ == "__main__" and len(sys.argv) > 1 and sys.argv[1] == "bench": bench()
