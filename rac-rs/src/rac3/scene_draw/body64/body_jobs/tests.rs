use super::super::{Instance, RamClass};
use super::*;
use crate::scene_draw::WHITE_KEY;
use rac_formats::{level::Texture, mesh::Mesh, mobies::MobyClass};
use std::collections::HashSet;

pub(super) fn offered(epoch: &Epoch, unit: u32, priority: Priority) -> Offer {
    let cl = MobyClass {
        mesh: Mesh {
            name: String::new(),
            positions: vec![[0.; 3]; 3],
            uvs: vec![[0.; 2]; 3],
            faces: vec![(WHITE_KEY, [0, 1, 2])],
            colours: vec![],
            lit: None,
            strip_phase: vec![],
            normals: vec![[0.; 3]; 3],
        },
        scale: 1.,
        skin: vec![],
        normals: vec![],
        flat: vec![],
        bsphere: [0.; 4],
        colour_start: 2,
        joints: 0,
        second_last_start: 0,
        last_start: 0,
        glow: 0,
        collision: None,
        metal: vec![],
        kind: 5,
        shadow_prims: vec![],
    };
    let class = Arc::new(RamClass {
        hdr: unit,
        class: Arc::new(cl),
        tex0: vec![],
        file: false,
        level_tex: None,
        rev: 3,
        words: vec![],
        model: 2,
    });
    let instances = if priority == Priority::Ahead {
        vec![]
    } else {
        [10, 11]
            .into_iter()
            .map(|record| Instance {
                record,
                palette: None,
                tint: Some(0xff00_0000 | record),
                alpha: 128,
                additive: false,
                stretched: false,
            })
            .collect()
    };
    Offer {
        epoch: epoch.clone(),
        field: 7,
        class,
        instances,
        priority,
        images: vec![],
        memory: plan64::HOST.reserve(4096).unwrap(),
    }
}

#[test]
fn an_idle_lease_can_grow_a_resident_with_large_images() {
    let epoch = Epoch::new(1, 2, 3);
    let o = Arc::new(offered(&epoch, 9, Priority::Visible));
    let mut p = Props::default();
    p.models.insert(9, 2);
    p.taken.insert(9, 3);
    p.p9_identity.insert(9, 0x1234);
    p.decoded.insert(9, o.class.class.clone());
    p.by_class.insert(9, vec![0]);
    p.slots.push(9);
    p.tex.insert(
        WHITE_KEY,
        Texture {
            w: 2048,
            h: 2048,
            rgba: vec![[255; 4]; 2048 * 2048],
        },
    );
    let seed = pack::Seed::capture(&p).unwrap();
    assert!(seed.accepts(&o));
    let mut draft = seed.prepare(std::slice::from_ref(&o)).unwrap();
    assert!(draft.rebuilt.is_empty());
    assert!(Arc::ptr_eq(&draft.p.decoded[&9], &p.decoded[&9]));
    let (src, _) = recipe::plan(&mut draft, &[o], Layout::new(epoch), 1).unwrap();
    assert!(std::ptr::eq(&src.textures[&WHITE_KEY], &p.tex[&WHITE_KEY]));
    assert!(src.textures.resident(&WHITE_KEY));
    assert_eq!(src.changes[0].index, 1);
}

#[test]
fn replacing_a_repeated_unit_also_replaces_inactive_slots() {
    let epoch = Epoch::new(1, 2, 3);
    let o = Arc::new(offered(&epoch, 9, Priority::Visible));
    let class = o.class.class.clone();
    let mut p = Props::default();
    p.models.insert(9, 2);
    p.p9_identity.insert(9, 0x1234);
    p.decoded.insert(9, class.clone());
    p.meshes.insert(9, class.mesh.clone());
    p.tex.insert(
        WHITE_KEY,
        Texture {
            w: 1,
            h: 1,
            rgba: vec![[0; 4]],
        },
    );
    p.slots = vec![9, 8, 9, 9];
    p.by_class.insert(9, vec![2, 0, 3]);
    let mut draft = pack::Draft {
        p,
        before: None,
        binding: None,
        rebuilt: HashSet::from([9]),
        materials: Default::default(),
        charges: vec![],
    };
    let (src, _) = recipe::plan(&mut draft, &[o], Layout::new(epoch), 37).unwrap();
    assert_eq!(src.changes.iter().map(|s| s.index).collect::<Vec<_>>(), [0, 2, 3]);
    for (s, tint) in src.changes.iter().zip([11, 10, 10]) {
        let (key, mesh) = s.body.as_ref().unwrap();
        assert_eq!(
            (key.model, key.rev, key.tint, key.materials),
            (2, 3, Some(tint), 37)
        );
        assert!(Arc::ptr_eq(mesh, &class));
    }
    let mut patch = pack::Patch::finish(draft).unwrap();
    let mut live = Props::default();
    let mut built = None;
    assert!(patch.reserve(&mut live));
    patch.exchange(&mut live, &mut built);
    assert_eq!(live.slots, src.classes);
    assert!(Arc::ptr_eq(&live.decoded[&9], &class));
    assert_eq!(built.unwrap()[&9], 2);
}

#[test]
fn a_new_load_and_an_old_frame_cannot_share_a_layout() {
    let epoch = Epoch::new(1, 2, 3);
    let mut window = Window {
        layout: Some(Layout::new(epoch.clone())),
        ..Default::default()
    };
    let worker = window.layout.clone().unwrap();
    window.changed();
    assert!(!window.layout.as_ref().unwrap().accepts(&worker));
    epoch.cancel();
    assert!(!Layout::new(Epoch::new(1, 2, 3)).accepts(&worker));
}

#[cfg(panic = "unwind")]
#[test]
fn builder_unwind_stops_only_its_epoch() {
    let epoch = Epoch::new(3, 4, 5);
    let lease = Layout::new(epoch.clone());
    let mut warm = Vec::<Warm>::new();
    assert_eq!(epoch.attempt::<()>(|| panic!("decode")), Err(Stale));
    trim(&mut warm);
    assert!(!lease.accepts(&lease));
    assert!(Epoch::new(3, 4, 5).live());
}

#[test]
fn only_owned_values_cross_the_handoff() {
    fn send<T: Send + 'static>() {}
    send::<Work>();
    send::<Ready>();
    send::<queue::Delivery>();
}
