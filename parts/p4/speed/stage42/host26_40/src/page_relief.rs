//! Pictures of the scenery with their own relief: normal, height and roughness beside the colour (page_relief.wgsl does the light).
//! `relief` = BC5 pictures, two layers for each (normal x, y / height, roughness), every layer with its nine sizes from 1024 down;
//! `relief_rows` = page, depth in metres, strength of the normal, number of the picture. `paint` = the colours of the same pictures, BC7 with
//! eight sizes from 1280 down; without it the colour is the page's own. Without them the texture is one empty block and no page asks for it.
use super::Data;
use wgpu::*;

pub const SIDE: usize = 1024;
pub const MIPS: usize = 9;
/// Bytes of one layer with all its sizes.
pub const LAYER: usize = {
    let (mut sum, mut k) = (0, 0);
    while k < MIPS { sum += (SIDE >> k) * (SIDE >> k); k += 1; }
    sum
};
/// Bytes of a colour picture with all its sizes (10 x 10 takes three blocks a side).
pub const PAINT: usize = {
    let (mut sum, mut k) = (0, 0);
    while k < 8 { sum += 16 * (1280usize >> k).div_ceil(4).pow(2); k += 1; }
    sum
};
/// What the pictures take on the card at a step of the page banks (upload.rs), from the bytes of `relief` and `paint`: 5.0 MB each at full size.
pub fn left(step: u32, relief: usize, paint: usize) -> usize {
    let layer = |skip: u32| (skip as usize..MIPS).map(|k| (SIDE >> k).pow(2)).sum::<usize>();
    let one = |skip: u32| (skip as usize..8).map(|k| 16 * (1280usize >> k).div_ceil(4).pow(2)).sum::<usize>();
    let (r, p) = skips(step);
    relief / LAYER * layer(r) + paint / PAINT * one(p)
}
/// The largest sizes the relief and the colours go without at a step.
pub fn skips(step: u32) -> (u32, u32) {
    (step.min(1), super::upload::skipped(step, 2))
}
/// Bytes of a line of `relief_rows`.
pub const ROW: usize = 16;
/// The fraction of a page's kind has room for 19 bits.
pub const MOST: usize = 255;

/// The tickets into the pages. After everything that compares a page's kind (world.rs).
pub fn tickets(data: &mut Data) {
    let Some(rows) = data.remove("relief_rows") else { return };
    let Some(pages) = data.get_mut("pages") else { return };
    for row in rows.chunks_exact(ROW) {
        let word = |k: usize| u32::from_le_bytes(row[4 * k..4 * k + 4].try_into().unwrap());
        if word(3) as usize >= MOST { continue }
        let Some(at) = pages.get_mut(32 * word(0) as usize + 8..32 * word(0) as usize + 12) else { continue };
        let kind = f32::from_le_bytes(at[..].try_into().unwrap());
        if !(0. ..32.).contains(&kind) { continue }
        let depth = (f32::from_bits(word(1)) * 1000.).round().clamp(0., 63.) as u32;
        let strength = (f32::from_bits(word(2)) * 10.).round().clamp(0., 31.) as u32;
        let ticket = (word(3) + 1) << 11 | depth << 5 | strength;
        at.copy_from_slice(&(kind.trunc() + ticket as f32 / 524288.).to_le_bytes());
    }
}

/// The pictures on the card; `skip` = largest sizes left out (upload.rs, a card that is full).
pub fn view(d: &Device, q: &Queue, data: &Data, skip: u32) -> TextureView {
    let bytes = data.get("relief").map(Vec::as_slice).filter(|b| !b.is_empty() && b.len() % (2 * LAYER) == 0 && d.features().contains(Features::TEXTURE_COMPRESSION_BC));
    let make = |side: u32, layers: u32, mips: u32, format: TextureFormat| {
        d.create_texture(&TextureDescriptor {
            label: Some("page relief"),
            size: Extent3d { width: side, height: side, depth_or_array_layers: layers },
            mip_level_count: mips,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        })
    };
    let array = TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..Default::default() };
    let Some(bytes) = bytes else { return make(4, 2, 1, TextureFormat::Rg8Unorm).create_view(&array) };
    let skip = (skip as usize).min(3);
    let layers = bytes.len() / LAYER;
    let tex = make((SIDE >> skip) as u32, layers as u32, (MIPS - skip) as u32, TextureFormat::Bc5RgUnorm);
    for (layer, all) in bytes.chunks_exact(LAYER).enumerate() {
        let mut at = 0;
        for mip in 0..MIPS {
            let side = SIDE >> mip;
            let n = side * side;
            if mip >= skip {
                q.write_texture(
                    TexelCopyTextureInfo { texture: &tex, mip_level: (mip - skip) as u32, origin: Origin3d { x: 0, y: 0, z: layer as u32 }, aspect: TextureAspect::All },
                    &all[at..at + n],
                    TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * side as u32), rows_per_image: Some(side as u32 / 4) },
                    Extent3d { width: side as u32, height: side as u32, depth_or_array_layers: 1 },
                );
            }
            at += n;
        }
        // Hand the upload memory back now and then (upload.rs).
        if layer % 32 == 31 {
            let sent = q.submit(None::<CommandBuffer>);
            let _ = crate::upload::poll(d, PollType::Wait { submission_index: Some(sent), timeout: None });
        }
    }
    tex.create_view(&array)
}

/// The colours of the same pictures; a small empty one when there are none (`samplePage` looks at its size).
pub fn paint(d: &Device, q: &Queue, data: &Data, skip: u32) -> TextureView {
    let bytes = data.get("paint").map(Vec::as_slice).filter(|b| !b.is_empty() && b.len() % PAINT == 0 && d.features().contains(Features::TEXTURE_COMPRESSION_BC));
    let make = |side: u32, layers: u32, mips: u32, format: TextureFormat| {
        d.create_texture(&TextureDescriptor {
            label: Some("page paint"),
            size: Extent3d { width: side, height: side, depth_or_array_layers: layers },
            mip_level_count: mips,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        })
    };
    let array = TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..Default::default() };
    let Some(bytes) = bytes else { return make(4, 1, 1, TextureFormat::Rgba8UnormSrgb).create_view(&array) };
    // 1280, 640 and 320 are whole blocks.
    let skip = (skip as usize).min(2);
    let tex = make(1280 >> skip, (bytes.len() / PAINT) as u32, 8 - skip as u32, TextureFormat::Bc7RgbaUnormSrgb);
    for (layer, all) in bytes.chunks_exact(PAINT).enumerate() {
        let mut at = 0;
        for mip in 0..8 {
            let blocks = (1280usize >> mip).div_ceil(4);
            let n = 16 * blocks * blocks;
            if mip >= skip {
                let side = 4 * blocks as u32;
                q.write_texture(
                    TexelCopyTextureInfo { texture: &tex, mip_level: (mip - skip) as u32, origin: Origin3d { x: 0, y: 0, z: layer as u32 }, aspect: TextureAspect::All },
                    &all[at..at + n],
                    TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(16 * blocks as u32), rows_per_image: Some(blocks as u32) },
                    Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                );
            }
            at += n;
        }
        if layer % 32 == 31 {
            let sent = q.submit(None::<CommandBuffer>);
            let _ = crate::upload::poll(d, PollType::Wait { submission_index: Some(sent), timeout: None });
        }
    }
    tex.create_view(&array)
}

const EDITS: [(&str, &str); 3] = [
    // The old small relief of the page's material does not belong to the new picture.
    ("if(!actors&&row>0u&&!rockPage", "let pageCode=pageTicket(slot);let pageOwn=!actors && pageCode.x>0.;var pageRough=-1.;\n if(!actors&&row>0u&&!rockPage&&!pageOwn"),
    ("let edgeCode=pages[slot].info.w;", "if(pageOwn){let r=pageRelief(p,z,d,g,slot,uv,v,n,pageCode);st=fract(r.st);n=r.n;cavity=r.cavity;pageRough=r.rough;}\n let edgeCode=pages[slot].info.w;"),
    ("let bounce=ambient(pos,n);", "if(pageRough>=0. && kind!=7u){m=pageFinish(m,pageRough);}let bounce=ambient(pos,n);"),
];

/// Every lighting program, after `geology::surface`, whose text it reads.
pub(crate) fn surface(s: &mut String) {
    if s.contains("fn e28row(") || !s.contains("fn shade(") { return }
    for (old, new) in EDITS {
        assert_eq!(s.matches(old).count(), 1, "page relief {old}");
        *s = s.replacen(old, new, 1);
    }
    // A drawn meadow with depth 0 in relief.txt is the whole ground: the blades grown from its colour would cover it with their own drawing.
    *s = s.replace("let spread=bladeFraction(code,kind,pages[slot].info.w,tex.rgb);", "let spread=select(bladeFraction(code,kind,pages[slot].info.w,tex.rgb),0.,pageOwn && pageCode.y<.0005);");
    // The page's own bank holds a small copy only.
    let head = "fn samplePage(slot:u32,uv:vec2f,lod:f32)->vec4f{\n let pg=pages[slot];let layer=i32(pg.info.y);var c=vec3f(0.);\n";
    assert_eq!(s.matches(head).count(), 1, "page paint");
    *s = s.replacen(head, &format!("{head} let own=u32(fract(pg.info.z)*524288.)>>11u;\n if(own>0u && own<=textureNumLayers(pagePaint) && textureDimensions(pagePaint).x>4u){{\n  return vec4f(textureSampleLevel(pagePaint,linear,uv,i32(own)-1,lod+10.322-f32(8u-textureNumLevels(pagePaint))).rgb*pg.gain.rgb,1.);\n }}\n"), 1);
    s.push_str(include_str!("../page_relief.wgsl"));
}
