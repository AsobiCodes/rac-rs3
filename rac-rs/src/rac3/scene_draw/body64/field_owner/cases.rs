use super::*;
use crate::scene::{MobyRec, RamClass};
use rac_formats::mesh::Mesh;
use rac_formats::mobies::MobyClass;

pub(crate) fn class(hdr: u32, model: u32) -> RamClass {
    let mut mesh = Mesh::new("body".into());
    mesh.positions = vec![[0.; 3], [1., 0., 0.], [0., 1., 0.]];
    mesh.faces.push((0, [0, 1, 2]));
    let class = MobyClass {
        mesh,
        scale: 1.,
        skin: vec![],
        normals: vec![],
        flat: vec![],
        bsphere: [0.; 4],
        colour_start: 3,
        joints: 0,
        second_last_start: 0,
        last_start: 0,
        glow: 0,
        collision: None,
        metal: vec![],
        kind: 5,
        shadow_prims: vec![],
    };
    RamClass {
        hdr,
        model,
        class: Arc::new(class),
        tex0: vec![],
        words: vec![],
        file: false,
        level_tex: None,
        rev: model,
    }
}

pub(super) fn record(addr: u32, unit: u32) -> MobyRec {
    MobyRec {
        addr,
        retail_id: 7,
        class: unit,
        hdr: crate::moby_parts::split(unit).0,
        pose: None,
        tint: None,
        pos: [0.; 3],
        rows: [[0.; 3]; 3],
        scale: 1.,
        alpha: 128,
        additive: false,
        light: ([0; 3], 0),
        metal: None,
    }
}

#[test]
fn residual_only_removes_the_submitted_unit_before_aliases() {
    let epoch = Epoch::new(1, 2, 3);
    let base = 0x401000;
    let piece = crate::moby_parts::key(base, 4);
    let other = crate::moby_parts::key(base, 5);
    let mut s = NativeState::default();
    let records = Arc::new(vec![
        record(10, base),
        record(11, piece),
        record(12, other),
        record(13, base),
    ]);
    s.mobies.push_back((7, records.clone()));
    s.residual
        .push_back((8, Arc::new(vec![(piece, vec![17, 18]), (other, vec![19])])));
    let picture = |runs| select(&s, &epoch, 8, 7, HOST.reserve(4096).unwrap(), |_| runs).unwrap();
    assert!(picture(None).residual.is_none());
    assert!(picture(Some(Arc::from([90u64]))).residual.is_none());
    pin(Some(picture(Some(Arc::from([18u64])))));
    s.mobies.clear();
    s.residual.clear();
    for _ in 0..3 {
        let p = current().unwrap();
        assert!(Arc::ptr_eq(&records, &p.records));
        let residual = p.residual.as_ref().unwrap();
        assert_eq!(residual, &[piece]);
        let native: Vec<_> = p
            .records
            .iter()
            .filter(|m| !residual.contains(&m.class))
            .map(|m| m.addr)
            .collect();
        assert_eq!(native, [10, 12, 13]);
        for m in p.records.iter() {
            assert_ne!(native.contains(&m.addr), m.addr == 11);
        }
    }
    pin(None);
}

#[test]
fn mismatched_world_or_reader_never_routes() {
    let mut s = NativeState::default();
    s.mobies.push_back((1, Arc::new(vec![])));
    s.moby_level = 3;
    let e = Epoch::new(1, 2, 3);
    let take = |s: &NativeState, key| route(s, &e, key, 1, false, HOST.reserve(256).unwrap());
    assert!(take(&s, (1, 2)).is_none());
    s.world_ok = true;
    assert!(take(&s, (1, 2)).is_some());
    assert!(take(&s, (1, 4)).is_none());
    s.moby_level += 1;
    assert!(take(&s, (1, 2)).is_none());
}

#[test]
fn the_previous_offer_cannot_follow_a_swap_at_the_same_header() {
    use super::super::{Offer, Priority};
    let epoch = Epoch::new(1, 2, 3);
    let gun = 0x191ed0;
    let old = Arc::new(class(gun, 1));
    let offer = Offer {
        epoch: epoch.clone(),
        field: 8,
        class: old.clone(),
        instances: Vec::new(),
        images: Vec::new(),
        priority: Priority::Ahead,
        memory: HOST.reserve(4096).unwrap(),
    };
    let mut s = NativeState::default();
    s.mobies.push_back((8, Arc::new(vec![record(31, gun)])));
    s.moby_classes.push(old);
    let mut p = select(&s, &epoch, 9, 8, HOST.reserve(4096).unwrap(), |_| None).unwrap();
    assert!(offer.current(&p));
    p.classes[0] = Arc::new(class(gun, 2));
    assert!(!offer.current(&p));
    p.classes[0] = Arc::new(class(gun, 1));
    assert!(!offer.current(&p));
    p.classes[0] = offer.class.clone();
    p.epoch = Epoch::new(1, 2, 3);
    assert!(!offer.current(&p));
}
