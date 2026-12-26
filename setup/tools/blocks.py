"""Every block of a big function becomes a function of its own (inlined again by the compiler)."""
import os, re
HEAD = re.compile(r'(?:pub )?fn (\w+)\((.*?)\) \{')
def one(x, least, attr):
    """x = the text of one function; a block is `'b: {` ... `}` on lines of their own, it uses only the function's parameters and leaves by `break 'b` or `return`"""
    if x.count("\n'b: {\n") < least: return x
    m = HEAD.match(x); par = m[2]; args = ', '.join(p.split(':')[0].strip() for p in par.split(', ') if re.match(r'\w+: ', p)); o = []; fns = []; b = None
    for l in x.split('\n'):
        if b is None:
            if l == "'b: {": b = []; d = 1
            else: o.append(l)
            continue
        d += l.count('{') - l.count('}')
        if d > 0: b.append(l); continue
        if l != '}': raise ValueError('a block that does not end alone on its line: ' + l[:200])
        s = '\n'.join(b); b = None
        if re.search(r"\breturn\b(?! *[;},\n])|\bcontinue\b|break '(?!b\b)|\bbreak\b(?! ')", s): raise ValueError('a block that leaves in another way: ' + s[:300])
        f = 'b_%s_%d' % (m[1], len(fns)); fns.append("%sfn %s(%s) -> bool {\n'b: {\n%s\n}\nfalse\n}" % (attr, f, par, re.sub(r'\breturn\b', 'return true', s)))
        o.append('if %s(%s) { return; }' % (f, args))
    if b is not None: raise ValueError('a block without an end')
    # without the word the shortened function counts as small, and every library would make its code again
    return '\n'.join(['#[inline(never)]'] + o + fns)
# The functions in which the game spends most of its time (about 60 % of it on every map measured), by the length of their retail code: they stay whole, cut they were 1 to 3 % slower.
WHOLE = {0x13b8, 0x18d8, 0xf3c, 0xcf8, 0xc08, 0x358, 0x330, 0xfc}
def split(t, least=16, attr=''):
    keep = {f for e, z, f in re.findall(r'Fn \{ entry: 0x(\w+), end: 0x(\w+),[^\n]*? f: (\w+) \}', t) if int(z, 16) - int(e, 16) in WHOLE}
    p = re.split(r'\n(?=(?:pub )?fn |(?:pub )?static |#\[)', t)
    return '\n'.join(one(x, least, attr) if (m := HEAD.match(x)) and m[1] not in keep else x for x in p)
def file(p):
    t = open(p, encoding='utf-8', newline='').read(); n = split(t, 16, '')
    if n != t:   # under another name first: a run that is stopped, or a full drive, never leaves half a file
        with open(p + '.new', 'w', encoding='utf-8', newline='') as f: f.write(n)
        os.replace(p + '.new', p)
if __name__ == '__main__':   # blocks.py REC JOBS
    import sys; from pathlib import Path; from multiprocessing import Pool
    with Pool(int(sys.argv[2])) as p: p.map(file, [str(x) for x in Path(sys.argv[1]).glob('*/src/lib.rs')], 4)
