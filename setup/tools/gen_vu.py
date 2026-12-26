"""VU programs of the player's own disc -> Rust source: gen_vu.py ISO OUT
The microcode lies in the boot program in pieces; the tables below say where (address in the unpacked boot program, length). SHA-1 of each
assembled program is checked. Programs of the other games get empty stubs (they never match)."""
import hashlib, os, re, struct, subprocess as sp, sys
from pathlib import Path
HERE = Path(__file__).resolve().parent; VU = HERE / 'vu'
VU1 = {   # each program exactly as long as the game uploads it: it matches whatever an older program left in the memory behind it, and no path in it leads there
    1: ('b4f1f799917c81366428d71b9363bb94185e2c03', [(0x110798, 0x800), (0x110fa0, 0x800), (0x1117a8, 0x800), (0x111fb0, 0x800), (0x1127b8, 0x800), (0x112fc0, 0x1b8)]),   # characters
    2: ('59d7a6d793383ee207500d45ae2dcb7ef13f9b24', [(0x108f38, 0x800), (0x109740, 0x800), (0x109f48, 0x800), (0x10a750, 0x800), (0x10af58, 0x3c8)]),
    3: ('d11612095be3c87fa88b42ea4757ba010fa7686d', [(0x103688, 0x800), (0x103e90, 0x800), (0x104698, 0x800), (0x104ea0, 0x800), (0x1056a8, 0x800), (0x105eb0, 0x800), (0x1066b8, 0x800), (0x106ec0, 0x260)]),
    4: ('fb1951e186c24b36faa7e6d4fc52989545b8bfcb', [(0x10b338, 0x800), (0x10bb40, 0x800), (0x10c348, 0x800), (0x10cb50, 0x800), (0x10d358, 0x800), (0x10db60, 0x800), (0x10e368, 0x800), (0x10eb70, 0x630)]),
    5: ('e9650da59278a42be2529281a3d0ed6c28a16e4d', [(0x101868, 0x800), (0x102070, 0x368)]),
    8: ('7d321495dc377ac9b3eda9f7c85bb2292e8d52aa', [(0x1023f8, 0x800), (0x102c00, 0x800), (0x103408, 0x268)]),
    9: ('3f4a2acd5f61846203122f739fb7230587f8a3f9', [(0x107138, 0x800), (0x107940, 0x800), (0x108148, 0x800), (0x108950, 0x5d0)]),
    12: ('d6d0c6a044375122f63917fa1e3c4687f17a2865', [(0x101158, 0x6f0)]),   # effects (sprites, smoke, sparks, trails)
    10: ('40af3159238ce68d324a21f48973bf2caa60174b', [(0x10f508, 0x800), (0x10fd10, 0x800), (0x110518, 0x260)]),   # water, dust clouds, lamp quads
    14: ('5185f05760e31a92660a6b5fb251388654cf848c', [(0x116078, 0x800), (0x116880, 0x6b0)]),   # lakes and seas
}
VU0 = {  # name: micro address, SHA-256, pieces
    'prog0': (0, '47ea7d1c2c42b850a770a7af39932ee552d423ec8f7bc5860186d0b3fa89dde6', [(0x100090, 0x800), (0x100898, 0x240)]),
    'prog1b': (0, '74100a181a9d45949f2166dea8aac6a0ac27df78cc3ed1a76d2f2419e0f85030', [(0x100af0, 0x648)]),
    'prog9hi_rc3': (0xc80, 'a4db1d4eed228eba9b248ce4a78f43cf9a29e90164feb16283883c9b023484c5', [(0x10f1b0, 0x300)]),
}
SKIN = (0x48a00000, 166, 0x2da18bf618c44afc)   # first word, words, FNV-1a 64 of the one-joint skinning loop
def boot(iso):
    src = (HERE / 'recgen_iso.py').read_text(encoding='utf-8'); g = {'__name__': 'x', '__file__': str(HERE / 'recgen_iso.py')}
    exec(compile(src[:src.index('ap = argparse.ArgumentParser')], 'recgen', 'exec'), g)   # its disc reader
    g['iso_check'](iso); return bytes(g['iso_build_image'](g['IsoDisc'](iso), -1)[0])
def stub(name):
    up = name.upper(); base = 'pub const BASE: usize = 0xc80;\n' if name == 'prog9hi' else ''
    return ('//! Not in this game: never matches.\n#![allow(dead_code)]\nuse crate::cpu::Cpu;\npub const NODES: usize = 0;\n%spub static %s: [u8; 0] = [];\npub fn entry_node(_pc: usize) -> Option<u32> { None }\n'
            'pub fn park_reg(_pc: usize) -> Option<usize> { None }\nimpl Cpu {\n    pub(crate) fn vu0_%s_run<const COV: bool>(&mut self, _n: u32) -> Result<(u64, u64, usize, bool), String> { Err("vu0_%s: no native code".into()) }\n}\n' % (base, up, name, name))
def main():
    iso, out = sys.argv[1], Path(sys.argv[2]).resolve() / 'vu'; st = out / 'stage'; st.mkdir(parents=True, exist_ok=True)
    if (out / 'complete').exists(): return
    ram = boot(iso); sys.path.insert(0, str(VU)); sys.dont_write_bytecode = True; import vu_disasm
    cut = lambda ps: b''.join(ram[a:a + n] for a, n in ps)
    def run(*c, **env): 
        r = sp.run([sys.executable, '-I', '-X', 'utf8', '-B', *map(str, c)], cwd=VU, env=dict(os.environ, **env), capture_output=True, text=True)
        if r.returncode: sys.exit('ERROR: The graphics code of the disc could not be translated (%s).\n%s' % (c[0].name, r.stderr[-1500:]))
    for n, (h, ps) in VU1.items():
        b = cut(ps)
        if hashlib.sha1(b).hexdigest() != h: sys.exit('ERROR: The graphics code on this disc is not the known one (%d).' % n)
        (st / ('prog%d.bin' % n)).write_bytes(b)
    run(VU / 'vu1gen.py', '--r3', '--progs', ','.join(map(str, VU1)), '--bins', st, '--profile', VU / 'vu1_entries.txt', '--out', out); print('progress 1/3', flush=True)
    for n, (base, h, ps) in VU0.items():
        b = cut(ps)
        if h and hashlib.sha256(b).hexdigest() != h: sys.exit('ERROR: The VU0 code on this disc is not the known one (%s).' % n)
        (st / (n + '.bin')).write_bytes(b); (st / (n + '.s')).write_text(vu_disasm.render(b, base)[0], encoding='utf-8', newline='\n')
        run(VU / ('r3/vu0gen.py' if n == 'prog9hi_rc3' else 'vu0gen.py'), out / ('vu0_%s.rs' % n), VU_BINS=str(st), VU0_PROG=n)
    for n in ('prog1', 'prog9hi'): (out / ('vu0_%s.rs' % n)).write_text(stub(n), encoding='utf-8', newline='\n')
    print('progress 2/3', flush=True); at = None
    for i in range(0x100000, 0x3f2798, 4):
        if ram[i:i + 4] == struct.pack('<I', SKIN[0]):
            h = 0xcbf29ce484222325
            for w in struct.unpack_from('<%dI' % SKIN[1], ram, i): h = ((h ^ w) * 0x100000001b3) & (2**64 - 1)
            if h == SKIN[2]: at = i; break
    if at is None: sys.exit('ERROR: The skinning loop was not found on this disc.')
    (st / 'loop.bin').write_bytes(bytes(0x694) + ram[at:at + 4 * SKIN[1]]); print('skinning loop at %#x' % at)
    run(VU / 'skinff_ee.py', '--stub', out / 'skinff_ee.rs'); run(VU / 'skinff_ee.py', st / 'loop.bin', '0', out / 'skinff_ee_rc2.rs', 'rc2'); run(VU / 'skinff_gen.py', out / 'vu0_prog0.rs', out / 'skinff_vu.rs')
    (out / 'complete').touch(); print('progress 3/3', flush=True)
main()
