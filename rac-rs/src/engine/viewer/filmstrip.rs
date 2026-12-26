//! Find-out (off): the pictures really presented one after another, without holding the game as a capture does. `RAC_TUNE`
//! `strip_from=F` (field), `strip_n=N` (pictures, at most 240), folder `RAC_STRIP_DIR`: each picture is copied into a buffer in the
//! frame's own commands; all are written at the end (sNNN.png), with a `strip:` line per picture (time, field, blend, camera).
use super::Camera;
use std::sync::Mutex;
use std::time::Instant;

struct Shot { ms: f32, note: Note, buf: wgpu::Buffer, w: u32, h: u32, bgr: bool }
type Note = (u64, f32, [f32; 6]);

struct Strip { t0: Option<Instant>, note: Option<Note>, order: u64, done: bool, shots: Vec<Shot> }

static S: Mutex<Strip> = Mutex::new(Strip { t0: None, note: None, order: 0, done: false, shots: Vec::new() });

fn wanted() -> usize {
	(crate::devtune::f32("strip_n", 0.) as usize).min(240)
}

/// The pack, before a world picture is drawn: its field, its place between two fields, its camera.
pub fn note(cam: Option<&Camera>, field: u64, blend: Option<f32>) {
	if wanted() == 0 { return; }
	let mut s = S.lock().unwrap_or_else(|e| e.into_inner());
	let g = crate::serve::generation();
	if s.order != g { *s = Strip { t0: None, note: None, order: g, done: false, shots: Vec::new() }; }
	s.note = cam.map(|c| (crate::serve::rel(field), blend.unwrap_or(1.), [c.pos[0], c.pos[1], c.pos[2], c.yaw, c.pitch, c.tan_half]));
}

/// The end of a frame: copies the window's picture; one picture after the last one, all are written.
pub(crate) fn copy(device: &wgpu::Device, enc: &mut wgpu::CommandEncoder, tex: &wgpu::Texture) {
	let n = wanted();
	if n == 0 { return; }
	let mut s = S.lock().unwrap_or_else(|e| e.into_inner());
	let Some(note) = s.note.take().filter(|x| !s.done && x.0 as f32 >= crate::devtune::f32("strip_from", 0.)) else { return };
	if s.shots.len() >= n {
		s.done = true;
		let shots = std::mem::take(&mut s.shots);
		drop(s);
		return write(device, &shots);
	}
	let (w, h) = (tex.width(), tex.height());
	let row = (w * 4).next_multiple_of(256);
	let buf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("strip"), size: row as u64 * h as u64, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
	enc.copy_texture_to_buffer(tex.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } }, tex.size());
	let ms = s.t0.get_or_insert_with(Instant::now).elapsed().as_secs_f32() * 1000.;
	let bgr = matches!(tex.format(), wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
	s.shots.push(Shot { ms, note, buf, w, h, bgr });
}

fn write(device: &wgpu::Device, shots: &[Shot]) {
	let dir = std::env::var("RAC_STRIP_DIR").unwrap_or_else(|_| ".".into());
	let _ = std::fs::create_dir_all(&dir);
	for (i, s) in shots.iter().enumerate() {
		s.buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
		if crate::viewer::gpu_lost::poll(&device, super::gpu_errors::read_wait()).is_err() { return eprintln!("strip: readback failed at {i}"); }
		let Ok(data) = s.buf.slice(..).get_mapped_range() else { return eprintln!("strip: no data at {i}") };
		let row = (s.w * 4).next_multiple_of(256) as usize;
		let rgb = data.chunks_exact(row).flat_map(|r| r[..s.w as usize * 4].chunks_exact(4)).flat_map(|p| if s.bgr { [p[2], p[1], p[0]] } else { [p[0], p[1], p[2]] }).collect();
		let _ = std::fs::write(format!("{dir}/s{i:03}.png"), crate::render::png(&crate::render::Image { w: s.w as usize, h: s.h as usize, rgb }));
		let (f, t, c) = s.note;
		eprintln!("strip: {i} ms {:.2} field {f} t {t:.3} cam {:.4} {:.4} {:.4} {:.5} {:.5} {:.5}", s.ms, c[0], c[1], c[2], c[3], c[4], c[5]);
	}
	eprintln!("strip: {} pictures in {dir}", shots.len());
}
