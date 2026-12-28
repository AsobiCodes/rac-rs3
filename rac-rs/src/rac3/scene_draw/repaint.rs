//! Keep GS versions and pack readiness separate from changes to the uploaded bytes.
use super::{Texture, k_code, texreq_mips};
pub(super) use rac_engine::viewer::gpu::Replacement as Swap;
use rac_engine::viewer::gpu::{register_runtime_chain, runtime_matches};

pub(super) fn enabled() -> bool {
    cfg!(panic = "unwind")
        && rac_engine::viewer::bgpool::local_frame_threads() >= 2
        && rac_engine::devtune::f32("refresh_batch", 1.) > 0.5
}

fn same(a: &Texture, b: &Texture) -> bool {
    (a.w, a.h) == (b.w, b.h) && a.rgba == b.rgba
}

fn copy(t: &Texture) -> Texture {
    Texture {
        w: t.w,
        h: t.h,
        rgba: t.rgba.clone(),
    }
}

pub(super) fn game(
    key: u32,
    word: u64,
    base: &std::sync::Arc<Texture>,
    textures: &mut rac_engine::viewer::gpu::plan64::Images,
) -> bool {
    let chain = texreq_mips::chain(word).filter(|_| k_code(word) != 0);
    let lower = chain.as_ref().map_or(&[][..], |v| v.as_slice());
    let equal = textures.get(&key).is_some_and(|p| same(p, base));
    if equal && runtime_matches(key, base, lower) {
        return false;
    }
    if !equal {
        textures.share(key, base.clone());
    }
    register_runtime_chain(
        key,
        chain.map(|v| {
            std::iter::once(base.as_ref())
                .chain(v.iter().take(3))
                .map(copy)
                .collect()
        }),
    );
    true
}

pub(super) fn finish(
    mut swaps: Vec<Swap>,
    textures: &mut rac_engine::viewer::gpu::plan64::Images,
    changed: &mut Vec<u32>,
) {
    rac_engine::viewer::gpu::repair_alpha(&mut swaps, textures);
    for s in swaps {
        let equal = textures.get(&s.key).is_some_and(|old| same(old, &s.image));
        let unchanged = equal && (!s.ram || runtime_matches(s.key, &s.image, &[]));
        if s.ram {
            register_runtime_chain(s.key, None);
        }
        if unchanged {
            continue;
        }
        textures.insert(s.key, s.image);
        changed.push(s.key);
    }
}

#[test]
fn repeated_pixels_skip_only_the_same_shape() {
    let image = |w| Texture {
        w,
        h: 2 / w,
        rgba: vec![[255; 4]; 2],
    };
    let mut textures = rac_engine::viewer::gpu::plan64::Images::default();
    textures.insert(1, image(2));
    textures.insert(2, image(1));
    let mut changed = Vec::new();
    let swaps = [1, 2].map(|key| Swap {
        key,
        source: None,
        image: image(2),
        ram: false,
    });
    finish(Vec::from(swaps), &mut textures, &mut changed);
    assert_eq!(changed, [2]);
}
