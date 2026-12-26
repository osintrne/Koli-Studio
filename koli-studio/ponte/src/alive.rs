//! Le forme che si muovono da sole: l'alone della casella dei messaggi, la sfera che
//! appare mentre nasce un progetto e i nove punti di chi sta pensando. Koli le mette in
//! scena una volta; il pittore ridisegna poi solo i loro quadrati, senza svegliarlo.

use crate::paint::Area;

/// L'istante che si sta disegnando.
pub struct Beat {
    /// Secondi dall'avvio.
    pub t: f64,
    pub auras: Vec<Glow>,
    pub orbs: Vec<Ball>,
}

/// Un alone chiesto da koli.
#[derive(Clone, Copy)]
pub struct Aura {
    pub area: Area,
    pub r: f32,
    pub scale: f32,
    /// Da 0, a riposo, a 1, mentre si lavora.
    pub power: f32,
    pub dark: bool,
}

/// Funzione degli errori, con un errore sotto 2 su diecimila.
fn erf(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0
        - (((((1.061_405_4 * t - 1.453_152) * t) + 1.421_413_8) * t - 0.284_496_74) * t
            + 0.254_829_6)
            * t
            * (-x * x).exp();
    y.copysign(x)
}

/// Un'ombra interna: di quanto è spostata, quanto sfuma, quanto è larga e il suo colore.
/// I numeri vengono dalla scheda di riferimento, pixel per pixel (errore medio 0,8 su 255).
struct Inset {
    x: f32,
    y: f32,
    sigma: f32,
    spread: f32,
    color: [f32; 3],
    /// Quanto toglie al bianco, nel tema chiaro.
    shade: [f32; 3],
}

const INSETS: [Inset; 3] = [
    Inset { x: 0.08, y: 0.19, sigma: 5.36, spread: -3.0, color: [117.0, 22.9, 155.2], shade: [58.0, 96.0, 6.0] },
    Inset { x: -11.59, y: -7.47, sigma: 15.45, spread: -4.43, color: [-2.7, 38.8, 73.8], shade: [70.0, 34.0, 0.0] },
    Inset { x: 16.31, y: 0.12, sigma: 30.11, spread: -10.0, color: [12.5, -0.9, 63.6], shade: [30.0, 48.0, 2.0] },
];
const BASE: [f32; 3] = [20.8, 21.5, 20.7];
const PAPER: [f32; 3] = [255.0, 255.0, 255.0];

/// Un alone pronto da disegnare: il buco di ogni ombra, per colonna e per riga.
pub struct Glow {
    area: Area,
    pub r: f32,
    x: [Vec<f32>; 3],
    y: [Vec<f32>; 3],
    color: [[f32; 3]; 3],
    base: [f32; 3],
    line: [f32; 2],
    pub edge: f32,
}

fn hole(n: i32, move_by: f32, sigma: f32, spread: f32) -> Vec<f32> {
    let half = n as f32 / 2.0;
    let (reach, k) = (half - spread, 1.0 / (sigma * std::f32::consts::SQRT_2));
    (0..n)
        .map(|i| {
            let p = i as f32 + 0.5 - half - move_by;
            0.5 * (erf((p + reach) * k) - erf((p - reach) * k))
        })
        .collect()
}

impl Aura {
    pub fn at(&self, turn: f64, t: f64) -> Glow {
        let (sin, cos) = (turn as f32).sin_cos();
        let (w, h) = (self.area.x1 - self.area.x0, self.area.y1 - self.area.y0);
        let breath = (t * 1.35).sin() as f32;
        // A riposo è la scheda di riferimento; al lavoro respira più forte.
        let lift = 1.0 + 0.07 * breath + self.power * (0.34 + 0.16 * breath);
        let mut glow = Glow {
            area: self.area,
            r: self.r,
            x: Default::default(),
            y: Default::default(),
            color: [[0.0; 3]; 3],
            base: if self.dark { BASE } else { PAPER },
            line: if self.dark { [255.0, 0.12] } else { [60.0, 0.10] },
            edge: self.scale.round().max(1.0),
        };
        for (i, s) in INSETS.iter().enumerate() {
            let k = self.scale;
            let (x, y) = (s.x * cos - s.y * sin, s.x * sin + s.y * cos);
            glow.x[i] = hole(w, x * k, s.sigma * k, s.spread * k);
            glow.y[i] = hole(h, y * k, s.sigma * k, s.spread * k);
            glow.color[i] = std::array::from_fn(|c| {
                lift * if self.dark { s.color[c] } else { -s.shade[c] }
            });
        }
        glow
    }
}

impl Glow {
    /// Una riga intera, lontana dal bordo, da `x0` in poi; `noise` si ripete ogni otto pixel.
    pub fn fill(&self, row: &mut [u32], x0: i32, y: i32, noise: [f32; 8]) {
        if row.is_empty() {
            return;
        }
        let (at, cy, n) = ((x0 - self.area.x0) as usize, (y - self.area.y0) as usize, row.len());
        let mut k = self.base;
        let mut m = [[0.0f32; 3]; 3];
        for i in 0..3 {
            for c in 0..3 {
                k[c] += self.color[i][c];
                m[i][c] = self.color[i][c] * self.y[i][cy];
            }
        }
        let [a, b, d] = [0, 1, 2].map(|i| &self.x[i][at..at + n]);
        for (i, out) in row.iter_mut().enumerate() {
            let g = noise[(x0 as usize + i) & 7];
            let part = |c: usize| {
                let v = k[c] - m[0][c] * a[i] - m[1][c] * b[i] - m[2][c] * d[i] + g;
                v.clamp(0.0, 255.0) as i32 as u32
            };
            *out = part(0) << 16 | part(1) << 8 | part(2);
        }
    }

    /// Il colore in `x`, `y`; `depth` è quanto si è dentro il bordo, in pixel.
    #[inline]
    pub fn color(&self, x: i32, y: i32, depth: f32, grain: f32) -> u32 {
        let (cx, cy) = ((x - self.area.x0) as usize, (y - self.area.y0) as usize);
        let mut c = self.base;
        for i in 0..3 {
            let a = 1.0 - self.x[i][cx] * self.y[i][cy];
            for (c, k) in c.iter_mut().zip(self.color[i]) {
                *c += a * k;
            }
        }
        // Il filo di luce sul bordo.
        let line = (self.edge + 0.5 - depth).clamp(0.0, 1.0) * self.line[1];
        let part = |v: f32| (v + (self.line[0] - v) * line + grain).clamp(0.0, 255.0) as u32;
        part(c[0]) << 16 | part(c[1]) << 8 | part(c[2])
    }
}

/// La sfera: tre ombre interne che girano. È il "Generating Orb" di Space UI (MIT) rifatto
/// per questa finestra, con gli stessi colori, misure e tempi.
#[derive(Clone, Copy)]
pub struct Orb {
    pub area: Area,
}

const STEPS: usize = 256;

pub struct Ball {
    cx: f32,
    cy: f32,
    r: f32,
    sin: f32,
    cos: f32,
    /// Dal basso in alto: spostamento, colore e quanto è pieno il buco a ogni distanza.
    layers: [(f32, [f32; 3], Vec<f32>); 3],
    far: f32,
}

/// Un disco di raggio `r` sfumato di `sigma`, a ogni distanza dal centro fino a `far`.
fn soft_disc(r: f32, sigma: f32, far: f32) -> Vec<f32> {
    const N: usize = 40;
    let k = 1.0 / (sigma * std::f32::consts::SQRT_2);
    (0..=STEPS)
        .map(|i| {
            let d = far * i as f32 / STEPS as f32;
            let (a, b) = ((d - 3.6 * sigma).max(-r), (d + 3.6 * sigma).min(r));
            if a >= b {
                return 0.0;
            }
            let step = (b - a) / N as f32;
            let mut sum = 0.0;
            for j in 0..N {
                let x = a + (j as f32 + 0.5) * step;
                let z = (x - d) / sigma;
                sum += (-0.5 * z * z).exp() * erf((r * r - x * x).max(0.0).sqrt() * k);
            }
            sum * step / (sigma * 2.506_628_3)
        })
        .collect()
}

impl Orb {
    pub fn at(&self, t: f64) -> Ball {
        let side = (self.area.x1 - self.area.x0) as f32;
        let (r, s) = (side / 2.0, side / 180.0);
        let p = (t / 2.0).fract() as f32;
        let u = if p < 0.5 { p * 2.0 } else { 2.0 - p * 2.0 };
        let go = |a: f32, b: f32| a + (b - a) * u;
        let tint = |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|i| go(a[i], b[i]));
        let (sin, cos) = (90.0 + 360.0 * p).to_radians().sin_cos();
        let far = r + 60.0 * s;
        Ball {
            cx: (self.area.x0 + self.area.x1) as f32 / 2.0,
            cy: (self.area.y0 + self.area.y1) as f32 / 2.0,
            r,
            sin,
            cos,
            layers: [
                (go(60.0, 40.0) * s, tint([71.0, 30.0, 236.0], [49.0, 30.0, 128.0]), soft_disc(r, 30.0 * s, far)),
                (20.0 * s, tint([173.0, 95.0, 255.0], [214.0, 10.0, 71.0]), soft_disc(r, go(15.0, 5.0) * s, far)),
                (10.0 * s, [255.0; 3], soft_disc(r, 10.0 * s, far)),
            ],
            far,
        }
    }
}

impl Ball {
    /// Il colore sopra `under` in `x`, `y`.
    #[inline]
    pub fn over(&self, x: i32, y: i32, under: u32, alpha: f32, grain: f32) -> u32 {
        let (dx, dy) = (x as f32 + 0.5 - self.cx, y as f32 + 0.5 - self.cy);
        let cover = (self.r + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0) * alpha;
        if cover <= 0.0 {
            return under;
        }
        let (lx, ly) = (self.cos * dx + self.sin * dy, self.cos * dy - self.sin * dx);
        let mut c = [
            (under >> 16 & 255) as f32,
            (under >> 8 & 255) as f32,
            (under & 255) as f32,
        ];
        for (off, tint, table) in &self.layers {
            let ey = ly - off;
            let at = ((lx * lx + ey * ey).sqrt() / self.far * STEPS as f32).min(STEPS as f32 - 0.01);
            let i = at as usize;
            let full = table[i] + (table[i + 1] - table[i]) * (at - i as f32);
            let a = (1.0 - full).clamp(0.0, 1.0) * cover;
            for (c, t) in c.iter_mut().zip(tint) {
                *c += (t - *c) * a;
            }
        }
        let part = |v: f32| (v + grain).clamp(0.0, 255.0) as u32;
        part(c[0]) << 16 | part(c[1]) << 8 | part(c[2])
    }
}

/// Un punto del "LatticeLoader" di React Bits: opacità e misura in un certo istante.
#[derive(Clone, Copy)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    /// Quando si accende, in millisecondi, e quanto dura un giro. Zero: è il buco al centro.
    pub delay: f32,
    pub cycle: f32,
}

/// La curva `cubic-bezier(0.4, 0, 0.3, 1)`.
fn smooth(x: f32) -> f32 {
    let curve = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..14 {
        let mid = (lo + hi) / 2.0;
        if curve(0.4, 0.3, mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    curve(0.0, 1.0, (lo + hi) / 2.0)
}

impl Spot {
    /// Opacità e raggio.
    pub fn at(&self, t: f64) -> (f32, f32) {
        const IDLE: f32 = 0.15;
        if self.cycle == 0.0 {
            return (IDLE * 0.47, self.r);
        }
        let cycle = f64::from(self.cycle);
        let p = ((t * 1000.0 - f64::from(self.delay)).rem_euclid(cycle) / cycle) as f32;
        let up = if p < 0.18 {
            smooth(p / 0.18)
        } else if p < 0.42 {
            1.0
        } else if p < 0.62 {
            1.0 - smooth((p - 0.42) / 0.20)
        } else {
            0.0
        };
        (IDLE + (1.0 - IDLE) * up, self.r * (0.78 + 0.22 * up))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L'alone fermo è la scheda di riferimento: gli stessi pixel misurati sull'immagine.
    #[test]
    fn aura_is_the_reference() {
        let aura = Aura {
            area: Area { x0: 8, y0: 8, x1: 168, y1: 74 },
            r: 16.0,
            scale: 1.0,
            power: 0.0,
            dark: true,
        };
        let glow = aura.at(0.0, 0.0);
        for (x, y, want) in [
            (9, 40, [51, 33, 103]),
            (12, 40, [36, 26, 79]),
            (30, 40, [26, 23, 50]),
            (150, 40, [22, 32, 54]),
            (163, 40, [31, 45, 92]),
            (120, 66, [25, 36, 72]),
            (120, 72, [48, 47, 113]),
        ] {
            let depth = (x - 8).min(167 - x).min(y - 8).min(73 - y) as f32 + 0.5;
            let c = glow.color(x, y, depth, 0.0);
            let got = [c >> 16 & 255, c >> 8 & 255, c & 255];
            for i in 0..3 {
                let far = (got[i] as i32 - want[i]).abs();
                assert!(far <= 9, "{x},{y}: {got:?} invece di {want:?}");
            }
        }
    }

    #[test]
    fn disc_is_full_inside_and_empty_outside() {
        let table = soft_disc(90.0, 5.0, 150.0);
        assert!((table[0] - 1.0).abs() < 0.01);
        assert!(table[STEPS] < 0.001);
        let edge = table[(90.0 / 150.0 * STEPS as f32) as usize];
        assert!((edge - 0.5).abs() < 0.04, "{edge}");
    }

    #[test]
    fn spots_light_up_in_turn() {
        let spot = Spot { x: 0.0, y: 0.0, r: 3.0, delay: 0.0, cycle: 864.0 };
        assert!(spot.at(0.0).0 < 0.2);
        assert!(spot.at(0.864 * 0.3).0 > 0.99);
        assert!(spot.at(0.864 * 0.8).0 < 0.2);
    }
}
