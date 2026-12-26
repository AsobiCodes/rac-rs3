use super::*;
use crate::{nm1_native as title,nm1_slots as slots};

fn wr(ram:&mut [u8], p:u32, value:u32) {
	ram[p as usize..p as usize+4].copy_from_slice(&value.to_le_bytes());
}

fn capture(rel:&str) -> Option<Vec<u8>> {
	let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../b22").join(rel);
	std::fs::read(p).ok()
}

#[test]
fn held_acceptance_cannot_answer_a_second_question() {
	for swap in [true,false] {
		for mask in [CROSS,CIRCLE,TRIANGLE] {
			let k = keys(mask,TRIANGLE,swap);
			assert_eq!(button_swap::swap(k.confirm,swap),mask);
			assert_eq!(button_swap::swap(k.alt,swap),TRIANGLE);
		}
	}
	let mut release = false;
	let mut b = 0;
	filter(&mut release,true,CROSS,&mut b);
	assert!(release);
	// Enter now maps to Circle. It is still the same physical press.
	b = CIRCLE;
	filter(&mut release,false,CIRCLE,&mut b);
	assert_eq!(b,0);
	filter(&mut release,false,0,&mut b);
	assert!(!release);
	b = CIRCLE;
	filter(&mut release,false,CIRCLE,&mut b);
	assert_eq!(b,CIRCLE);
	let mut prompt = Prompt {message:"Message".into(),primary:"Yes".into(),secondary:Some("No".into()),mask:CIRCLE};
	assert_eq!(hit(&prompt,PRIMARY.cx(),PRIMARY.cy()),CIRCLE);
	assert_eq!(hit(&prompt,SECONDARY.cx(),SECONDARY.cy()),TRIANGLE);
	assert_eq!(hit(&prompt,640.0,PRIMARY.cy()),0);
	prompt.secondary = None;
	prompt.mask = CROSS;
	assert_eq!(hit(&prompt,SINGLE.cx(),SINGLE.cy()),CROSS);
	assert_eq!(hit(&prompt,220.0,SINGLE.cy()),0);
}

#[test]
fn private_title_card_messages_use_their_own_input_masks() {
	let Some(mut ram) = capture("NM1/dump/nm1_rn/ram_580.bin") else { return };
	assert!(reader::read(&ram,0,0).is_none(),"regular overwrite stays with slots");
	for (msg,mask,needle,dual) in [
		(3,CROSS,"was removed",false),(6,CROSS,"No Memory Card",true),
		(7,TRIANGLE,"Please insert",false),(8,CIRCLE,"Format?",true),
		(15,CIRCLE,"create a Ratchet",true),(19,CROSS,"Format failed!",false),
		(20,CROSS,"Save failed!",false),(21,CROSS,"Insufficient space",true),
		(22,CROSS,"Load failed!",false),(24,CROSS,"Save failed!",false),
		(26,CROSS,"Continue anyway?",true),(27,CROSS,"Continue anyway?",true),
	] {
		wr(&mut ram,title::MSG_W,msg);
		let d = reader::read(&ram,0,0).unwrap();
		assert_eq!(d.owner,Owner::Title);
		let p = d.prompt.unwrap();
		assert_eq!((p.mask,p.secondary.is_some()),(mask,dual));
		assert!(p.message.contains(needle),"message {msg}");
	}
	wr(&mut ram,title::MSG_W,15);
	wr(&mut ram,title::BOX_H+0x11c,0);
	assert!(reader::read(&ram,0,0).unwrap().prompt.is_none(),"unknown input keeps original display");
	wr(&mut ram,slots::BOX,0);
	assert!(reader::read(&ram,0,0).is_none());
}

#[test]
fn private_pause_card_wait_does_not_replace_progress_or_overwrite() {
	let Some(mut ram) = capture("NM3/dump/b_sv/ram_470.bin") else { return };
	let (top,root) = (0x1e06d0,0x47f520);
	for msg in [0,1,13,23,25,29,30,31,32,33,34] {
		wr(&mut ram,title::MSG_W,msg);
		assert!(reader::read(&ram,top,root).is_none());
	}
	for msg in [4,5,6] {
		wr(&mut ram,title::MSG_W,msg);
		let d = reader::read(&ram,top,root).unwrap();
		assert_eq!(d.owner,Owner::Pause);
		let p = d.prompt.unwrap();
		assert_eq!(p.mask,TRIANGLE);
		assert!(p.message.contains("No Memory Card"));
	}
	ram[0x1dff18] = 1;
	for msg in [14,21] {
		wr(&mut ram,title::MSG_W,msg);
		let p = reader::read(&ram,top,root).unwrap().prompt.unwrap();
		assert!(p.message.contains("Please insert"));
		assert_eq!(p.mask,TRIANGLE);
	}
	wr(&mut ram,title::MSG_W,22);
	let p = reader::read(&ram,top,root).unwrap().prompt.unwrap();
	assert_eq!((p.primary.as_str(),p.mask),("Continue",CROSS));
	wr(&mut ram,top,0);
	assert!(reader::read(&ram,top,root).is_none());
}
