use super::Data;
/// An empty list has no aligned address, the plain cast panics on it (a map without characters or without a cut out face).
fn words<T: bytemuck::Pod>(bytes: &mut Vec<u8>) -> &mut [T] {
    if bytes.is_empty() { &mut [] } else { bytemuck::cast_slice_mut(bytes) }
}
/// Relocate indices, page slices and dispatch offsets. Call before Renderer construction.
pub fn append_piece(base: &mut Data, mut part: Data) {
    let mut counts: Vec<u32> = bytemuck::cast_slice(&base["counts"]).to_vec();
    let more: Vec<u32> = bytemuck::cast_slice(&part["counts"]).to_vec();
    let start = base["vertices"].len() / 32;
    let i0 = base["indices"].len() / 4;
    let n = counts[7] as usize;
    let add = more[7] as usize;
    assert!(n + add <= 2048 && more[6] == 0);
    for v in
        words::<f32>(part.get_mut("vertices").unwrap()).chunks_exact_mut(8)
    {
        v[3] += n as f32;
    }
    for i in words::<u32>(part.get_mut("indices").unwrap()) {
        *i += start as u32;
    }
    for p in words::<f32>(part.get_mut("pages").unwrap()).chunks_exact_mut(8)
    {
        p[1] += counts[3 + p[0] as usize] as f32;
    }
    for t in
        words::<f32>(part.get_mut("instances").unwrap()).chunks_exact_mut(24)
    {
        t[15] += counts[1] as f32;
    }
    for b in
        words::<u32>(part.get_mut("batches").unwrap()).chunks_exact_mut(4)
    {
        b[0] += i0 as u32;
        b[3] += counts[2];
    }
    for bytes in part["remove"].chunks_exact(4) {
        let i = u32::from_le_bytes(bytes.try_into().unwrap());
        assert!(i < counts[0]);
        words::<f32>(base.get_mut("instances").unwrap())
            [i as usize * 24 + 23] = -1.;
    }
    if let Some(skin) = base.get_mut("skin") {
        for v in words::<f32>(skin).chunks_exact_mut(16) {
            if v[3] >= n as f32 {
                v[3] += add as f32;
            }
        }
        let len = base["skin_pages"].len() / 32;
        let flags = &mut words::<u32>(base.get_mut("style").unwrap())[48..];
        assert!(n + len + add <= flags.len());
        flags.copy_within(n..n + len, n + add);
        flags[n..n + add].fill(0);
        for p in words::<f32>(base.get_mut("skin_pages").unwrap())
            .chunks_exact_mut(8)
        {
            p[1] += more[3 + p[0] as usize] as f32;
        }
    }
    for k in [
        "vertices",
        "indices",
        "pages",
        "instances",
        "batches",
        "bank0",
        "bank1",
        "bank2",
    ] {
        base.get_mut(k).unwrap().append(part.get_mut(k).unwrap());
    }
    for i in 0..8 {
        counts[i] += more[i];
    }
    base.insert("counts".into(), bytemuck::cast_slice(&counts).to_vec());
}
