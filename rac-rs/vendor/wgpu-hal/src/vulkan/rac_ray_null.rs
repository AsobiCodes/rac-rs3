//! rac-rs: README_RAC_RS.txt. naga 30.0.1 sets every local variable that is declared in a loop to its zero value at the start of a turn, a ray
//! query too: `OpStore %query (OpConstantNull %rayQueryType)`. That is not valid SPIR-V (a ray query has no null value). NVIDIA's driver lets it
//! pass; AMD's (LLPC, Radeon RX 9000) writes to address 0 while it builds the pipeline and the program ends. The store means nothing: every
//! query is initialized before it is used. It and the constant are taken out here, for AMD's cards only.
use alloc::vec::Vec;

const OP_CONSTANT_NULL: u32 = 46;
const OP_STORE: u32 = 62;
const OP_TYPE_RAY_QUERY: u32 = 4472;

pub(super) fn strip(vendor: u32, spv: &mut Vec<u32>) {
    if vendor == 0x1002 {
        take_out(spv);
    }
}

fn take_out(spv: &mut Vec<u32>) {
    let mut query = None;
    let mut null: Vec<u32> = Vec::new();
    let (mut from, mut to) = (5, 5);
    while from < spv.len() {
        let n = (spv[from] >> 16) as usize;
        if n == 0 || from + n > spv.len() {
            // Not a list of instructions any more: the rest as it is.
            let left = spv.len() - from;
            spv.copy_within(from.., to);
            to += left;
            break;
        }
        let gone = match (spv[from] & 0xffff, &spv[from..from + n]) {
            (OP_TYPE_RAY_QUERY, w) => {
                query = w.get(1).copied();
                false
            }
            (OP_CONSTANT_NULL, w) if query.is_some() && w.get(1).copied() == query => {
                null.extend(w.get(2));
                true
            }
            (OP_STORE, w) => w.get(2).is_some_and(|v| null.contains(v)),
            _ => false,
        };
        if !gone {
            spv.copy_within(from..from + n, to);
            to += n;
        }
        from += n;
    }
    spv.truncate(to);
}

#[test]
fn only_the_null_ray_query_goes() {
    use alloc::vec;
    let head = [0x0723_0203, 0x1_0600, 0, 99, 0];
    let i = |op: u32, w: &[u32]| {
        let mut v = vec![(w.len() as u32 + 1) << 16 | op];
        v.extend(w);
        v
    };
    let (ty, null, other, a, b) = (i(OP_TYPE_RAY_QUERY, &[44]), i(OP_CONSTANT_NULL, &[44, 50]), i(OP_CONSTANT_NULL, &[7, 51]), i(OP_STORE, &[60, 50]), i(OP_STORE, &[61, 51]));
    let mut v = [&head[..], &ty, &null, &other, &a, &b].concat();
    let same = v.clone();
    strip(0x10de, &mut v);
    assert_eq!(v, same);
    strip(0x1002, &mut v);
    assert_eq!(v, [&head[..], &ty, &other, &b].concat());
}
