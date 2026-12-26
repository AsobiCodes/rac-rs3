//! Transient presentation events. The loader callback can run on the EE thread.
//! Never wait for rendering there. The window owns the clock and the draw resources.
mod blueprint;
pub mod finish;
mod model;
mod modern;
pub mod orbit;
mod motion;
use super::*;
#[derive(Clone, Copy)]
pub enum Pattern {
    Matrix,
    Axial,
    Shell,
    Fan,
    Wrench,
}

pub(super) fn topology(meshes: &HashMap<u32, Mesh>) -> HashMap<u32, Vec<[u32; 3]>> {
    meshes
        .iter()
        .filter(|(_, m)| !m.positions.is_empty())
        .map(|(&id, m)| (id, m.faces.iter().map(|(_, f)| *f).collect()))
        .collect()
}

pub struct Callout {
    pub title: String,
    pub detail: &'static str,
    pub point: [f32; 3],
}
pub struct Assembly {
    pub parts: [Callout; 4],
    pub pattern: Pattern,
    pub mesh: &'static [u8],
    pub mount: Option<[f32; 3]>,
}
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

pub struct Award {
    name: String,
    from: u8,
    to: u8,
}
static EVENTS: Mutex<VecDeque<Award>> = Mutex::new(VecDeque::new());
struct Show {
    class: u32,
    basis: fn([f32; 3]) -> [f32; 3],
    assembly: Assembly,
    rig: Option<motion::Rig>,
    sections: Option<motion::segments::Sections>,
    pins: Option<[usize; 4]>,
    award: Award,
    start: Instant,
    t: f32,
    label: Option<wgpu::BindGroup>,
    orbit: bool,
    orbit_copy: Option<[String; 3]>,
}
thread_local! { static ACTIVE: RefCell<Option<Show>> = const { RefCell::new(None) }; }

pub fn parse(id: &str, msg: &str) -> Option<Award> {
    if !matches!(id, "arsenal-mastery" | "arsenal-mastery-2016") {
        return None;
    }
    let mut parts = msg.strip_prefix("rac.upgrade ")?.split_ascii_whitespace();
    let name = parts.next()?;
    let from = parts.next()?.parse().ok()?;
    let to = parts.next()?.parse().ok()?;
    if parts.next().is_some() || from == 0 || from >= to || to > 99 || name.len() > 32 {
        return None;
    }
    Some(Award {
        name: name.into(),
        from,
        to,
    })
}

pub(crate) fn event(id: &str, msg: &str) {
    if let Some(a) = parse(id, msg) {
        enqueue(a);
    }
}

/// A retail purchase has no XP levels. Zero is reserved for this internal event.
pub fn gold_upgrade(name: &str) {
    enqueue(Award {
        name: name.into(),
        from: 0,
        to: 5,
    });
}

fn enqueue(a: Award) {
    let mut q = EVENTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(prior) = q.iter_mut().find(|e| e.name == a.name) {
        prior.to = prior.to.max(a.to);
    } else if q.len() < 2 {
        q.push_back(a);
    }
}

pub fn advance(
    modern: bool,
    model: fn(&str) -> Option<u32>,
    basis: fn([f32; 3]) -> [f32; 3],
    assembly: fn(&str, u8) -> Assembly,
    audio: Option<&mut crate::audio::Audio>,
) -> bool {
    ACTIVE.with_borrow_mut(|current| {
        if !modern {
            *current = None;
            EVENTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
            return false;
        }
        if let Some(s) = current {
            static RECORD: OnceLock<bool> = OnceLock::new();
            s.t = if *RECORD.get_or_init(|| {
                std::env::var_os("RAC_TEST_CLOCK").is_some()
                    && std::env::var_os("RAC_SHOT_SEQ").is_some()
            }) {
                s.t + 1.0 / 60.0
            } else {
                s.start.elapsed().as_secs_f32()
            };
            if s.t < DURATION {
                return true;
            }
            *current = None;
        }
        let Some(award) = EVENTS.lock().unwrap_or_else(|e| e.into_inner()).pop_front() else {
            return false;
        };
        let Some(class) = model(&award.name) else {
            return false;
        };
        eprintln!(
            "upgrade: {} {} -> {} class {class}",
            award.name, award.from, award.to
        );
        let assembly = assembly(&award.name, award.to);
        if let Some(a) = audio {
            play_cue(a, assembly.pattern, 1.0);
        }
        *current = Some(Show::new(class, award, basis, assembly));
        true
    })
}

pub const DURATION: f32 = 5.85;

pub fn play_cue(a: &mut crate::audio::Audio, pattern: Pattern, gain: f32) {
    static CUE: OnceLock<crate::audio::Clip> = OnceLock::new();
    static MATRIX: OnceLock<crate::audio::Clip> = OnceLock::new();
    static SHELL: OnceLock<crate::audio::Clip> = OnceLock::new();
    static FAN: OnceLock<crate::audio::Clip> = OnceLock::new();
    // Bart, 68 Workshop Sounds (CC0), recorded tools and impacts only.
    let (slot, pcm): (_, &[u8]) = match pattern {
        Pattern::Matrix => (&MATRIX, include_bytes!("reveal_matrix.pcm")),
        Pattern::Shell => (&SHELL, include_bytes!("reveal_shell.pcm")),
        Pattern::Fan | Pattern::Wrench => (&FAN, include_bytes!("reveal_fan.pcm")),
        Pattern::Axial => (&CUE, include_bytes!("reveal.pcm")),
    };
    let cue = slot.get_or_init(|| crate::audio::Clip {
        rate: 44100,
        loop_start: None,
        reverb: false,
        pcm: std::sync::Arc::new(
            pcm.chunks_exact(2)
                .map(|p| i16::from_le_bytes([p[0], p[1]]))
                .collect(),
        ),
    });
    a.play(cue, 0.82 * gain.clamp(0., 1.), 0.0);
}

impl Show {
    fn new(class: u32, award: Award, basis: fn([f32; 3]) -> [f32; 3], assembly: Assembly) -> Self {
        Show {
            class,
            assembly,
            rig: None,
            sections: None,
            pins: None,
            award,
            basis,
            start: Instant::now(),
            t: 0.0,
            label: None,
            orbit: false,
            orbit_copy: None,
        }
    }
}

/// A pack with separate game and window threads owns the hold clock.
/// Its window supplies a scene-local preview and a monotonic presentation time.
pub fn present(
    class: u32,
    name: &str,
    levels: [u8; 2],
    basis: fn([f32; 3]) -> [f32; 3],
    t: f32,
    assembly: impl FnOnce() -> Assembly,
) {
    ACTIVE.with_borrow_mut(|current| {
        let [from, to] = levels;
        if current.as_ref().is_none_or(|s| {
            s.class != class
                || s.award.name != name
                || s.award.to != to
                || s.award.from != from
                || s.t > t
        }) {
            *current = Some(Show::new(
                class,
                Award {
                    name: name.into(),
                    from,
                    to,
                },
                basis,
                assembly(),
            ));
        }
        if let Some(s) = current {
            s.t = t;
        }
    });
}

pub fn dismiss() {
    ACTIVE.with_borrow_mut(|current| *current = None);
}

/// [b73 U] A pack's opt-in (default off: R&C1 / R&C2 keep their order): while a reveal shows, nothing drawn after the HUD
/// pass (menu model, item previews, the mods' layer, the modern UI pass with every Modern page) is drawn over it.
static COVER_UI: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn cover_ui(on: bool) {
    COVER_UI.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The reveal covers the whole window this frame (window thread: the draw that presents it).
pub(in crate::viewer) fn covering() -> bool {
    COVER_UI.load(std::sync::atomic::Ordering::Relaxed) && ACTIVE.with_borrow(|c| c.is_some())
}

/// [b73 U] The bounded hold of a pack's game thread (the loop R&C2's `Channel::wait` and R&C3's `upgrade::hold` share): sleeps
/// in steps of at most 8 ms until `end`, while `still()` holds and `quit` is not set. Never waits on the window. True = it held.
pub fn wait_tail(end: Instant, quit: &std::sync::atomic::AtomicBool, still: impl Fn() -> bool) -> bool {
    let mut held = false;
    while still() && !quit.load(std::sync::atomic::Ordering::Relaxed) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        held = true;
        std::thread::sleep(left.min(std::time::Duration::from_millis(8)));
    }
    held
}

fn caption(a: &Award, parts: &[Callout; 4], orbit: bool, copy: Option<&[String; 3]>) -> crate::level::Texture {
    use crate::ui::{font::FontSet, prim::FontRole};
    let (w, h) = (2048, 1024);
    let mut rgba = vec![[0u8; 4]; w * h];
    let font = FontSet::get();
    use crate::ui::kit::skin2::col;
    let role = FontRole::Condensed;
    let mut line = |text: &str, base: f32, size: f32, tracking: f32, ink: crate::ui::prim::Rgba| {
        let run = font.place(role, size, tracking / size, text);
        let xscale = (1240.0 / run.width).min(1.0);
        for (c, x) in run.chars {
            let Some(g) = outline(font, role, c, size, xscale, 0.0) else {
                continue;
            };
            let b = g.px_bounds();
            g.draw(|i, j, v| {
                let dy = b.min.y + j as f32;
                let x = (1024.0 + (x - run.width * 0.5) * xscale + b.min.x + i as f32) as i32;
                let y = (base + dy) as i32;
                if x >= 0 && x < w as i32 && y >= 0 && y < h as i32 {
                    let p = &mut rgba[y as usize * w + x as usize];
                    *p = [ink.r, ink.g, ink.b, p[3].max((v * 255.0) as u8)];
                }
            });
        }
    };
    if let Some([title, message, lv]) = copy {
        use crate::ui::orbit::paint;
        // The shader's title chevrons start at +/-304 atlas pixels.
        let title = title.to_uppercase();
        let em = font.place(role, 1., 0.06, &title).width.max(1.);
        let px = (576. / em).min(49.);
        line(&title, 125., px, px * 0.06, paint::WHITE);
        let em = font.place(role, 1., 0., message).width.max(1.);
        line(message, 840., (1230. / em).clamp(38., 96.), 0., paint::GOLD);
        line(&format!("{lv} {}    \u{bb}    {lv} {}", a.from, a.to), 928., 59., 2., paint::ICE);
    } else {
        line("WEAPON UPGRADED", 125.0, 49.0, 7.0, if orbit { crate::ui::orbit::paint::WHITE } else { col::TEXT });
        line(
            &a.name.replace('_', " ").to_uppercase(),
            859.0,
            134.0,
            2.5,
            if orbit { crate::ui::orbit::paint::GOLD } else { col::GOLD },
        );
        line(
            &if a.from == 0 {
                "GOLD EDITION".to_string()
            } else {
                format!("LV {}    »    LV {}", a.from, a.to)
            },
            928.0,
            59.0,
            2.0,
            if orbit { crate::ui::orbit::paint::ICE } else { col::CYAN },
        );
    }
    let mut atlas = crate::level::Texture { w, h, rgba };
    blueprint::lettering(&mut atlas, parts);
    if orbit { self::orbit::decorate(&mut atlas); } else { modern::decorate(&mut atlas); }
    atlas
}

/// [b71 A] The outline of `c` in role `r` at an em of `em_px` pixels, its width scaled by `xs`, the pen `sub_x` px right of the
/// origin (baseline at y 0); None = no ink. (notes's `FontSet::outline`; this tree's font has no fallback face.)
pub(super) fn outline(
    font: &crate::ui::font::FontSet,
    r: crate::ui::prim::FontRole,
    c: char,
    em_px: f32,
    xs: f32,
    sub_x: f32,
) -> Option<ab_glyph::OutlinedGlyph> {
    use ab_glyph::{point, Font, Glyph, PxScale};
    let f = font.font(r);
    let s = font.px_scale(r, em_px);
    f.outline_glyph(Glyph {
        id: f.glyph_id(c),
        scale: PxScale { x: s.x * xs, y: s.y },
        position: point(sub_x, 0.0),
    })
}

/// [b71 A] A pack with its own hold clock (`present`) takes the mods' upgrade lines here: (name, from, to).
pub fn next_event() -> Option<(String, u8, u8)> {
    let a = EVENTS.lock().unwrap_or_else(|e| e.into_inner()).pop_front()?;
    Some((a.name, a.from, a.to))
}

fn ease(x: f32) -> f32 {
    let u = x.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

impl Gpu {
    pub(in crate::viewer) fn pass_reveal(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        scene: &Scene,
        sw: f32,
        sh: f32,
    ) -> bool {
        ACTIVE.with_borrow_mut(|current| {
            let Some(show) = current else { return false };
            let Some((batch, centre, radius)) = scene.previews.get(&show.class) else {
                eprintln!("upgrade: missing preview {}", show.class);
                *current = None;
                return false;
            };
            let (Some(src), Some(tris)) = (scene.preview_models.get(&show.class), scene.preview_triangles.get(&show.class)) else {
                eprintln!("upgrade: preview {} has no kept model", show.class);
                *current = None;
                return false;
            };
            let t = show.t;
            let [_, _, w, h] = self.upscale.hud_rect([0.0, 0.0, sw, sh]);
            let aspect = w / h;
            let page = ((show.award.to - 1) / 5) * 5;
            let steps = [
                show.award.from.saturating_sub(page) as f32,
                (show.award.to - page) as f32,
            ];
            let label = show.label.get_or_insert_with(|| {
                self.upload(
                    Some(&caption(&show.award, &show.assembly.parts, show.orbit, show.orbit_copy.as_ref())),
                    &self.clamp_sampler,
                )
            });
            let mut quad = [
                (-1., 1.),
                (-1., -1.),
                (1., 1.),
                (1., 1.),
                (-1., -1.),
                (1., -1.),
            ]
            .map(|(x, y)| Vertex {
                pos: [x, y, 1.0],
                uv: [0.5 + x * aspect * 0.25, 0.5 - y * 0.5],
                normal: [0.; 3],
                colour: [0.; 4],
                light: [t, aspect, steps[0], steps[1]],
            });
            let upload = |verts: &[Vertex]| {
                let bytes = bytemuck::cast_slice(verts);
                let vb = super::targets::buffer(
                    &self.device,
                    "upgrade",
                    bytes,
                    wgpu::BufferUsages::VERTEX,
                );
                self.queue.write_buffer(&vb, 0, bytes);
                vb
            };

            let mounted = show.assembly.mount.is_some();
            let matrix = matches!(show.assembly.pattern, Pattern::Matrix);
            let cam = motion::Camera::new(t, aspect, mounted, matrix);
            if !mounted && show.sections.is_none() {
                show.sections = Some(motion::segments::Sections::new(
                    src,
                    tris,
                    *centre,
                    *radius,
                    show.basis,
                    show.assembly.pattern,
                ));
            }
            let projected = cam.model(
                src,
                *centre,
                *radius,
                show.basis,
                show.assembly.mount,
                show.sections.as_ref(),
            );
            let mesh = upload(&projected);
            let anchors = if mounted {
                cam.shell_pins()
            } else {
                let pins = *show.pins.get_or_insert_with(|| {
                    blueprint::attach(src, show.basis, &show.assembly.parts)
                });
                pins.map(|k| {
                    let p = projected[k].pos;
                    [p[0] * aspect, p[1]]
                })
            };
            // The plane's texture coordinates are reconstructed in the shader.
            for v in &mut quad {
                v.colour = [anchors[0][0], anchors[0][1], anchors[1][0], anchors[1][1]];
                v.normal = [anchors[2][0], anchors[2][1], 0.];
                v.uv = anchors[3];
            }
            let plane = upload(&quad);
            pass.set_viewport(0., 0., w, h, 0., 1.);
            pass.set_scissor_rect(0, 0, w as u32, h as u32);
            pass.set_pipeline(&self.hud_pipeline[5]);
            pass.set_bind_group(0, &self.ubind, &[]);
            pass.set_bind_group(1, &*label, &[]);
            pass.set_vertex_buffer(0, plane.slice(..));
            pass.draw(0..6, 0..1);
            pass.set_pipeline(&self.hud_pipeline[6]);
            pass.set_vertex_buffer(0, mesh.slice(..));
            pass.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            for d in &batch.draws {
                pass.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
                pass.draw_indexed(d.start..d.start + d.count, 0, 0..1);
            }
            if mounted {
                let rig = show
                    .rig
                    .get_or_insert_with(|| motion::Rig::new(self, show.assembly.mesh));
                rig.draw(self, pass, &cam);
            }
            pass.set_pipeline(&self.hud_pipeline[7]);
            pass.set_vertex_buffer(0, plane.slice(..));
            pass.set_bind_group(1, &*label, &[]);
            pass.draw(0..6, 0..1);
            true
        })
    }
}
