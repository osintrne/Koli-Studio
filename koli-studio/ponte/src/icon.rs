//! Le icone, già pronte in `assets/icons.txt`: una riga per icona con il nome, il
//! riquadro e i percorsi SVG con il loro colore (`-` è quello chiesto da koli).

use std::collections::HashMap;
use std::sync::OnceLock;

use swash::zeno::{Fill, Format, Mask as Stencil, Transform};

use crate::font::Table;
use crate::paint::{mix, Mask};

struct Drawing {
    /// Angolo e lato del riquadro.
    x: f32,
    y: f32,
    side: f32,
    /// Il colore, se ne ha uno suo, il percorso e se i buchi si contano pari e dispari.
    parts: Vec<(Option<u32>, &'static str, bool)>,
}

fn drawings() -> &'static HashMap<&'static str, Drawing> {
    static ALL: OnceLock<HashMap<&'static str, Drawing>> = OnceLock::new();
    ALL.get_or_init(|| {
        include_str!("../assets/icons.txt")
            .lines()
            .filter_map(|line| {
                let mut cells = line.split('\t');
                let name = cells.next()?;
                let frame: Vec<f32> = cells
                    .next()?
                    .split(' ')
                    .filter_map(|n| n.parse().ok())
                    .collect();
                let parts = cells
                    .filter_map(|cell| {
                        let (color, path) = cell.split_once(' ')?;
                        let holes = color.ends_with('!');
                        let rgb = color
                            .strip_prefix('#')
                            .and_then(|h| u32::from_str_radix(h, 16).ok());
                        Some((rgb, path, holes))
                    })
                    .collect();
                Some((
                    name,
                    Drawing {
                        x: *frame.first()?,
                        y: *frame.get(1)?,
                        side: frame.get(2)?.max(*frame.get(3)?),
                        parts,
                    },
                ))
            })
            .collect()
    })
}

fn draw(d: &Drawing, path: &str, holes: bool, side: i32, angle: i32) -> Vec<u8> {
    let k = side as f32 / d.side;
    let half = side as f32 / 2.0;
    // Porta il riquadro nel quadrato e lo gira attorno al centro.
    let (sin, cos) = (angle as f32).to_radians().sin_cos();
    let (ox, oy) = (-d.x * k - half, -d.y * k - half);
    let t = Transform {
        xx: k * cos,
        yx: -k * sin,
        xy: k * sin,
        yy: k * cos,
        x: cos * ox - sin * oy + half,
        y: sin * ox + cos * oy + half,
    };
    let mut data = vec![0; (side * side) as usize];
    Stencil::new(path)
        .style(if holes { Fill::EvenOdd } else { Fill::NonZero })
        .transform(Some(t))
        .size(side as u32, side as u32)
        .format(Format::Alpha)
        .render_into(&mut data, None);
    data
}

#[derive(Default)]
pub struct Icons {
    made: Table<Vec<(Option<u32>, u32)>>,
}

impl Icons {
    pub fn new() -> Icons {
        Icons::default()
    }

    pub fn forget(&mut self) {
        self.made.clear();
    }

    /// Le parti di un'icona larga `side` pixel: il colore, se ne ha uno suo, e la forma.
    pub fn parts(
        &mut self,
        name: &str,
        side: i32,
        angle: i32,
        masks: &mut Vec<Mask>,
    ) -> Vec<(Option<u32>, u32)> {
        let angle = angle.rem_euclid(360);
        let mut key = mix(side as u64, angle as u64);
        for &b in name.as_bytes() {
            key = mix(key, u64::from(b));
        }
        if let Some(found) = self.made.get(&key) {
            return found.clone();
        }
        let parts: Vec<_> = drawings()
            .get(name)
            .map(|d| {
                d.parts
                    .iter()
                    .map(|&(color, path, holes)| {
                        masks.push(Mask {
                            w: side,
                            h: side,
                            data: draw(d, path, holes, side, angle),
                            color: false,
                        });
                        (color, (masks.len() - 1) as u32)
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.made.insert(key, parts.clone());
        parts
    }
}

/// L'icona della finestra: il segno dell'app, chiaro, su un quadrato scuro arrotondato.
pub fn app_icon(side: usize) -> Vec<u8> {
    let n = side as f32;
    let r = n * 0.225;
    let inner = (n * 0.66).round() as i32;
    let at = (side as i32 - inner) / 2;
    let mark = drawings()
        .get("mark-fill")
        .and_then(|d| Some(draw(d, d.parts.first()?.1, false, inner, 0)))
        .unwrap_or_default();
    let mut out = Vec::with_capacity(side * side * 4);
    for y in 0..side as i32 {
        for x in 0..side as i32 {
            let q = |v: i32| ((v as f32 + 0.5 - n / 2.0).abs() - (n / 2.0 - r)).max(0.0);
            let d = (q(x) * q(x) + q(y) * q(y)).sqrt() - r;
            let cover = (0.5 - d).clamp(0.0, 1.0);
            let (mx, my) = (x - at, y - at);
            let ink = if mx >= 0 && my >= 0 && mx < inner && my < inner {
                f32::from(mark.get((my * inner + mx) as usize).copied().unwrap_or(0)) / 255.0
            } else {
                0.0
            };
            for (back, front) in [(24.0, 240.0), (24.0, 240.0), (27.0, 242.0)] {
                out.push((back + (front - back) * ink) as u8);
            }
            out.push((cover * 255.0) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ogni icona a 96 pixel in un file, per confrontarle con un altro programma.
    #[test]
    #[ignore = "serve solo a guardare le icone"]
    fn dump() {
        use std::io::Write;
        let mut out = std::fs::File::create(std::env::var("ICONE").unwrap()).unwrap();
        for (name, d) in drawings() {
            for (n, &(_, path, holes)) in d.parts.iter().enumerate() {
                writeln!(out, "{name} {n}").unwrap();
                out.write_all(&draw(d, path, holes, 96, 0)).unwrap();
            }
        }
    }
}
