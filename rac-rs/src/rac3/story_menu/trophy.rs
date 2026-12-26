//! Trophy Room. The selector skips unearned entries. A valid selection
//! must identify both a trophy row and its corresponding live world object.
use super::{Content, Site, View, facts, imm, nh, rd};
use crate::{addrs, addrs_moby, file_tex};
use rac_engine::{ui::prim::Rect, viewer::Gpu};
use rac_formats::{level::Texture, mesh::Mesh, mobies::{FLAT_SLOT,KEY_MASK}};
use std::{collections::HashMap, sync::Arc};

pub(super) const WINDOW:Rect = Rect::new(316.0,183.0,648.0,371.0);
type Key = (u32,u32,u16);
pub(super) type Cache = Option<Arc<Model>>;

pub(super) struct Model {
	key:Key,
	mesh:Mesh,
	textures:HashMap<u32,Texture>,
}
impl std::fmt::Debug for Model {
	fn fmt(&self,f:&mut std::fmt::Formatter<'_>) -> std::fmt::Result { self.key.fmt(f) }
}
impl PartialEq for Model {
	fn eq(&self,other:&Self) -> bool { self.key==other.key }
}
impl Eq for Model {}

fn load(ram:&[u8], key:Key, index:u32, lt:&file_tex::LevelTex) -> Option<Model> {
	let core = addrs::Addrs::find(ram)?.core_base(ram)?;
	let mut mesh = file_tex::decode(ram,key.1,core,lt).ok()?.mesh;
	if mesh.positions.is_empty() || mesh.faces.is_empty() { return None; }
	// Keep immutable preview uploads separate from the live level's slots.
	let mut textures = HashMap::new();
	let base = 0x22_0000 + index*512;
	for (face,_) in &mut mesh.faces {
		let k = *face & KEY_MASK;
		let slot = k & 0xffff;
		let id = if slot==FLAT_SLOT { base+256 } else if slot<256 { base+slot } else { return None };
		if let std::collections::hash_map::Entry::Vacant(e) = textures.entry(id) {
			e.insert(if slot==FLAT_SLOT {
				Texture {w:8,h:8,rgba:vec![[128,128,128,255];64]}
			} else {
				let t = lt.tex.get(&k)?;
				Texture {w:t.w,h:t.h,rgba:t.rgba.clone()}
			});
		}
		*face = (*face & !KEY_MASK) | id;
	}
	Some(Model {key,mesh,textures})
}

pub(super) fn show(g:&mut Gpu, model:&Model) -> bool {
	let id = model.key.2;
	if !g.ensure_item_preview(id,|| {
		let textures = model.textures.iter().map(|(&k,t)| (k,Texture {w:t.w,h:t.h,rgba:t.rgba.clone()})).collect();
		Some((model.mesh.clone(),textures))
	}) { return false; }
	crate::modern2_vendor_page::show_model(g,id,WINDOW);
	true
}

fn selection(ram:&[u8], s:Site) -> Option<(u32,u32,u32,u16,u32)> {
	let d = s.draw;
	let r = |a|rd(ram,a).unwrap_or_default();
	if r(d+0x444)!=0x30420910 || r(d+0x474)!=0x30430004 || r(d+0x47c)!=0x30420008
		|| r(d+0x4b0)>>16!=0x8f84 || r(d+0x4c0)>>16!=0x2783 || r(d+0x4d0)>>16!=0x3c11
		|| r(d+0x4d8)>>16!=0x2623 || r(d+0xbc0)>>16!=0x3c02 || r(d+0xbc8)>>16!=0x244a { return None; }
	let i = rd(ram,s.gp.wrapping_add(imm(r(d+0x4b0))))?;
	if i>=15 { return None; }
	let table = nh::hi_lo(&r,d+0x4d0,d+0x4d8);
	let inventory = nh::hi_lo(&r,d+0xbc0,d+0xbc8);
	if ![table,inventory].iter().all(|p| (0x100000..0x400000).contains(p)) { return None; }
	let mut total = 0;
	let mut rank = 0;
	for j in 0..15 {
		let offset = rd(ram,table+16*j+4)?;
		if !(176..191).contains(&offset) { return None; }
		if *ram.get((inventory+offset) as usize)? != 0 {
			total += 1;
			if j==i { rank = total; }
		}
	}
	if rank==0 { return None; }
	let row = table+16*i;
	Some((i,rank,total,u16::try_from(rd(ram,row)?).ok()?,rd(ram,row+12)?))
}

pub(super) fn read(ram:&[u8], s:Site, cache:&mut Cache) -> Option<View> {
	facts::active(ram,s)?;
	let (i,rank,total,class,name) = selection(ram,s)?;
	let objects = s.gp.wrapping_add(imm(rd(ram,s.draw+0x4c0)?));
	let obj = rd(ram,objects+4*i)?;
	if !(0x100000..0x1fff000).contains(&obj) || addrs_moby::class_id(ram,obj)?!=class { return None; }
	let hdr = addrs_moby::class_header(ram,obj)?;
	if !addrs_moby::class_shape(ram,hdr) { return None; }
	let title = facts::label(ram,s,0x1652)?;
	let heading = facts::label(ram,s,name)?;
	let nodes = crate::menu_sites::widgets::<11>(ram,s.ui,0x4d0000)?;
	if facts::visible(ram,nodes[3])? != heading { return None; }
	let key = (rd(ram,addrs::CUR_LEVEL)?,hdr,class);
	if !cache.as_ref().is_some_and(|m| m.key==key) {
		let lt = file_tex::level(u64::from(key.0))?;
		*cache = Some(Arc::new(load(ram,key,i,&lt)?));
	}
	let model = cache.as_ref()?.clone();
	Some(View {site:s,title,heading,rows:vec![],content:Content::Trophy {rank,total,model}})
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn only_unlocked_trophies_are_navigable() {
		let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../b48/q10.ram");
		let Ok(mut ram) = std::fs::read(path) else { return };
		let s = super::super::decode(&ram,0x46d018,super::super::Kind::Trophy).unwrap();
		let selected = (s.gp-0x34ec) as usize;
		ram[selected..selected+4].copy_from_slice(&3u32.to_le_bytes());
		let flags = 0x1426e0+176;
		ram[flags..flags+15].fill(0);
		assert!(selection(&ram,s).is_none());
		for i in [0,3,7] { ram[flags+i]=1; }
		assert_eq!(selection(&ram,s),Some((3,2,3,0x1d50,0xe67)));
		ram[selected..selected+4].fill(0xff);
		assert!(selection(&ram,s).is_none());
	}
}
