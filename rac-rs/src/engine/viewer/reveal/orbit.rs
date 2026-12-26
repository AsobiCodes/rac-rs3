//! Orbit decoration for the shared, animated level-up scene.
//! The existing shader reads six premultiplied regions of the label atlas.
//! Leave the model, blueprint text, audio, reveal clock and warm-up alone.
use super::ACTIVE;
use crate::level::Texture;

/// Window thread, immediately after present(). No skin state on other packs.
pub fn select(enabled: bool, copy: Option<&[String; 3]>) {
    let copy = copy.filter(|_| enabled);
    ACTIVE.with_borrow_mut(|current| {
        if let Some(show) = current {
            if show.orbit != enabled || show.orbit_copy.as_ref() != copy {
                show.orbit_copy = copy.cloned();
                show.orbit = enabled;
                show.label = None;
            }
        }
    });
}

type Pixel = [u8; 4];
const CLEAR: Pixel = [0; 4];
const ICE: Pixel = [113, 237, 255, 255];
const GOLD: Pixel = [255, 210, 106, 255];
const RAIL: Pixel = [22, 57, 82, 244];
const GLASS: Pixel = [6, 22, 44, 226];

fn rim(x: i32, y: i32) -> Pixel {
    // The last eight texels on each axis are stretched by up_frame.
    let inset = x.min(y).min((x + y - 64) * 7 / 10);
    match inset {
        5..=6 => [37, 97, 120, 180],
        7..=13 => GLASS,
        14..=16 => ICE,
        17..=20 => RAIL,
        21..=24 => [8, 39, 49, 62],
        _ => CLEAR,
    }
}

fn notch(x: i32, y: i32) -> Pixel {
    let edge = (x - 300).abs() + y;
    match (edge, y) {
        (0..=254, 5..=22) if edge > 246 => ICE,
        (0..=246, 5..=18) => GLASS,
        (0..=246, 19..=22) => RAIL,
        (0..=224, 23..=25) => ICE,
        _ => CLEAR,
    }
}

fn plate(x: i32, y: i32) -> Pixel {
    let (a, b) = (x.min(176 - x), y.min(176 - y));
    let edge = a.min(b).min((a + b - 29) * 7 / 10);
    match edge {
        ..=1 => CLEAR,
        2..=4 => ICE,
        5..=9 => RAIL,
        _ if y < 15 && x < 82 => GOLD,
        _ => {
            let t = (84 - y).max(0) as u8;
            [6 + t / 8, 22 + t / 2, 44 + t * 2 / 3, 235]
        }
    }
}

fn badge(x: i32, y: i32) -> Pixel {
    let (u, v) = ((x - 64).abs(), y - 64);
    let r2 = u * u + v * v;
    if r2 > 56 * 56 {
        return CLEAR;
    }
    if r2 >= 51 * 51 {
        return ICE;
    }
    if r2 >= 44 * 44 {
        return RAIL;
    }
    // Two upward chevrons, same centre for both sides of the weapon.
    if u <= 25
        && ([-23, -2]
            .into_iter()
            .any(|dy| (v - dy - u * 2 / 3).abs() < 5))
    {
        GOLD
    } else {
        GLASS
    }
}

pub(super) fn decorate(tex: &mut Texture) {
    if tex.w != 2048 || tex.h != 1024 || tex.rgba.len() != 2048 * 1024 {
        return;
    }
    let mut put = |x: usize, y: usize, pixel: Pixel| tex.rgba[y * 2048 + x] = pixel;
    for y in 0..388 {
        for x in 0..388 {
            let p = rim(x as i32, y as i32);
            put(720 + x, 152 + y, p);
            put(1112 + x, 152 + 387 - y, p);
        }
    }
    for y in 0..90 {
        for x in 0..600 {
            let p = notch(x as i32, y as i32);
            put(720 + x, 552 + y, p);
            put(1328 + x, 552 + y, p);
        }
    }
    for y in 0..177 {
        for x in 0..177 {
            put(1512 + x, 152 + y, plate(x as i32, y as i32));
            if x < 128 && y < 128 {
                put(1704 + x, 152 + y, badge(x as i32, y as i32));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orbit_atlas_preserves_blueprint_and_captions() {
        let marker = [1, 2, 3, 4];
        let mut t = Texture {
            w: 2048,
            h: 1024,
            rgba: vec![marker; 2048 * 1024],
        };
        decorate(&mut t);
        for (i, p) in t.rgba.iter().enumerate() {
            let (x, y) = (i % 2048, i / 2048);
            if x < 720 || !(152..642).contains(&y) {
                assert_eq!(p, &marker);
            }
            assert!(p[..3].iter().all(|c| *c <= p[3]));
        }
        assert_eq!(t.rgba[167 * 2048 + 1010], ICE);
        assert_eq!(t.rgba[(152 + 387 - 15) * 2048 + 1112 + 290], ICE);
    }
}
