//! Resolve only the source pixels on the existing model worker.
use crate::scene::RamClass;
use rac_engine::viewer::studio::ahead::images;
use rac_formats::{
	level::Texture,
	mobies::{KEY_MASK, MobyClass},
};
use std::sync::Arc;

impl images::Images for RamClass {
	fn visit(&self, class: &MobyClass, read: &mut dyn FnMut(&Texture)) {
		visit(class, self.level_tex.as_deref().filter(|_| self.file), &self.tex0, read);
	}
}

pub(crate) struct Early {
	pub level: Option<std::sync::Weak<crate::file_tex::LevelTex>>,
	pub words: Vec<u64>,
}

impl images::Images for Early {
	fn visit(&self, class: &MobyClass, read: &mut dyn FnMut(&Texture)) {
		let level = self.level.as_ref().and_then(std::sync::Weak::upgrade);
		visit(class, level.as_deref(), &self.words, read);
	}
}

fn visit(class: &MobyClass, level: Option<&crate::file_tex::LevelTex>, words: &[u64], read: &mut dyn FnMut(&Texture)) {
	if let Some(level) = level {
		let mut seen = std::collections::HashSet::new();
		for &(m, _) in &class.mesh.faces {
			let key = m & KEY_MASK;
			if seen.insert(key)
				&& let Some(t) = level.tex.get(&key)
			{
				read(t);
			}
		}
	} else {
		for &word in words {
			if let Some((t, _)) = rac_engine::gsfull::texreq::get_versioned(word) {
				read(&t);
			}
		}
	}
}

pub(super) fn offer(classes: &[Arc<RamClass>], wanted: &[Arc<MobyClass>]) {
	for class in wanted.iter().take(24) {
		if let Some(c) = classes.iter().find(|c| Arc::ptr_eq(&c.class, class)) {
			images::offer(class, c.clone());
		}
	}
}
