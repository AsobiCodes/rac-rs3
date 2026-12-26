//! CPU-only presentation. The window owner paints the child DC while the
//! render worker owns the device. Fit the art without distorting its aspect.
use super::*;
use winit::window::Window;

pub(crate) struct Plate {
    pixels: Vec<u32>,
    orbit: bool,
    opened: std::time::Instant,
}

impl Plate {
    pub(crate) fn new(modern: bool) -> Self {
        if modern {
            if let Ok(img) = crate::texpack::png::load(include_bytes!("orbit.png")) {
                if img.w == 1280 && img.h == 720 && img.levels[0].len() == 1280 * 720 * 4 {
                    let pixels = img.levels[0]
                        .chunks_exact(4)
                        .map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]]))
                        .collect();
                    return Self {
                        pixels,
                        orbit: true,
                        opened: std::time::Instant::now(),
                    };
                }
            }
        }
        Self {
            pixels: vec![0x0b1017; 1280 * 720],
            orbit: false,
            opened: std::time::Instant::now(),
        }
    }

    pub(crate) fn paint(&mut self, child: isize, window: &Window, old: &mut (i32, i32)) {
        let size = window.inner_size();
        let (w, h) = (size.width as i32, size.height as i32);
        if w < 1 || h < 1 {
            return;
        }
        let (n, m) = super::super::registry::counts();
        let (x, y) = if self.orbit { (860, 627) } else { (480, 377) };
        // The highlight only shows activity. Completed segments always
        // follow real work, even during a long individual driver call.
        let pulse = self.opened.elapsed().as_millis() / 120;
        let highlight = if pulse%8 < 4 {0xffcf6a} else {0xbf9354};
        for j in 0..10 {
            let colour = if m == 0 {
                if j == (pulse%10) as usize {highlight} else {0x35546c}
            } else if (j + 1) * m <= 10 * n {
                0x65ddf3
            } else if j * m <= 10 * n {
                highlight
            } else {
                0x35546c
            };
            for row in y..y + 5 {
                let left = row * 1280 + x + 32 * j;
                self.pixels[left..left + 28].fill(colour);
            }
        }
        let scale = (w as f32 / 1280.).min(h as f32 / 720.);
        let (dw, dh) = ((1280. * scale) as i32, (720. * scale) as i32);
        let (l, t) = ((w - dw) / 2, (h - dh) / 2);
        let info = [
            40u32,
            1280,
            (-720i32) as u32,
            1 | (32 << 16),
            0,
            0,
            0,
            0,
            0,
            0,
        ];
        // Same child HWND lifetime and GDI object ownership as the legacy card.
        unsafe {
            if *old != (w, h) {
                MoveWindow(child, 0, 0, w, h, 0);
                *old = (w, h);
            }
            let dc = GetDC(child);
            if dc == 0 {
                return;
            }
            if l > 0 || t > 0 {
                for (a, b, c, e) in [
                    (0, 0, l, h),
                    (l + dw, 0, w - l - dw, h),
                    (l, 0, dw, t),
                    (l, t + dh, dw, h - t - dh),
                ] {
                    if c > 0 && e > 0 {
                        PatBlt(dc, a, b, c, e, 0x42);
                    }
                }
            }
            StretchDIBits(
                dc,
                l,
                t,
                dw,
                dh,
                0,
                0,
                1280,
                720,
                self.pixels.as_ptr(),
                info.as_ptr(),
                0,
                0xcc0020,
            );
            SetBkMode(dc, 1);
            let line = |s: &str, cx: i32, cy: i32, pt: i32, col: u32| {
                let face: Vec<_> = "Segoe UI\0".encode_utf16().collect();
                let font = CreateFontW(
                    -((pt as f32 * scale).round() as i32).max(1),
                    0,
                    0,
                    0,
                    600,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    5,
                    0,
                    face.as_ptr(),
                );
                if font == 0 {
                    return;
                }
                let prev = SelectObject(dc, font);
                SetTextColor(dc, col);
                let text: Vec<_> = s.encode_utf16().collect();
                let mut rect = [
                    l + (cx - 300) * dw / 1280,
                    t + (cy - 24) * dh / 720,
                    l + (cx + 300) * dw / 1280,
                    t + (cy + 24) * dh / 720,
                ];
                DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut rect, 0x825);
                SelectObject(dc, prev);
                DeleteObject(font);
            };
            let counter = if m == 0 { format!("Setup {n} of 4") }
                else if n == m { "Ready".to_owned() }
                else { format!("{n} of {m}") };
            if self.orbit {
                line(&counter, 1144, 601, 17, 0xf6e7bd);
            } else {
                line("Compiling shaders", 640, 338, 28, 0xfffcf6);
                line(&counter, 640, 414, 19, 0xf6e7bd);
            }
            // [P83] A long start is the first one of this version or driver: say so, and how long it still takes.
            if let Some((first, second)) = patience(self.opened.elapsed().as_secs(), n, m) {
                let (cx, cy) = if self.orbit { (1010, 677) } else { (640, 456) };
                line(&first, cx, cy, 15, 0xf6e7bd);
                line(&second, cx, cy + 20, 15, 0xf6e7bd);
            }
            // [P85] NVIDIA's licence for the DLSS files asks for this line at the start.
            line("Uses NVIDIA DLSS. NVIDIA RTX\u{2122} is a trademark of NVIDIA Corporation.", 320, 700, 12, 0xb8ae96);
            ReleaseDC(child, dc);
        }
    }
}

/// The two lines under the bar once the start takes longer than 25 s. The time left is a straight line through the work done so far.
fn patience(secs: u64, n: usize, m: usize) -> Option<(String, String)> {
    if secs < 25 || (m != 0 && n >= m) {
        return None;
    }
    let left = if m > 0 && n * 10 >= m {
        let min = (secs * (m - n) as u64 / n as u64).div_ceil(60);
        format!("About {min} minute{} left", if min == 1 { "" } else { "s" })
    } else {
        "This can take a few minutes".to_owned()
    };
    let why = if crate::driver_store::afresh() { "The shader store was full and is made again, only once" } else { "First start: preparing your graphics card, only once" };
    Some((why.to_owned(), left))
}

#[cfg(test)]
mod tests {
    use super::patience;

    #[test]
    fn a_long_start_says_how_long() {
        assert_eq!(patience(10, 1, 373), None);
        assert_eq!(patience(60, 2, 0).unwrap().1, "This can take a few minutes");
        assert_eq!(patience(300, 100, 200).unwrap().1, "About 5 minutes left");
        assert_eq!(patience(300, 373, 373), None);
    }
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn PatBlt(dc: isize, x: i32, y: i32, w: i32, h: i32, op: u32) -> i32;
}
