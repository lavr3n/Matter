//! The title as the game's menu has it: its logo, and under it lines of square letters in the
//! manner of the edition's badge. The letters are drawn here, dot by dot.
use eframe::egui::{Color32, CornerRadius, Image, Pos2, Rect, TextureHandle, Ui, Vec2, pos2, vec2};

/// Five dots wide, seven high, a row in each number's low five bits.
fn letter(c: char) -> [u8; 7] {
    match c {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [31, 4, 4, 4, 4, 4, 31],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 21, 19, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        _ => [0; 7],
    }
}
fn width(text: &str) -> f32 {
    text.chars().map(|c| if c == ' ' { 4.0 } else { 6.0 }).sum::<f32>() - 1.0
}
/// `text` from its top left corner, `dot` points to a dot: a dark edge, a shaded foot, a face.
fn blocks(ui: &Ui, at: Pos2, dot: f32, text: &str, face: Color32, foot: Color32) {
    let p = ui.painter();
    let every = |draw: &dyn Fn(Rect)| {
        let mut x = at.x;
        for c in text.chars() {
            for (y, row) in letter(c).into_iter().enumerate() {
                for n in (0..5).filter(|n| row >> (4 - n) & 1 == 1) {
                    draw(Rect::from_min_size(pos2(x + n as f32 * dot, at.y + y as f32 * dot), Vec2::splat(dot)));
                }
            }
            x += dot * if c == ' ' { 4.0 } else { 6.0 };
        }
    };
    let edge = dot * 0.85;
    every(&|r| { p.rect_filled(Rect::from_min_max(r.min - Vec2::splat(edge), r.max + vec2(edge, edge + dot * 0.8)), CornerRadius::ZERO, Color32::from_rgb(8, 9, 12)); });
    every(&|r| { p.rect_filled(r.translate(vec2(0.0, dot * 0.75)), CornerRadius::ZERO, foot); });
    // A hair wider than a dot, so no seams show between them.
    every(&|r| { p.rect_filled(r.expand2(vec2(0.3, 0.3)), CornerRadius::ZERO, face); });
}
/// The whole title, `wide` points across.
pub fn title(ui: &Ui, at: Pos2, wide: f32, logo: Option<&TextureHandle>, accent: Color32) {
    let stone = (Color32::from_rgb(222, 214, 210), Color32::from_rgb(122, 112, 110));
    let high = wide * 44.0 / 256.0;
    match logo {
        Some(t) => Image::new(t).paint_at(ui, Rect::from_min_size(at, vec2(wide, high))),
        None => blocks(ui, at + vec2(8.0, 8.0), (wide - 16.0) / width("MINECRAFT"), "MINECRAFT", stone.0, stone.1),
    }
    let shade = |v: u8| (f32::from(v) * 0.5) as u8;
    let foot = Color32::from_rgb(shade(accent.r()), shade(accent.g()), shade(accent.b()));
    let dot = wide / 250.0;
    let line = |text: &str, y: f32, dot: f32, face, foot| blocks(ui, pos2(at.x + (wide - width(text) * dot) / 2.0, at.y + y), dot, text, face, foot);
    line("RUST EDITION", high - dot * 3.0, dot, stone.0, stone.1);
    line("MATTER LAUNCHER", high + dot * 9.5, dot, accent, foot);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_of_the_title_is_drawn() {
        for c in "MINECRAFT RUST EDITION MATTER LAUNCHER".chars().filter(|c| *c != ' ') {
            assert!(letter(c).iter().any(|row| *row != 0) && letter(c).iter().all(|row| *row < 32), "{c}");
        }
        assert_eq!(width("II"), 11.0);
    }
}
