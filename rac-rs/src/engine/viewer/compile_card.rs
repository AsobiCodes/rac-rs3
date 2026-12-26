//! An opaque child covers the unpresented swap chain. No GPU or game assets
//! are needed to draw the same stars and moving ring as the arrival overlay.
use std::time::Instant;
use winit::{window::Window,raw_window_handle::{HasWindowHandle,RawWindowHandle}};

#[link(name="user32")]
unsafe extern "system" {
	fn CreateWindowExW(ex:u32,class:*const u16,name:*const u16,style:u32,x:i32,y:i32,w:i32,h:i32,parent:isize,menu:isize,instance:isize,param:*mut core::ffi::c_void)->isize;
	fn DestroyWindow(hwnd:isize)->i32;
	fn GetDC(hwnd:isize)->isize;
	fn ReleaseDC(hwnd:isize,dc:isize)->i32;
	fn MoveWindow(hwnd:isize,x:i32,y:i32,w:i32,h:i32,paint:i32)->i32;
	fn DrawTextW(dc:isize,s:*const u16,len:i32,r:*mut [i32;4],flags:u32)->i32;
}
#[link(name="gdi32")]
unsafe extern "system" {
	fn StretchDIBits(dc:isize,x:i32,y:i32,w:i32,h:i32,sx:i32,sy:i32,sw:i32,sh:i32,data:*const u32,info:*const u32,usage:u32,rop:u32)->i32;
	fn SetBkMode(dc:isize,mode:i32)->i32;
	fn SetTextColor(dc:isize,c:u32)->u32;
	fn SelectObject(dc:isize,obj:isize)->isize;
	fn DeleteObject(obj:isize)->i32;
	fn CreateFontW(height:i32,width:i32,esc:i32,orient:i32,weight:i32,italic:u32,line:u32,strike:u32,charset:u32,out:u32,clip:u32,quality:u32,pitch:u32,name:*const u16)->isize;
}

#[path="registry/card.rs"]
mod plate;

pub struct Card {
	plate:Option<plate::Plate>,
	child:isize,
	size:(i32,i32),
	pixels:Vec<u32>,
	start:Instant,
}

impl Card {
	pub fn new(window:&Window,modern:bool)->Option<Self> {
		let RawWindowHandle::Win32(win)=window.window_handle().ok()?.as_raw() else { return None };
		let class:Vec<_>="STATIC\0".encode_utf16().collect();
		// WS_CHILD | WS_VISIBLE | WS_DISABLED | SS_BLACKRECT. The host keeps input.
		let child=unsafe { CreateWindowExW(0,class.as_ptr(),std::ptr::null(),0x58000004,0,0,1,1,win.hwnd.get(),0,0,std::ptr::null_mut()) };
		(child!=0).then(||Self{plate:super::registry::enabled().then(||plate::Plate::new(modern)),child,size:(0,0),pixels:vec![0;960*540],start:Instant::now()})
	}

	pub fn paint(&mut self,window:&Window) {
        self.paint_stage(window, false);
    }

    pub fn paint_stage(&mut self,window:&Window,world:bool) {
        if !world {
    		if let Some(p)=self.plate.as_mut() { return p.paint(self.child,window,&mut self.size); }
        }
		let s=window.inner_size();
		let (w,h)=(s.width as i32,s.height as i32);
		if w<1 || h<1 {return}
		let (done,total)=super::compile_progress::counts();
		let mut quads=Vec::new();
		super::gpu::arrival::draw(&mut quads,960.,540.,false,self.start.elapsed().as_secs_f32());
		self.pixels.fill(0x050e1d);
		for q in quads.iter().skip(1) {
			let [x,y,a,b]=q.rect;
			let intensity=(q.colour[3]*215.) as u32+30;
			let color=(intensity/2<<16)|(intensity*9/10<<8)|intensity;
			for j in (y as usize)..((y+b).ceil()as usize).min(540) {
				for i in (x as usize)..((x+a).ceil()as usize).min(960) { self.pixels[j*960+i]=color; }
			}
		}
		let end=if world { 280 } else { 280+400*done/total.max(1) };
		for j in 278..(if world {278} else {285}) {
			self.pixels[j*960+280..j*960+680].fill(0x223d54);
			self.pixels[j*960+280..j*960+end].fill(0x45e6d6);
		}
		let info=[40u32,960,(-540i32)as u32,1|(32<<16),0,0,0,0,0,0];
		// SAFETY: this thread created and owns the child. The bitmap is top-down
		// BGRA and both the forty-byte header and the full pixel array live across the call.
		unsafe {
			if self.size!=(w,h) {MoveWindow(self.child,0,0,w,h,0);self.size=(w,h);}
			let dc=GetDC(self.child);
			if dc==0 {return}
			StretchDIBits(dc,0,0,w,h,0,0,960,540,self.pixels.as_ptr(),info.as_ptr(),0,0xcc0020);
			SetBkMode(dc,1);
			let (title,detail) = if world {
                ("Loading level", "Preparing the first picture".to_string())
            } else {
                ("Compiling shaders", format!("{done} / {total} pipeline sets"))
            };
            for (line,y,size,color) in [(title.to_string(),236,27,0xfffcf4), (detail,309,16,0xeec89c)] {
				let face:Vec<_>="Segoe UI\0".encode_utf16().collect();
				let font=CreateFontW(-(size*h/540).max(12),0,0,0,600,0,0,0,1,0,0,5,0,face.as_ptr());
				if font==0 {continue}
				let old=SelectObject(dc,font);
				SetTextColor(dc,color);
				let text:Vec<_>=line.encode_utf16().collect();
				let mut rect=[0,(y-19)*h/540,w,(y+19)*h/540];
				DrawTextW(dc,text.as_ptr(),text.len()as i32,&mut rect,0x825);
				SelectObject(dc,old);
				DeleteObject(font);
			}
			ReleaseDC(self.child,dc);
		}
	}
}
impl Drop for Card {
	fn drop(&mut self) { unsafe { DestroyWindow(self.child); } }
}
