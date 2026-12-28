//! Replacing one object should not reconstruct all other chrome packets.
//! Remember the immutable owner and the full set of transparent page keys.
//! The live draw's geometry buffers and view-local ordering still reset.
use super::{Gpu, HashMap, MetalDraw, Texture};
use rac_formats::mobies;
use std::sync::{Arc,Weak};

struct Source {
    class: Weak<mobies::MobyClass>,
    keys: Vec<u32>,
    glass: Vec<u32>,
}

#[derive(Default)]
pub(in crate::viewer) struct Sources {
    classes: HashMap<u32,Source>,
    maps: Option<[(Weak<Texture>,wgpu::BindGroup);2]>,
}

impl Gpu {
    pub fn renew_metal(
        &mut self, decoded:&HashMap<u32,Arc<mobies::MobyClass>>, maps:[&Arc<Texture>;2],
        glass:impl Fn(u32)->bool, filter:impl Fn(&mobies::MobyClass,&[u32])->Option<Vec<mobies::MetalPacket>>,
    ) {
        let _span=crate::viewer::profile::span("metal_renew");
        let mut sources=std::mem::take(&mut self.metal.sources);
        let mut classes=HashMap::with_capacity(sources.classes.len());
        sources.classes.retain(|id,_|decoded.get(id).is_some_and(|c|!c.metal.is_empty()));
        let mut keys=Vec::new();
        for (&id,c) in decoded.iter().filter(|(_,c)|!c.metal.is_empty()) {
            let item=sources.classes.entry(id).or_insert_with(||
                Source {class:Weak::new(), keys:Vec::new(), glass:Vec::new()});
            let owner=Arc::downgrade(c);
            let held=item.class.ptr_eq(&owner);
            if !held {
                item.class=owner;
                item.keys.clear();
                item.keys.extend(c.mesh.faces.iter().map(|f| f.0 & mobies::KEY_MASK));
                item.keys.sort_unstable();
                item.keys.dedup();
            }
            keys.clear();
            keys.extend(item.keys.iter().copied().filter(|&key|glass(key)));
            let packets=if held && keys==item.glass {
                self.metal.classes.remove(&id)
            } else {
                item.glass.clone_from(&keys);
                filter(c,&keys)
            };
            if let Some(p)=packets { classes.insert(id,p); }
        }
        let pairs=std::array::from_fn(|i| {
            let key=Arc::downgrade(maps[i]);
            // Compare the original binding, not the current split-view side.
            let binding=match &sources.maps {
                Some(old) if old[i].0.ptr_eq(&key)=>old[i].1.clone(),
                _=>self.upload(Some(maps[i].as_ref()),&self.clamp_sampler),
            };
            (key,binding)
        });
        let tex=Some([pairs[0].1.clone(),pairs[1].1.clone()]);
        sources.maps=Some(pairs);
        self.metal=MetalDraw { classes,sources,tex,..Default::default() };
        self.orig_gpu.metal=crate::texpack::extra_hd::take_metal_originals().map(|[c,g]|
            [self.upload(Some(&c),&self.clamp_sampler),self.upload(Some(&g),&self.clamp_sampler)]);
    }
}
