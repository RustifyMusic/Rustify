//! The Rustify mark, an R whose bowl holds a play triangle. Drawn here so that the window icon and
//! the interface need no image files. The same shape is in `assets/`.
use eframe::egui::{Color32, ColorImage};

const SIZE: f32 = 512.0;
const LETTER: &[(f32, f32)] = &[
    (112.0, 80.0),
    (264.0, 80.0),
    (352.0, 152.0),
    (352.0, 208.0),
    (300.0, 254.0),
    (382.0, 432.0),
    (286.0, 432.0),
    (218.0, 274.0),
    (198.0, 274.0),
    (198.0, 432.0),
    (112.0, 432.0),
];
const TRIANGLE: &[(f32, f32)] = &[(198.0, 145.0), (198.0, 219.0), (267.0, 182.0)];
const ORANGE: Color32 = Color32::from_rgb(240, 116, 62);
const PLATE: Color32 = Color32::from_rgb(18, 18, 18);

/// Whether a point is inside a polygon, by counting the edges to its right.
fn inside(shape: &[(f32, f32)], (x, y): (f32, f32)) -> bool {
    let ends = shape.iter().cycle().skip(1);
    let crossed = shape.iter().zip(ends).filter(|((x1, y1), (x2, y2))| {
        (*y1 > y) != (*y2 > y) && x < (x2 - x1) * (y - y1) / (y2 - y1) + x1
    });
    crossed.count() % 2 == 1
}

fn on_plate((x, y): (f32, f32)) -> bool {
    let radius = 112.0;
    let past = |v: f32| (radius - v).max(v - (SIZE - radius)).max(0.0);
    past(x).hypot(past(y)) <= radius
}

/// The mark in `side` × `side` pixels, optionally on its dark plate.
pub fn image(side: usize, plate: bool) -> ColorImage {
    const STEPS: usize = 4;
    let mut pixels = Vec::with_capacity(side * side);
    for index in 0..side * side {
        let (mut letter, mut ground) = (0, 0);
        for step in 0..STEPS * STEPS {
            let at = |pixel: usize, step: usize| {
                (pixel as f32 + (step as f32 + 0.5) / STEPS as f32) * SIZE / side as f32
            };
            let point = (at(index % side, step % STEPS), at(index / side, step / STEPS));
            if inside(LETTER, point) && !inside(TRIANGLE, point) {
                letter += 1;
            } else if plate && on_plate(point) {
                ground += 1;
            }
        }
        let covered = letter + ground;
        let mix = |a: u8, b: u8| {
            ((usize::from(a) * letter + usize::from(b) * ground) / covered.max(1)) as u8
        };
        pixels.push(Color32::from_rgba_unmultiplied(
            mix(ORANGE.r(), PLATE.r()),
            mix(ORANGE.g(), PLATE.g()),
            mix(ORANGE.b(), PLATE.b()),
            (covered * 255 / (STEPS * STEPS)) as u8,
        ));
    }
    ColorImage::new([side, side], pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_has_a_letter_a_hole_and_clear_corners() {
        let bare = image(64, false);
        let at = |image: &ColorImage, x: usize, y: usize| image.pixels()[y * 64 + x];
        assert_eq!(at(&bare, 18, 30), ORANGE);
        assert_eq!(at(&bare, 27, 22).a(), 0, "the triangle is open");
        let icon = image(64, true);
        assert_eq!(at(&icon, 27, 22), PLATE);
        assert_eq!(at(&icon, 0, 0).a(), 0);
    }
}
