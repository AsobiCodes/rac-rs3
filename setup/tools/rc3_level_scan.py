# [R3L] R&C3 level code images: list the sections of level K and where the code is (dev tool, reads the disc image).
# usage: python -I rc3_level_scan.py ISO K [RAMDUMP]
import struct, sys

SEC = 2048


def u32(b, o):
    return struct.unpack_from('<I', b, o)[0]


def rd(f, lba, n):
    f.seek(lba * SEC)
    return f.read(n)


def level_sections(f, k):
    hdr = rd(f, 1001, 526 * SEC)
    r = 0x7400 + 24 * k
    pairs = [(u32(hdr, r + 8 * i), u32(hdr, r + 8 * i + 4)) for i in range(3)]
    lba2, n2 = pairs[1]
    s = rd(f, lba2, SEC)
    assert u32(s, 0) == 0x60 and u32(s, 8) == k, (k, s[:16].hex())
    base, poff, psec = u32(s, 4), u32(s, 16), u32(s, 20)
    prim = rd(f, base + poff, psec * SEC)
    off, size = u32(prim, 0), u32(prim, 4)
    img = prim[off:off + size]
    assert img[:3] != b'WAD', 'compressed'
    out, p = [], 0
    while p + 16 <= len(img):
        d, sz, kd, ent = struct.unpack_from('<4I', img, p)
        if sz == 0 or not 0x100000 <= d < 0x2000000:
            break
        out.append((d, img[p + 16:p + 16 + sz], kd, ent))
        p += 16 + sz
    return out, (base, poff, psec, off, size, p)


def main():
    f = open(sys.argv[1], 'rb')
    k = int(sys.argv[2])
    secs, info = level_sections(f, k)
    print('level', k, 'info', [hex(x) for x in info])
    for d, b, kd, ent in secs:
        n = len(b) // 4
        w = struct.unpack_from('<%dI' % n, b)
        jr = [d + 4 * i for i, x in enumerate(w) if x == 0x03e00008]
        pro = [d + 4 * i for i, x in enumerate(w) if x >> 16 == 0x27bd and x & 0x8000]
        print('%08x..%08x kind %d entry %08x  jr_ra %d (%s..%s)  prologues %d' % (
            d, d + len(b), kd, ent, len(jr), hex(jr[0]) if jr else '-', hex(jr[-1]) if jr else '-', len(pro)))
        # density of jr ra per 64 KB
        if jr:
            row = []
            for a in range(d, d + len(b), 0x10000):
                row.append(sum(1 for j in jr if a <= j < a + 0x10000))
            print('   jr/64K:', row)
    if len(sys.argv) > 3:
        ram = open(sys.argv[3], 'rb').read()
        for d, b, kd, ent in secs:
            n = len(b) // 4
            diff = [d + 4 * i for i in range(n) if b[4 * i:4 * i + 4] != ram[d + 4 * i:d + 4 * i + 4]]
            print('%08x: %d of %d words differ from the dump; first %s last %s' % (d, len(diff), n, hex(diff[0]) if diff else '-', hex(diff[-1]) if diff else '-'))


main()
