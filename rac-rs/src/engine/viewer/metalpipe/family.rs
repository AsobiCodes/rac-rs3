//! Scene family is immutable for a draw. Compile the known family into the
//! opaque world and actor fragment stages. Never delay the first playable frame
//! for a variant. An in-flight job holds the maker, not its parent cache.
use super::{Pipes, constants, fls, on, set_of};
use std::borrow::Cow;

// Only the builder sees the upper bits. Each individual lazy set and its
// outstanding-job bit still use the original five-bit index.
const SHIFT: usize = 5;

pub(in crate::viewer) fn fragment_constants(set: usize) -> Cow<'static, [(&'static str, f64)]> {
	let base = constants(set & 31);
	let tag = set >> SHIFT;
	if tag == 0 { return Cow::Borrowed(base); }
	let mut c = base.to_vec();
	c.push(("ST_FIXED_FAMILY", ((tag & 3) - 1) as f64));
	if tag>>2 != 0 { c.push(("ST_FIXED_ROOM", ((tag>>2)-1) as f64)); }
	Cow::Owned(c)
}

impl<T: Send + Sync + 'static> Pipes<T> {
	// Keep only the active room. In-flight work holds its own builder and
	// can never publish a set into a newly selected room.
	pub(in crate::viewer) fn specialized(&self,family:usize,room:Option<u32>)->Option<Self> {
		if family>=3 {return None;}
		if let Some(code)=room.filter(|_|family==1 && crate::devtune::f32("studio_room",0.)>0.5) {
			if let Some(rooms)=self.inner.boot_rooms.get() {
                if let Some(p)=rooms.get(&(code as usize)) {return Some(Self{inner:p.inner.clone()});}
                eprintln!("shader boot MISS: room {code}, using uniform room path");
                return None;
            }
            let tag=(family+1)|(((code+1) as usize)<<2);
			let mut slot=self.inner.room.lock().unwrap_or_else(|e|e.into_inner());
			if slot.as_ref().is_none_or(|(k,_)|*k!=tag) {
				*slot=Some((tag,self.variant(tag<<SHIFT)));
			}
			let set=set_of(on(),fls());
			let variant=&slot.as_ref()?.1;
			if variant.inner.sets[set].get().is_some() {return Some(Self {inner:variant.inner.clone()});}
			if crate::viewer::pipewarm::idle() {variant.queue([set],None);}
			return None;
		}
		if crate::devtune::f32("studio_family",0.)<0.5 {return None;}
		Some(Self {inner:self.for_family(family).inner.clone()})
	}

	pub(in crate::viewer) fn for_family(&self, family: usize) -> &Self {
		let Some(slot) = self.inner.families.get(family) else { return self };
		let set = set_of(on(), fls());
        let variant = slot.get_or_init(|| self.variant((family + 1) << SHIFT));
		if variant.inner.sets[set].get().is_some() { return variant; }
		if crate::viewer::pipewarm::idle() { variant.queue([set], None); }
		self
	}
}
