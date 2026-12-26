//! Both the title and pause slot handlers dispatch by the same message
//! number. Cross and Circle are *different* answers on different handlers.
//! Require both jump tables, the relevant masks, and the localized button
//! captions before replacing a question. Card writes stay with the game.
use super::{Dialog, Owner, Prompt};
use super::super::{facts, imm, nh, rd};
use crate::{nm1_native as title, nm1_slots as slots, nm3_save as save};
use save::{CROSS, CIRCLE, TRIANGLE};

fn handler(ram:&[u8], top:u32, root:u32) -> Option<(Owner,u32)> {
	let r = |a| rd(ram,a).unwrap_or_default();
	let front = if crate::pause_root::draw::enabled() {
		crate::pause_root::draw::front_record(ram,0x1da188) || r(0x306d40)==1
	} else { matches!(r(slots::STATE_W),0|5|7) || slots::full_load_page(ram) };
	if matches!(r(slots::BOX),2|3) && front
		&& title::BOX_HEAD.iter().enumerate().all(|(i,&word)| r(title::BOX_H+4*i as u32)==word) {
		return Some((Owner::Title,title::BOX_H));
	}
	if !(0x100000..0x400000).contains(&top) || !(0x400000..0x1800000).contains(&root)
		|| r(top)!=1 || r(top+4)!=root+crate::modern2_save::PAGE_H || r(top+24)!=1 { return None; }
	let h = save::input_of(root);
	if r(top+12)!=h { return None; }
	let (s,b) = save::decode(&r,h)?;
	let rec = nh::hi_lo(&r,s+0x104,s+0x108).checked_sub(4)?;
	let gp = rec.wrapping_sub(imm(r(s+0x30)));
	let state = gp.wrapping_add(imm(r(h+0x1c)));
	if state!=rec.checked_sub(8)? || !matches!(r(state),2|3) { return None; }
	Some((Owner::Pause,b))
}

// Offsets in the draw and input switches. Normal card progress and the
// existing, separately confirmed overwrite (33) keep their own slot pages.
fn cases(msg:u32) -> Option<(u32,u32)> {
	Some(match msg {
		3 => (0x140,0x05c),
		4|5 => (0x2cc,0x35c),
		6 => (0x2cc,0x4d4),
		7 => (0x338,0x35c),
		8 => (0x070,0x08c),
		14 => (0x098,0x330),
		15 => (0x0b0,0x110),
		19 => (0x118,0x258),
		20 => (0x12c,0x258),
		21 => (0x148,0x3ac),
		22 => (0x234,0x1f4),
		24 => (0x20c,0x258),
		26 => (0x2ac,0x474),
		27 => (0x248,0x474),
		_ => return None,
	})
}

pub(super) fn read(ram:&[u8], top:u32, root:u32) -> Option<Dialog> {
	let (owner,b) = handler(ram,top,root)?;
	let r = |a| rd(ram,a).unwrap_or_default();
	let d = b.checked_sub(0x458)?;
	let word = nh::hi_lo(&r,b+0x2c,b+0x30);
	let msg = rd(ram,word)?;
	let (draw,input) = cases(msg)?;
	if nh::hi_lo(&r,d+0x38,d+0x3c)!=word || r(d+0x48)!=0x2444fffd || r(d+0x4c)!=0x2c83001f
		|| r(b+0x34)!=0x2444ffff || r(b+0x38)!=0x2c830021 || r(d+0x70)>>26!=3 { return None; }
	let dt = nh::hi_lo(&r,d+0x54,d+0x5c);
	let bt = nh::hi_lo(&r,b+0x40,b+0x48);
	if r(dt.checked_add((msg-3)*4)?)!=d+draw || r(bt.checked_add((msg-1)*4)?)!=b+input { return None; }
	// If a caption or branch is unrecognized, give the interactive box its
	// original picture and pad instead of consuming it as a busy slot page.
	Some(Dialog {owner,msg,prompt:prompt(ram,d,b,msg)})
}

struct Captions<'a> {
	ram:&'a [u8],
	draw:u32,
	bank:u32,
	count:u32,
}

impl<'a> Captions<'a> {
	fn read(ram:&'a [u8], draw:u32) -> Option<Self> {
		let r = |a| rd(ram,a).unwrap_or_default();
		let get = nh::jal_of(&r,draw+0x70);
		let lookup = nh::jal_of(&r,get+8);
		if r(get+8)>>26!=3 || r(get+0x20)>>16!=0x3c02 || r(get+0x24)>>16!=0x8c42
			|| r(lookup)>>16!=0x3c02 || r(lookup+12)>>16!=0x2442 { return None; }
		let bank = nh::hi_lo(&r,get+0x20,get+0x24);
		let count = nh::hi_lo(&r,lookup,lookup+12).checked_add(0x2c)?;
		Some(Self {ram,draw,bank,count})
	}

	fn caption(&self, off:u32, mask:u16) -> Option<String> {
		let op = rd(self.ram,self.draw+off)?;
		if op>>16!=0x2404 { return None; }
		let mut id = imm(op);
		// 41a8b8 uses the signed alternate ID at row+12. Format and
		// the two-button space warning call the direct getter instead.
		if mask == 0 && !matches!(off, 0x8c | 0x174 | 0x188) && super::slot_a() {
			let base = rd(self.ram,self.bank)?;
			let count = rd(self.ram,self.count)?;
			if count > 8192 || base.checked_add(16*count)? as usize > self.ram.len() { return None; }
			let row = (0..count).map(|i| base+16*i).find(|&r| rd(self.ram,r+4)==Some(id))?;
			let alt = rd(self.ram,row+12)? as i16;
			if alt > 0 { id = alt as u32; }
		}
		let p = facts::bank_ptr(self.ram,self.bank,self.count,id)?;
		if mask!=0 {
			let glyph = match mask { CROSS=>0x10, CIRCLE=>0x11, TRIANGLE=>0x12, _=>return None };
			if *self.ram.get(p as usize)?!=glyph { return None; }
		}
		facts::text(self.ram,p,None)
	}
}

fn prompt(ram:&[u8], d:u32, b:u32, msg:u32) -> Option<Prompt> {
	let r = |a| rd(ram,a).unwrap_or_default();
	let flag = |offset:u32| {
		let a = d+offset;
		if r(a)>>16!=0x3c02 || r(a+4)>>16!=0x9042 { return None; }
		Some(*ram.get(nh::hi_lo(&r,a,a+4) as usize)?!=0)
	};
	let load = flag(0x148)?;
	let saving = flag(0x2cc)?;
	let standalone = flag(0x300)?;
	let caps = Captions::read(ram,d)?;
	// Body, optional second line, first and second button captions,
	// followed by masks checked in the actual active branch.
	let (body,tail,yes,no,mask,positive,negative) = match msg {
		3 => (0x144,0,0x128,0,CROSS,0x68,0),
		4|5 if !standalone && (!saving || load) => (if load {0x338} else {0x334},0,0x348,0,TRIANGLE,0x388,0),
		6 if saving && !load => (0x31c,0,0x2e8,0x2ec,CROSS,0x4f0,0x530),
		6 if !saving && standalone => (0x31c,0,0x314,0,CIRCLE,0x590,0),
		6 if !standalone => (if load {0x338} else {0x334},0,0x348,0,TRIANGLE,if saving {0x558} else {0x5b8},0),
		7 => (0x338,0,0x348,0,TRIANGLE,0x388,0),
		8 => (0x8c,0,0x74,0x78,CIRCLE,0x98,0xa0),
		14 if load => (0xa4,0,0x348,0,TRIANGLE,0x388,0),
		15 => (0xcc,0,0xb4,0xb8,CIRCLE,0x11c,0x124),
		19 => (0x11c,0,0x128,0,CROSS,0x264,0),
		20 => (0x130,0,0x13c,0,CROSS,0x264,0),
		21 if load && !standalone => (0x154,0,0x348,0,TRIANGLE,0x440,0),
		21 if !load && saving => (0x174,0x188,0x1ac,0x1b8,CROSS,0x3d0,0x3d8),
		21 if !load => (0x1d0,0x1e4,0x208,0,CROSS,if standalone {0x41c} else {0x42c},0),
		22 => (0x238,0,0x244,0,CROSS,0x200,0),
		24 => (if saving {0x21c} else {0x218},0,0x230,0,CROSS,0x264,0),
		26 => (0x2c8,0,0x2b0,0x2b4,CROSS,0x480,0x488),
		27 => (0x26c,0x284,0x24c,0x250,CROSS,0x480,0x488),
		_ => return None,
	};
	let matches = |offset:u32,bit:u16| {
		let op = r(b+offset);
		op>>26==12 && op as u16==bit
	};
	if !matches(positive,mask) || (negative!=0 && !matches(negative,TRIANGLE)) { return None; }
	let _ = caps.caption(body,0)?;
    if tail!=0 { let _ = caps.caption(tail,0)?; }
	use crate::l10n::word;
    let message = match msg {
        15 => String::new(),
        14 | 7 | 4 | 5 => word(&["No save found.","Aucune sauvegarde.","Kein Spielstand gefunden.","No hay partidas guardadas.","Nessun salvataggio."]),
        21 if load => word(&["No save found.","Aucune sauvegarde.","Kein Spielstand gefunden.","No hay partidas guardadas.","Nessun salvataggio."]),
        21 => word(&["Not enough space to save. Continue?","Espace insuffisant. Continuer ?","Zu wenig Speicherplatz. Weiter?","Espacio insuficiente. \u{bf}Continuar?","Spazio insufficiente. Continuare?"]),
        22 => word(&["Could not load this save.","Chargement impossible.","Spielstand konnte nicht geladen werden.","No se pudo cargar.","Caricamento non riuscito."]),
        27 | 26 | 6 | 8 => word(&["Continue without saving?","Continuer sans sauvegarder ?","Ohne Speichern fortfahren?","\u{bf}Continuar sin guardar?","Continuare senza salvare?"]),
        _ => word(&["Could not save. Try saving again.","Sauvegarde impossible. R\u{e9}essayez.","Speichern fehlgeschlagen. Versuche es erneut.","No se pudo guardar. Int\u{e9}ntalo de nuevo.","Salvataggio non riuscito. Riprova."]),
    };
    let primary = caps.caption(yes,mask)?;
	let secondary = if no!=0 { Some(caps.caption(no,TRIANGLE)?) } else { None };
	Some(Prompt {message,primary,secondary,mask})
}
