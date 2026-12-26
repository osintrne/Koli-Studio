//! Il disegno. Ogni comando di koli finisce in una lista; `show` divide la finestra in
//! quadrati, ridisegna in parallelo solo quelli in cui la lista è cambiata e li mostra.
//! Se non cambia niente, non costa niente.

use std::time::{Duration, Instant};

use rayon::prelude::*;

use crate::alive::{Aura, Beat, Glow, Orb, Spot};
use crate::font::Fonts;
use crate::icon::Icons;
use crate::screen::Screen;
use crate::sign::{self, Piece};
use crate::window::{frame_time, DESK};

/// Il lato di un quadrato, in pixel.
const TILE: i32 = 64;

/// Un rettangolo in pixel; `x1` e `y1` sono esclusi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Area {
    pub fn meet(self, o: Area) -> Area {
        Area {
            x0: self.x0.max(o.x0),
            y0: self.y0.max(o.y0),
            x1: self.x1.min(o.x1),
            y1: self.y1.min(o.y1),
        }
    }

    pub fn is_empty(self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }

    fn grow(self, n: i32) -> Area {
        Area {
            x0: self.x0 - n,
            y0: self.y0 - n,
            x1: self.x1 + n,
            y1: self.y1 + n,
        }
    }

    fn holds(self, o: Area) -> bool {
        self.x0 <= o.x0 && self.y0 <= o.y0 && self.x1 >= o.x1 && self.y1 >= o.y1
    }
}

/// Una lettera o un'icona già disegnata: quanto copre ogni pixel, o i suoi colori.
pub struct Mask {
    pub w: i32,
    pub h: i32,
    /// Un byte per pixel, o quattro (rosso, verde, blu, opacità) se `color`.
    pub data: Vec<u8>,
    pub color: bool,
}

#[derive(Clone, Copy)]
enum Shape {
    Fill { r: f32 },
    Ring { r: f32, t: i32 },
    /// Lo spazio tra gli angoli arrotondati e quelli vivi.
    Corners { r: f32 },
    /// Un'ombra; `whole` se si vede anche sotto ciò che la fa, che è ancora trasparente.
    Shadow { r: f32, sigma: f32, whole: bool },
    Fade { to: u32, down: bool },
    Mask { id: u32, boost: bool },
    /// Un cerchio in un punto qualsiasi, anche tra due pixel.
    Dot { x: f32, y: f32, r: f32 },
    /// Le forme che si muovono da sole: il numero è la loro posizione in lista.
    Aura(u32),
    Orb(u32),
    Spot(Spot),
}

impl Shape {
    fn alive(self) -> bool {
        matches!(self, Shape::Aura(_) | Shape::Orb(_) | Shape::Spot(_))
    }
}

#[derive(Clone, Copy)]
struct Cmd {
    area: Area,
    /// La parte che si vede.
    seen: Area,
    /// Opacità, rosso, verde, blu.
    color: u32,
    shape: Shape,
    hash: u64,
}

pub struct Painter {
    pub fonts: Fonts,
    pub icons: Icons,
    masks: Vec<Mask>,
    list: Vec<Cmd>,
    clips: Vec<Area>,
    /// L'opacità di tutto ciò che si disegna, per le dissolvenze.
    fades: Vec<f64>,
    scale: f64,
    w: i32,
    h: i32,
    frame: Vec<u32>,
    frame_size: (i32, i32),
    hashes: Vec<u64>,
    tiles: Vec<Vec<u32>>,
    screen: Screen,
    shown: Instant,
    /// Le forme vive di questa immagine e i quadrati in cui stanno.
    auras: Vec<Aura>,
    orbs: Vec<Orb>,
    moving: Vec<bool>,
    /// Ciò che sta sotto le forme vive, quadrato per quadrato: tra un'immagine di koli e
    /// l'altra non cambia, e non serve ridisegnarlo. Vuoto se non si sa.
    under: Vec<Vec<u32>>,
    /// Se c'è qualcosa di veloce: allora si va al ritmo dello schermo.
    quick: bool,
    born: Instant,
    /// L'ultimo battito, e di quanto è girato l'alone fino a lì.
    beaten: f64,
    turn: f64,
    pictures: Vec<Picture>,
}

/// Un'immagine data da koli o dal browser, e la sua copia già alla misura giusta.
struct Picture {
    w: i32,
    h: i32,
    /// Rosso, verde, blu, opacità.
    px: Vec<u8>,
    serial: u32,
    /// Dove sta la copia tra le forme, con quale misura e angolo, e di quale versione.
    mask: Option<(u32, i32, i32, i32, u32)>,
}

/// Mescola un numero in un'impronta: numeri piccoli e vicini danno impronte lontane.
pub fn mix(h: u64, v: u64) -> u64 {
    (h ^ v.wrapping_mul(0x9e37_79b9_7f4a_7c15))
        .rotate_left(27)
        .wrapping_mul(0x94d0_49bb_1331_11eb)
        .wrapping_add(0x52dc_e729)
}

fn pack(a: i32, b: i32) -> u64 {
    (a as u32 as u64) << 32 | b as u32 as u64
}

impl Painter {
    pub fn new() -> Painter {
        Painter {
            fonts: Fonts::new(),
            icons: Icons::new(),
            masks: Vec::new(),
            list: Vec::new(),
            clips: Vec::new(),
            fades: Vec::new(),
            scale: 1.0,
            w: 0,
            h: 0,
            frame: Vec::new(),
            frame_size: (0, 0),
            hashes: Vec::new(),
            tiles: Vec::new(),
            screen: Screen::default(),
            shown: Instant::now(),
            auras: Vec::new(),
            orbs: Vec::new(),
            moving: Vec::new(),
            under: Vec::new(),
            quick: false,
            born: Instant::now(),
            beaten: 0.0,
            turn: 0.0,
            pictures: Vec::new(),
        }
    }

    /// Comincia una nuova immagine, tutta di un colore.
    pub fn begin(&mut self, color: i64) {
        let (w, h) = DESK.size();
        (self.w, self.h) = (w as i32, h as i32);
        self.scale = DESK.scale();
        self.list.clear();
        self.clips.clear();
        self.fades.clear();
        self.auras.clear();
        self.orbs.clear();
        self.quick = false;
        // Con zoom e scale diverse le lettere si accumulano: ogni tanto si ricomincia.
        if self.masks.len() > 24_000 {
            self.masks.clear();
            self.fonts.forget();
            self.icons.forget();
            for p in &mut self.pictures {
                p.mask = None;
            }
        }
        self.fonts.tick();
        let all = self.all();
        self.push(all, color as u32 | 0xff00_0000, Shape::Fill { r: 0.0 }, 0);
    }

    fn all(&self) -> Area {
        Area {
            x0: 0,
            y0: 0,
            x1: self.w,
            y1: self.h,
        }
    }

    fn px(&self, v: f64) -> i32 {
        (v * self.scale).round() as i32
    }

    fn area(&self, x: f64, y: f64, w: f64, h: f64) -> Area {
        let (x0, y0) = (self.px(x), self.px(y));
        Area {
            x0,
            y0,
            // Ciò che è sottile non sparisce.
            x1: self.px(x + w).max(x0 + i32::from(w > 0.0)),
            y1: self.px(y + h).max(y0 + i32::from(h > 0.0)),
        }
    }

    fn seen(&self, area: Area) -> Area {
        area.meet(*self.clips.last().unwrap_or(&self.all()))
    }

    fn push(&mut self, area: Area, color: u32, shape: Shape, salt: u64) {
        let seen = match shape {
            Shape::Shadow { sigma, .. } => area.grow((sigma * 3.0).ceil() as i32),
            _ => area,
        };
        let seen = self.seen(seen);
        let mut color = color;
        if let Some(&f) = self.fades.last() {
            let a = f64::from(color >> 24) * f;
            color = (color & 0x00ff_ffff) | (a.round() as u32) << 24;
        }
        if seen.is_empty() || (color >> 24 == 0 && !matches!(shape, Shape::Fade { .. })) {
            return;
        }
        let kind = match shape {
            Shape::Fill { r } => mix(1, u64::from(r.to_bits())),
            Shape::Ring { r, t } => mix(mix(2, u64::from(r.to_bits())), t as u64),
            Shape::Corners { r } => mix(3, u64::from(r.to_bits())),
            Shape::Shadow { r, sigma, whole } => mix(
                mix(4 + 16 * u64::from(whole), u64::from(r.to_bits())),
                u64::from(sigma.to_bits()),
            ),
            Shape::Fade { to, down } => mix(mix(5, u64::from(to)), u64::from(down)),
            Shape::Mask { id, .. } => mix(6, u64::from(id)),
            Shape::Dot { x, y, r } => mix(
                mix(mix(7, u64::from(x.to_bits())), u64::from(y.to_bits())),
                u64::from(r.to_bits()),
            ),
            Shape::Aura(_) => 8,
            Shape::Orb(_) => 9,
            Shape::Spot(s) => mix(mix(10, u64::from(s.delay.to_bits())), u64::from(s.r.to_bits())),
        };
        let mut hash = mix(kind, salt);
        for v in [
            pack(area.x0, area.y0),
            pack(area.x1, area.y1),
            pack(seen.x0, seen.y0),
            pack(seen.x1, seen.y1),
            u64::from(color),
        ] {
            hash = mix(hash, v);
        }
        self.list.push(Cmd {
            area,
            seen,
            color,
            shape,
            hash,
        });
    }

    fn radius(&self, area: Area, r: f64) -> f32 {
        let half = (area.x1 - area.x0).min(area.y1 - area.y0) as f32 / 2.0;
        ((r * self.scale) as f32).clamp(0.0, half)
    }

    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64, color: i64) {
        let area = self.area(x, y, w, h);
        let r = self.radius(area, r);
        self.push(area, color as u32, Shape::Fill { r }, 0);
    }

    pub fn corners(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64, color: i64) {
        let area = self.area(x, y, w, h);
        let r = self.radius(area, r);
        self.push(area, color as u32, Shape::Corners { r }, 0);
    }

    pub fn shadow(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64, blur: f64, color: i64) {
        let area = self.area(x, y, w, h);
        let r = self.radius(area, r);
        let sigma = (blur * self.scale / 2.0).max(0.5) as f32;
        let whole = self.fades.last().is_some_and(|&f| f < 1.0);
        self.push(area, color as u32, Shape::Shadow { r, sigma, whole }, 0);
    }

    pub fn fade(&mut self, x: f64, y: f64, w: f64, h: f64, from: i64, to: i64, down: bool) {
        let area = self.area(x, y, w, h);
        let to = to as u32;
        self.push(area, from as u32, Shape::Fade { to, down }, 0);
    }

    pub fn clip(&mut self, x: f64, y: f64, w: f64, h: f64) {
        let area = self.area(x, y, w, h);
        let mut area = self.seen(area);
        // Vuoto resta vuoto, senza misure negative.
        area.x1 = area.x1.max(area.x0);
        area.y1 = area.y1.max(area.y0);
        self.clips.push(area);
    }

    pub fn unclip(&mut self) {
        self.clips.pop();
    }

    pub fn dim(&mut self, by: f64) {
        let before = self.fades.last().copied().unwrap_or(1.0);
        self.fades.push(before * by.clamp(0.0, 1.0));
    }

    pub fn undim(&mut self) {
        self.fades.pop();
    }

    /// Un cerchio con il centro in `x`, `y`.
    pub fn dot(&mut self, x: f64, y: f64, r: f64, color: i64) {
        let k = self.scale;
        let (x, y, r) = ((x * k) as f32, (y * k) as f32, (r * k) as f32);
        self.push(round_area(x, y, r), color as u32, Shape::Dot { x, y, r }, 0);
    }

    /// La casella dei messaggi con la luce che le gira dentro.
    #[allow(clippy::too_many_arguments)]
    pub fn aura(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64, power: f64, dark: bool) {
        let area = self.area(x, y, w, h);
        let r = self.radius(area, r);
        self.auras.push(Aura {
            area,
            r,
            scale: self.scale as f32,
            power: power as f32,
            dark,
        });
        let at = self.auras.len() as u32 - 1;
        let salt = mix(u64::from(r.to_bits()), u64::from(dark));
        self.push(area, 0xff00_0000, Shape::Aura(at), mix(salt, (power * 64.0) as u64));
    }

    /// La sfera che gira, con il centro in `x`, `y`.
    pub fn orb(&mut self, x: f64, y: f64, size: f64) {
        let area = self.area(x - size / 2.0, y - size / 2.0, size, size);
        // Resta tonda anche quando le misure si arrotondano.
        let side = (area.x1 - area.x0).min(area.y1 - area.y0);
        let area = Area { x1: area.x0 + side, y1: area.y0 + side, ..area };
        if side < 8 {
            return;
        }
        self.orbs.push(Orb { area });
        self.quick = true;
        let at = self.orbs.len() as u32 - 1;
        self.push(area, 0xffff_ffff, Shape::Orb(at), 0);
    }

    /// I nove punti di chi sta pensando: `x`, `y` è l'angolo in alto a sinistra.
    pub fn lattice(&mut self, x: f64, y: f64, cell: f64, gap: f64, color: i64) {
        // Il disegno "orbit" 3x3: il giro parte in alto a sinistra e il centro resta spento.
        const TURN: [Option<f32>; 9] = [
            Some(0.0), Some(1.0), Some(2.0),
            Some(7.0), None, Some(3.0),
            Some(6.0), Some(5.0), Some(4.0),
        ];
        const STEP: f32 = 90.0 * 1.2;
        self.quick = true;
        for (i, unit) in TURN.iter().enumerate() {
            let (col, row) = ((i % 3) as f64, (i / 3) as f64);
            let spot = Spot {
                x: ((x + col * (cell + gap) + cell / 2.0) * self.scale) as f32,
                y: ((y + row * (cell + gap) + cell / 2.0) * self.scale) as f32,
                r: (cell / 2.0 * self.scale) as f32,
                delay: unit.unwrap_or(0.0) * STEP,
                cycle: if unit.is_some() { 8.0 * STEP } else { 0.0 },
            };
            self.push(round_area(spot.x, spot.y, spot.r), color as u32, Shape::Spot(spot), 0);
        }
    }

    /// Mette da parte un'immagine; con `id` sostituisce quella vecchia. Ritorna il numero.
    pub fn keep(&mut self, id: i64, w: i32, h: i32, px: Vec<u8>) -> i64 {
        if let Some(p) = usize::try_from(id).ok().and_then(|k| self.pictures.get_mut(k)) {
            let serial = p.serial.wrapping_add(1);
            *p = Picture { w, h, px, serial, mask: p.mask };
            return id;
        }
        self.pictures.push(Picture { w, h, px, serial: 0, mask: None });
        self.pictures.len() as i64 - 1
    }

    /// Una copia dell'immagine con il lato lungo di `most` pixel al massimo; zero è intera.
    pub fn sized(&self, id: i64, most: i64) -> Option<(i32, i32, Vec<u8>)> {
        let p = usize::try_from(id).ok().and_then(|k| self.pictures.get(k))?;
        let long = i64::from(p.w.max(p.h));
        if most <= 0 || long <= most {
            return Some((p.w, p.h, p.px.clone()));
        }
        let part = |v: i32| ((i64::from(v) * most + long / 2) / long).max(1) as i32;
        let (w, h) = (part(p.w), part(p.h));
        Some((w, h, shrink(&p.px, p.w, p.h, w, h, 0.0)))
    }

    /// Larghezza e altezza di un'immagine.
    pub fn picture_size(&self, id: i64) -> (i32, i32) {
        usize::try_from(id)
            .ok()
            .and_then(|k| self.pictures.get(k))
            .map_or((0, 0), |p| (p.w, p.h))
    }

    /// Un'immagine dentro un rettangolo con gli angoli arrotondati.
    pub fn picture(&mut self, id: i64, x: f64, y: f64, w: f64, h: f64, r: f64) {
        let area = self.area(x, y, w, h);
        let r = self.radius(area, r);
        if self.seen(area).is_empty() {
            return;
        }
        let Some(p) = usize::try_from(id).ok().and_then(|k| self.pictures.get_mut(k)) else {
            return;
        };
        let (w, h) = (area.x1 - area.x0, area.y1 - area.y0);
        let want = (w, h, r.round() as i32, p.serial);
        let at = match p.mask {
            Some((at, mw, mh, mr, serial)) if (mw, mh, mr, serial) == want => at,
            old => {
                let mask = Mask { w, h, data: shrink(&p.px, p.w, p.h, w, h, r), color: true };
                let at = match old {
                    Some((at, ..)) => {
                        self.masks[at as usize] = mask;
                        at
                    }
                    None => {
                        self.masks.push(mask);
                        self.masks.len() as u32 - 1
                    }
                };
                p.mask = Some((at, want.0, want.1, want.2, want.3));
                at
            }
        };
        let serial = u64::from(p.serial);
        self.push(area, 0xffff_ffff, Shape::Mask { id: at, boost: false }, mix(11, serial));
    }

    /// Una riga di testo con il centro delle maiuscole a `y`. `spans` sono coppie
    /// (dove finisce, colore): vuoto vuol dire tutto di `color`.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        s: &str,
        x: f64,
        y: f64,
        style: i64,
        size: f64,
        color: i64,
        spans: &[i64],
    ) {
        if s.is_empty() || self.scale <= 0.0 {
            return;
        }
        let clip = self.seen(self.all());
        let em = size * self.scale;
        let base = (y * self.scale + em * 0.358).round() as i32;
        if clip.is_empty() || f64::from(base) + em < f64::from(clip.y0) || f64::from(base) - em * 1.5 > f64::from(clip.y1)
        {
            return;
        }
        let run = self.fonts.run(s, style, size);
        let from = (x * self.scale).round();
        let mut k = 0;
        for g in &run.glyphs {
            let at = from + f64::from(g.x) * self.scale;
            if at > f64::from(clip.x1) {
                break;
            }
            if at + em * 3.0 < f64::from(clip.x0) {
                continue;
            }
            while k + 1 < spans.len() && i64::from(g.byte) >= spans[k] {
                k += 2;
            }
            let color = spans.get(k + 1).copied().unwrap_or(color) as u32;
            let cell = at.floor();
            let sub = ((at - cell) * 4.0) as u8;
            let Some(ink) = self.fonts.glyph(g.face, g.id, em as f32, sub, &mut self.masks) else {
                continue;
            };
            let m = &self.masks[ink.mask as usize];
            let x0 = cell as i32 + ink.left;
            let y0 = base - ink.top - (f64::from(g.y) * self.scale).round() as i32;
            let area = Area {
                x0,
                y0,
                x1: x0 + m.w,
                y1: y0 + m.h,
            };
            let boost = luma(color) > 110;
            self.push(
                area,
                color,
                Shape::Mask {
                    id: ink.mask,
                    boost,
                },
                0,
            );
        }
    }

    /// Un'icona con il centro in `x`, `y`, girata di `angle` gradi.
    pub fn icon(&mut self, name: &str, x: f64, y: f64, size: f64, color: i64, angle: f64) {
        let side = self.px(size).max(1);
        let area = {
            let x0 = (x * self.scale - f64::from(side) / 2.0).round() as i32;
            let y0 = (y * self.scale - f64::from(side) / 2.0).round() as i32;
            Area {
                x0,
                y0,
                x1: x0 + side,
                y1: y0 + side,
            }
        };
        if self.seen(area).is_empty() {
            return;
        }
        let parts = self
            .icons
            .parts(name, side, angle.round() as i32, &mut self.masks);
        for (own, id) in parts {
            // I colori dell'icona seguono l'opacità chiesta.
            let color = match own {
                Some(rgb) => rgb | (color as u32 & 0xff00_0000),
                None => color as u32,
            };
            self.push(area, color, Shape::Mask { id, boost: false }, 0);
        }
    }

    /// Un pezzo di cornice o un blocco del terminale, nella sua casella.
    pub fn sign(&mut self, code: i64, x: f64, y: f64, w: f64, h: f64, color: i64) {
        let cell = self.area(x, y, w, h);
        let thin = (self.scale.round() as i32).max(1);
        let color = color as u32;
        for piece in sign::pieces(code, cell, thin) {
            match piece {
                Piece::Fill(a) => self.push(a.meet(cell), color, Shape::Fill { r: 0.0 }, 0),
                Piece::Shade(a, n) => {
                    let color = color & 0x00ff_ffff | (color >> 24) * n / 8 << 24;
                    self.push(a, color, Shape::Fill { r: 0.0 }, 0);
                }
                Piece::Bend(a) => {
                    let r = (cell.x1 - cell.x0).min(cell.y1 - cell.y0) as f32 / 2.0;
                    let seen = self.seen(cell);
                    self.clips.push(seen);
                    self.push(a, color, Shape::Ring { r, t: thin }, 0);
                    self.clips.pop();
                }
            }
        }
    }

    /// Disegna i quadrati cambiati e ritorna quali righe e colonne coprono.
    fn render(&mut self) -> Vec<Area> {
        let beat = self.beat();
        let (w, h) = (self.w, self.h);
        let (tw, th) = ((w + TILE - 1) / TILE, (h + TILE - 1) / TILE);
        let count = (tw * th) as usize;
        let fresh = self.frame_size != (w, h);
        if fresh {
            self.frame_size = (w, h);
            self.frame.clear();
            self.frame.resize((w * h) as usize, 0);
        }
        self.tiles.iter_mut().for_each(Vec::clear);
        self.tiles.resize_with(count, Vec::new);
        let mut hashes = vec![0xcbf2_9ce4_8422_2325u64; count];
        self.moving.clear();
        self.moving.resize(count, false);
        for (i, c) in self.list.iter().enumerate() {
            // Dentro un bordo o sotto un'ombra non c'è niente da disegnare.
            let hollow = match c.shape {
                Shape::Ring { r, t } => Some(c.area.grow(-(r.ceil() as i32).max(t))),
                Shape::Corners { r } => Some(c.area.grow(-(r.ceil() as i32))),
                Shape::Shadow { r, whole: false, .. } => {
                    Some(c.area.grow(-(r.ceil() as i32) - 2))
                }
                _ => None,
            };
            for ty in c.seen.y0 / TILE..=(c.seen.y1 - 1) / TILE {
                for tx in c.seen.x0 / TILE..=(c.seen.x1 - 1) / TILE {
                    let part = tile(tx, ty).meet(c.seen);
                    if hollow.is_some_and(|a| a.holds(part)) {
                        continue;
                    }
                    let k = (ty * tw + tx) as usize;
                    hashes[k] = mix(hashes[k], c.hash);
                    self.tiles[k].push(i as u32);
                    if c.shape.alive() {
                        self.moving[k] = true;
                    }
                }
            }
        }
        let old = std::mem::replace(&mut self.hashes, hashes);
        // Uguali a prima: di questi al massimo si muove ciò che è vivo.
        let same: Vec<bool> =
            (0..count).map(|k| !fresh && old.get(k) == Some(&self.hashes[k])).collect();
        let changed: Vec<bool> = (0..count).map(|k| self.moving[k] || !same[k]).collect();
        self.repaint(&changed, &beat, &same)
    }

    /// Ridisegna i quadrati segnati e ritorna le zone che coprono.
    fn repaint(&mut self, changed: &[bool], beat: &Beat, same: &[bool]) -> Vec<Area> {
        let (w, h) = (self.w, self.h);
        let (tw, th) = ((w + TILE - 1) / TILE, (h + TILE - 1) / TILE);
        let mut areas = Vec::new();
        for ty in 0..th {
            let mut from = None;
            for tx in 0..=tw {
                let dirty = tx < tw && changed[(ty * tw + tx) as usize];
                match (dirty, from) {
                    (true, None) => from = Some(tx),
                    (false, Some(f)) => {
                        areas.push(
                            Area {
                                x0: f * TILE,
                                y0: ty * TILE,
                                x1: tx * TILE,
                                y1: (ty + 1) * TILE,
                            }
                            .meet(self.all()),
                        );
                        from = None;
                    }
                    _ => {}
                }
            }
        }
        let (list, tiles, masks) = (&self.list, &self.tiles, &self.masks);
        let work = |(ty, (px, under)): (usize, (&mut [u32], &mut [Vec<u32>]))| {
            let ty = ty as i32;
            let mut band = Band {
                px,
                w: w as usize,
                y0: ty * TILE,
            };
            for tx in 0..tw {
                let k = (ty * tw + tx) as usize;
                if !changed[k] {
                    continue;
                }
                let (all, below) = (tile(tx, ty), &mut under[tx as usize]);
                let mut rest = &tiles[k][..];
                if same[k] {
                    let first = rest.iter().position(|&i| list[i as usize].shape.alive());
                    let (still, alive) = rest.split_at(first.unwrap_or(rest.len()));
                    if below.is_empty() {
                        for &i in still {
                            band.draw(&list[i as usize], all, masks, beat);
                        }
                        band.save(all, below);
                    } else {
                        band.load(all, below);
                    }
                    rest = alive;
                } else {
                    below.clear();
                }
                for &i in rest {
                    band.draw(&list[i as usize], all, masks, beat);
                }
            }
        };
        let row = (w * TILE) as usize;
        self.under.resize_with(tiles.len(), Vec::new);
        let n = tw as usize;
        let new = (0..changed.len()).filter(|&k| changed[k] && !same[k]).count();
        // Per pochi quadrati, o per le sole forme vive, non vale la pena svegliare altri fili.
        if new > 6 {
            let under = self.under.par_chunks_mut(n);
            self.frame.par_chunks_mut(row).zip(under).enumerate().for_each(work);
        } else {
            let under = self.under.chunks_mut(n);
            self.frame.chunks_mut(row).zip(under).enumerate().for_each(work);
        }
        areas
    }

    /// L'istante di adesso, con l'alone girato di quanto serve.
    fn beat(&mut self) -> Beat {
        let t = self.born.elapsed().as_secs_f64();
        let past = (t - self.beaten).clamp(0.0, 0.1);
        self.beaten = t;
        let power = self.auras.iter().map(|a| a.power).fold(0.0, f32::max);
        // Un giro in dieci secondi a riposo, in tre e mezzo mentre si lavora.
        self.turn += past * (0.63 + 1.17 * f64::from(power));
        Beat {
            t,
            auras: self.auras.iter().map(|a| a.at(self.turn, t)).collect(),
            orbs: self.orbs.iter().map(|o| o.at(t)).collect(),
        }
    }

    /// Tra quanto tempo le forme vive vanno ridisegnate; niente se non ce ne sono.
    pub fn next_beat(&self) -> Option<Duration> {
        if !self.moving.contains(&true) || !DESK.visible() {
            return None;
        }
        let every = if self.quick {
            frame_time()
        } else if DESK.focused() {
            Duration::from_millis(33)
        } else {
            return None;
        };
        let since = self.born.elapsed().as_secs_f64() - self.beaten;
        Some(every.saturating_sub(Duration::from_secs_f64(since.max(0.0))))
    }

    /// Ridisegna le sole forme vive, sull'ultima immagine.
    pub fn live(&mut self) -> Result<(), String> {
        let (w, h) = DESK.size();
        if self.frame_size != (w as i32, h as i32) || self.tiles.len() != self.moving.len() {
            return Ok(());
        }
        let beat = self.beat();
        let changed = std::mem::take(&mut self.moving);
        let areas = self.repaint(&changed, &beat, &changed);
        self.moving = changed;
        if areas.is_empty() {
            return Ok(());
        }
        self.blit(&areas)
    }

    /// Mostra l'immagine. Con `pace` aspetta il prossimo ritmo dello schermo: serve
    /// quando ne segue subito un'altra.
    pub fn show(&mut self, pace: bool) -> Result<(), String> {
        if self.w > 0 && self.h > 0 {
            let areas = self.render();
            if !areas.is_empty() {
                self.blit(&areas)?;
            }
        }
        DESK.done((self.w as u32, self.h as u32));
        if pace {
            #[cfg(windows)]
            // SAFETY: nessun argomento; aspetta che il compositore abbia finito.
            unsafe {
                windows_sys::Win32::Graphics::Dwm::DwmFlush();
            }
            let next = self.shown + frame_time().mul_f64(0.92);
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
        }
        self.shown = Instant::now();
        Ok(())
    }

    /// Mostra di nuovo l'ultima immagine.
    pub fn again(&mut self) -> Result<(), String> {
        let (w, h) = self.frame_size;
        if w > 0 && h > 0 {
            self.blit(&[Area {
                x0: 0,
                y0: 0,
                x1: w,
                y1: h,
            }])?;
        }
        Ok(())
    }

    fn blit(&mut self, areas: &[Area]) -> Result<(), String> {
        let window = DESK.window().ok_or("the window is not open")?;
        self.screen.put(window, &self.frame, self.frame_size, areas)
    }
}

fn tile(tx: i32, ty: i32) -> Area {
    Area {
        x0: tx * TILE,
        y0: ty * TILE,
        x1: (tx + 1) * TILE,
        y1: (ty + 1) * TILE,
    }
}

/// I pixel toccati da un cerchio.
fn round_area(x: f32, y: f32, r: f32) -> Area {
    Area {
        x0: (x - r - 0.5).floor() as i32,
        y0: (y - r - 0.5).floor() as i32,
        x1: (x + r + 0.5).ceil() as i32,
        y1: (y + r + 0.5).ceil() as i32,
    }
}

/// Un'immagine portata a un'altra misura, con gli angoli arrotondati nell'opacità.
fn shrink(px: &[u8], w: i32, h: i32, tw: i32, th: i32, r: f32) -> Vec<u8> {
    let mut out = vec![0u8; (tw * th * 4) as usize];
    let whole = Area { x0: 0, y0: 0, x1: tw, y1: th };
    // Dove cade ogni colonna e riga: la media di ciò che copre, o tra i due vicini.
    let spans = |n: i32, tn: i32| -> Vec<(usize, usize, f32)> {
        let k = n as f32 / tn as f32;
        (0..tn)
            .map(|i| {
                if k > 1.0 {
                    let a = (i as f32 * k) as usize;
                    let b = (((i + 1) as f32 * k).ceil() as usize).clamp(a + 1, n as usize);
                    (a, b, 0.0)
                } else {
                    let p = ((i as f32 + 0.5) * k - 0.5).clamp(0.0, (n - 1) as f32);
                    let a = p as usize;
                    (a, (a + 1).min(n as usize - 1), p - a as f32)
                }
            })
            .collect()
    };
    let (xs, ys) = (spans(w, tw), spans(h, th));
    let (thin_x, thin_y) = (w > tw, h > th);
    out.par_chunks_mut((tw * 4) as usize).enumerate().for_each(|(y, row)| {
        let (y0, y1, fy) = ys[y];
        for (x, to) in row.chunks_exact_mut(4).enumerate() {
            let (x0, x1, fx) = xs[x];
            let at = |x: usize, y: usize, c: usize| f32::from(px[(y * w as usize + x) * 4 + c]);
            let mut v = [0.0f32; 4];
            if thin_x || thin_y {
                let (x1, y1) = (x1.max(x0 + 1), y1.max(y0 + 1));
                for sy in y0..y1 {
                    for sx in x0..x1 {
                        for (c, v) in v.iter_mut().enumerate() {
                            *v += at(sx, sy, c);
                        }
                    }
                }
                let n = ((x1 - x0) * (y1 - y0)) as f32;
                v.iter_mut().for_each(|v| *v /= n);
            } else {
                for (c, v) in v.iter_mut().enumerate() {
                    let top = at(x0, y0, c) * (1.0 - fx) + at(x1, y0, c) * fx;
                    let low = at(x0, y1, c) * (1.0 - fx) + at(x1, y1, c) * fx;
                    *v = top * (1.0 - fy) + low * fy;
                }
            }
            if r > 0.0 {
                v[3] *= inside(x as i32, y as i32, whole, r);
            }
            for (to, v) in to.iter_mut().zip(v) {
                *to = (v + 0.5) as u8;
            }
        }
    });
    out
}

fn luma(c: u32) -> u32 {
    ((c >> 16 & 255) * 54 + (c >> 8 & 255) * 183 + (c & 255) * 19) >> 8
}

/// `d` coperto da `s` per `a` parti su 256.
#[inline]
fn blend(d: u32, s: u32, a: u32) -> u32 {
    let b = 256 - a;
    let rb = ((s & 0x00ff_00ff) * a + (d & 0x00ff_00ff) * b) >> 8 & 0x00ff_00ff;
    let g = ((s & 0x0000_ff00) * a + (d & 0x0000_ff00) * b) >> 8 & 0x0000_ff00;
    rb | g
}

/// Da 0..=255 a 0..=256, così il pieno copre del tutto.
#[inline]
fn full(a: u32) -> u32 {
    a + (a >> 7)
}

/// Una soglia diversa per ogni pixel vicino, tra 0 e 255: spezza le strisce delle sfumature.
#[inline]
fn grain(x: i32, y: i32) -> u32 {
    const BAYER: [u8; 64] = [
        0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38,
        60, 28, 52, 20, 62, 30, 54, 22, 3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25,
        15, 47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21,
    ];
    u32::from(BAYER[((y & 7) * 8 + (x & 7)) as usize]) * 4 + 2
}

/// Le lettere chiare su fondo scuro sembrano più sottili di quelle scure su chiaro:
/// i mezzi toni si alzano un poco.
fn boosted(m: u8) -> u32 {
    static TABLE: std::sync::OnceLock<[u8; 256]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        std::array::from_fn(|i| ((i as f64 / 255.0).powf(0.82) * 255.0).round() as u8)
    });
    u32::from(table[m as usize])
}

/// La parte destra della curva di Gauss, sommata: 1 dentro l'ombra, 0 lontano; `t` è la
/// distanza in sigma. I valori sono già pronti: serve a ogni pixel di ogni ombra.
#[inline]
fn falloff(t: f32) -> f32 {
    const N: usize = 1024;
    const FAR: f32 = 4.5;
    static TABLE: std::sync::OnceLock<[f32; N + 1]> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        std::array::from_fn(|i| {
            let t = (i as f32 / N as f32 * 2.0 - 1.0) * FAR;
            // Un'approssimazione liscia della funzione normale cumulata.
            1.0 / (1.0 + (1.65 * t + 0.07 * t * t * t).exp())
        })
    });
    let at = ((t / FAR + 1.0) * 0.5 * N as f32).clamp(0.0, N as f32);
    table[(at + 0.5) as usize]
}

/// Quanto è lontano il centro di un pixel dal bordo di un rettangolo arrotondato:
/// negativo dentro.
#[inline]
fn distance(x: i32, y: i32, a: Area, r: f32) -> f32 {
    let (hw, hh) = ((a.x1 - a.x0) as f32 / 2.0, (a.y1 - a.y0) as f32 / 2.0);
    let qx = (x as f32 + 0.5 - (a.x0 as f32 + hw)).abs() - (hw - r);
    let qy = (y as f32 + 0.5 - (a.y0 as f32 + hh)).abs() - (hh - r);
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn inside(x: i32, y: i32, a: Area, r: f32) -> f32 {
    (0.5 - distance(x, y, a, r)).clamp(0.0, 1.0)
}

/// Una fascia dell'immagine alta un quadrato.
struct Band<'a> {
    px: &'a mut [u32],
    w: usize,
    y0: i32,
}

impl Band<'_> {
    #[inline]
    fn row(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u32] {
        let at = (y - self.y0) as usize * self.w;
        &mut self.px[at + x0 as usize..at + x1.max(x0) as usize]
    }

    /// Mette da parte i pixel di un quadrato, o li rimette al loro posto.
    fn save(&mut self, a: Area, to: &mut Vec<u32>) {
        let x1 = a.x1.min(self.w as i32);
        for y in a.y0..a.y1.min(self.y0 + (self.px.len() / self.w) as i32) {
            to.extend_from_slice(self.row(y, a.x0, x1));
        }
    }

    fn load(&mut self, a: Area, from: &[u32]) {
        let x1 = a.x1.min(self.w as i32);
        let wide = (x1 - a.x0).max(1) as usize;
        for (y, row) in (a.y0..).zip(from.chunks_exact(wide)) {
            self.row(y, a.x0, x1).copy_from_slice(row);
        }
    }

    fn span(&mut self, y: i32, x0: i32, x1: i32, color: u32, a: u32) {
        if x0 >= x1 || a == 0 {
            return;
        }
        let row = self.row(y, x0, x1);
        if a == 256 {
            row.fill(color & 0x00ff_ffff);
        } else {
            for d in row {
                *d = blend(*d, color, a);
            }
        }
    }

    fn draw(&mut self, c: &Cmd, tile: Area, masks: &[Mask], beat: &Beat) {
        let to = tile.meet(c.seen);
        if to.is_empty() {
            return;
        }
        let a = full(c.color >> 24);
        match c.shape {
            Shape::Fill { r } => self.fill(c, to, r, a),
            Shape::Ring { r, t } => self.ring(c, to, r, t, a),
            Shape::Corners { r } => self.outside(c, to, r, a),
            Shape::Shadow { r, sigma, .. } => self.shadow(c, to, r, sigma, a),
            Shape::Fade { to: end, down } => self.gradient(c, to, end, down),
            Shape::Mask { id, boost } => self.mask(c, to, &masks[id as usize], boost, a),
            Shape::Dot { x, y, r } => self.dot(c, to, x, y, r, a),
            Shape::Spot(s) => {
                let (light, r) = s.at(beat.t);
                self.dot(c, to, s.x, s.y, r, (a as f32 * light) as u32);
            }
            Shape::Aura(at) => self.aura(c, to, &beat.auras[at as usize], a),
            Shape::Orb(at) => {
                let alpha = (c.color >> 24) as f32 / 255.0;
                for y in to.y0..to.y1 {
                    for (i, d) in self.row(y, to.x0, to.x1).iter_mut().enumerate() {
                        let x = to.x0 + i as i32;
                        let g = grain(x, y) as f32 / 256.0;
                        *d = beat.orbs[at as usize].over(x, y, *d, alpha, g);
                    }
                }
            }
        }
    }

    fn dot(&mut self, c: &Cmd, to: Area, x: f32, y: f32, r: f32, a: u32) {
        for py in to.y0..to.y1 {
            for (i, d) in self.row(py, to.x0, to.x1).iter_mut().enumerate() {
                let (dx, dy) = ((to.x0 + i as i32) as f32 + 0.5 - x, py as f32 + 0.5 - y);
                let k = (r + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                let k = (k * a as f32 + 0.5) as u32;
                if k > 0 {
                    *d = blend(*d, c.color, k);
                }
            }
        }
    }

    fn aura(&mut self, c: &Cmd, to: Area, glow: &Glow, a: u32) {
        let r = glow.r;
        // Lontano dal bordo non ci sono né angoli né filo di luce: si va in fretta.
        let (corner, line) = (r.ceil() as i32, glow.edge as i32 + 1);
        for y in to.y0..to.y1 {
            let deep = (y - c.area.y0).min(c.area.y1 - 1 - y);
            let (mut x0, mut x1) = (to.x1, to.x1);
            if a == 256 && deep >= line {
                let side = if deep >= corner { line } else { corner };
                x0 = to.x0.max(c.area.x0 + side).min(to.x1);
                x1 = to.x1.min(c.area.x1 - side).max(x0);
                let noise = std::array::from_fn(|i| grain(i as i32, y) as f32 / 256.0);
                glow.fill(self.row(y, x0, x1), x0, y, noise);
            }
            for x in (to.x0..x0).chain(x1..to.x1) {
                let depth = -distance(x, y, c.area, r);
                let k = ((depth + 0.5).clamp(0.0, 1.0) * a as f32) as u32;
                if k > 0 {
                    let g = grain(x, y) as f32 / 256.0;
                    let d = &mut self.row(y, x, x + 1)[0];
                    *d = blend(*d, glow.color(x, y, depth, g), k);
                }
            }
        }
    }

    fn fill(&mut self, c: &Cmd, to: Area, r: f32, a: u32) {
        let edge = r.ceil() as i32;
        for y in to.y0..to.y1 {
            let straight = r == 0.0 || (y >= c.area.y0 + edge && y < c.area.y1 - edge);
            if straight {
                self.span(y, to.x0, to.x1, c.color, a);
                continue;
            }
            let (left, right) = (c.area.x0 + edge, c.area.x1 - edge);
            for x in (to.x0..to.x1.min(left)).chain(to.x0.max(right.max(left))..to.x1) {
                let k = (inside(x, y, c.area, r) * a as f32 + 0.5) as u32;
                if k > 0 {
                    let d = &mut self.row(y, x, x + 1)[0];
                    *d = blend(*d, c.color, k);
                }
            }
            self.span(y, to.x0.max(left), to.x1.min(right), c.color, a);
        }
    }

    fn ring(&mut self, c: &Cmd, to: Area, r: f32, t: i32, a: u32) {
        let inner = c.area.grow(-t);
        let ri = (r - t as f32).max(0.0);
        let edge = (r.ceil() as i32).max(t);
        for y in to.y0..to.y1 {
            let near = y < c.area.y0 + edge || y >= c.area.y1 - edge;
            if !near {
                self.span(y, to.x0.max(c.area.x0), to.x1.min(c.area.x0 + t), c.color, a);
                self.span(y, to.x0.max(c.area.x1 - t), to.x1.min(c.area.x1), c.color, a);
                continue;
            }
            let (left, right) = (c.area.x0 + edge, (c.area.x1 - edge).max(c.area.x0 + edge));
            for x in (to.x0..to.x1.min(left)).chain(to.x0.max(right)..to.x1) {
                let k = inside(x, y, c.area, r)
                    - if inner.is_empty() { 0.0 } else { inside(x, y, inner, ri) };
                let k = (k * a as f32 + 0.5) as u32;
                if k > 0 {
                    let d = &mut self.row(y, x, x + 1)[0];
                    *d = blend(*d, c.color, k);
                }
            }
            if y < c.area.y0 + t || y >= c.area.y1 - t {
                self.span(y, to.x0.max(left), to.x1.min(right), c.color, a);
            }
        }
    }

    fn outside(&mut self, c: &Cmd, to: Area, r: f32, a: u32) {
        let edge = r.ceil() as i32;
        for y in to.y0..to.y1 {
            if y >= c.area.y0 + edge && y < c.area.y1 - edge {
                continue;
            }
            for x in (to.x0..to.x1.min(c.area.x0 + edge)).chain(to.x0.max(c.area.x1 - edge)..to.x1)
            {
                let k = ((1.0 - inside(x, y, c.area, r)) * a as f32 + 0.5) as u32;
                if k > 0 {
                    let d = &mut self.row(y, x, x + 1)[0];
                    *d = blend(*d, c.color, k);
                }
            }
        }
    }

    fn shadow(&mut self, c: &Cmd, to: Area, r: f32, sigma: f32, a: u32) {
        for y in to.y0..to.y1 {
            for (i, d) in self.row(y, to.x0, to.x1).iter_mut().enumerate() {
                let x = to.x0 + i as i32;
                let k = falloff(distance(x, y, c.area, r) / sigma) * a as f32 * 256.0;
                let k = (k as u32 + grain(x, y)) >> 8;
                if k > 0 {
                    *d = blend(*d, c.color, k.min(256));
                }
            }
        }
    }

    fn gradient(&mut self, c: &Cmd, to: Area, end: u32, down: bool) {
        let length = if down {
            c.area.y1 - c.area.y0
        } else {
            c.area.x1 - c.area.x0
        } as f32;
        let part = |shift: u32, t: f32| {
            let (p, q) = ((c.color >> shift & 255) as f32, (end >> shift & 255) as f32);
            p + (q - p) * t
        };
        for y in to.y0..to.y1 {
            for (i, d) in self.row(y, to.x0, to.x1).iter_mut().enumerate() {
                let x = to.x0 + i as i32;
                let at = if down { y - c.area.y0 } else { x - c.area.x0 };
                let t = (at as f32 + 0.5) / length;
                let g = grain(x, y) as f32 / 256.0;
                let a = part(24, t) / 255.0;
                let mix = |shift: u32| {
                    let v = part(shift, t) * a + (*d >> shift & 255) as f32 * (1.0 - a) + g;
                    (v as u32).min(255) << shift
                };
                *d = mix(16) | mix(8) | mix(0);
            }
        }
    }

    fn mask(&mut self, c: &Cmd, to: Area, m: &Mask, boost: bool, a: u32) {
        for y in to.y0..to.y1 {
            let at = ((y - c.area.y0) * m.w + (to.x0 - c.area.x0)) as usize;
            let n = (to.x1 - to.x0) as usize;
            if m.color {
                let from = &m.data[at * 4..(at + n) * 4];
                for (d, s) in self.row(y, to.x0, to.x1).iter_mut().zip(from.chunks_exact(4)) {
                    let k = full(u32::from(s[3])) * a >> 8;
                    let rgb = u32::from(s[0]) << 16 | u32::from(s[1]) << 8 | u32::from(s[2]);
                    *d = blend(*d, rgb, k);
                }
                continue;
            }
            let from = &m.data[at..at + n];
            for (d, &s) in self.row(y, to.x0, to.x1).iter_mut().zip(from) {
                if s > 0 {
                    let k = if boost { boosted(s) } else { u32::from(s) };
                    *d = blend(*d, c.color, full(k) * a >> 8);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un'immagine con sotto un'ombra, la casella che brilla e del testo sopra.
    fn scene() -> Painter {
        DESK.pretend(700, 300);
        let mut p = Painter::new();
        p.begin(0xff09_090b);
        p.rect(20.0, 20.0, 400.0, 200.0, 14.0, 0xff12_1215);
        p.shadow(60.0, 106.0, 560.0, 90.0, 16.0, 30.0, 0x7300_0000);
        p.aura(60.0, 100.0, 560.0, 90.0, 16.0, 0.4, true);
        p.icon("claude", 90.0, 120.0, 18.0, 0xfff2_f2f4, 0.0);
        p.rect(300.0, 150.0, 60.0, 30.0, 9.0, 0x80ff_ffff);
        p
    }

    #[test]
    fn living_tiles_match_a_full_redraw() {
        let mut p = scene();
        p.render();
        let beat = Beat {
            t: 3.0,
            auras: p.auras.iter().map(|a| a.at(1.1, 3.0)).collect(),
            orbs: Vec::new(),
        };
        let all = vec![true; p.tiles.len()];
        let none = vec![false; p.tiles.len()];
        p.repaint(&all, &beat, &none);
        let whole = p.frame.clone();
        let moving = p.moving.clone();
        assert!(moving.iter().any(|&m| m));
        // La prima volta mette da parte ciò che sta sotto, la seconda lo riusa.
        for _ in 0..2 {
            p.repaint(&moving, &beat, &moving);
            assert!(p.frame == whole, "un quadrato vivo è diverso dall'immagine intera");
        }
    }

    #[test]
    fn fast_rows_match_the_slow_ones() {
        let mut p = scene();
        p.render();
        let (aura, t) = (p.auras[0], 2.0);
        let glow = aura.at(0.7, t);
        for y in [130, 145, 160] {
            let mut row = vec![0u32; 500];
            let noise = std::array::from_fn(|i| grain(i as i32, y) as f32 / 256.0);
            glow.fill(&mut row, 90, y, noise);
            for (i, &c) in row.iter().enumerate() {
                let x = 90 + i as i32;
                let slow = glow.color(x, y, 40.0, grain(x, y) as f32 / 256.0);
                for shift in [16, 8, 0] {
                    let (a, b) = (c >> shift & 255, slow >> shift & 255);
                    assert!(a.abs_diff(b) <= 1, "{x},{y}: {a} e {b}");
                }
            }
        }
    }

    #[test]
    #[ignore = "misura quanto costa un battito"]
    fn cost() {
        let mut p = scene();
        p.render();
        let moving = p.moving.clone();
        let from = Instant::now();
        for i in 0..400 {
            let beat = Beat {
                t: f64::from(i) * 0.03,
                auras: p.auras.iter().map(|a| a.at(f64::from(i) * 0.02, 1.0)).collect(),
                orbs: Vec::new(),
            };
            p.repaint(&moving, &beat, &moving);
        }
        println!("un battito: {:?}", from.elapsed() / 400);
        let from = Instant::now();
        let none = vec![false; p.tiles.len()];
        for i in 0..400 {
            let beat = Beat {
                t: f64::from(i) * 0.03,
                auras: p.auras.iter().map(|a| a.at(f64::from(i) * 0.02, 1.0)).collect(),
                orbs: Vec::new(),
            };
            p.repaint(&moving, &beat, &none);
        }
        println!("da capo: {:?}", from.elapsed() / 400);
    }
}
