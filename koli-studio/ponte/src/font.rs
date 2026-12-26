//! Il testo: i font dell'app sono dentro la libreria; i caratteri che non hanno, come
//! le emoji, si cercano nei font del sistema solo quando servono.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::rc::Rc;

use swash::scale::{image::Content, Render, ScaleContext, Source, StrikeWith};
use swash::shape::ShapeContext;
use swash::zeno::{Format, Vector};
use swash::{CacheKey, FontRef};

use crate::paint::{mix, Mask};

/// Le chiavi sono già sparse: non serve mescolarle ancora.
#[derive(Default)]
pub struct Direct(u64);

impl Hasher for Direct {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = mix(self.0, u64::from(b));
        }
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = mix(self.0, n);
    }
}

pub type Table<V> = HashMap<u64, V, BuildHasherDefault<Direct>>;

struct Face {
    data: &'static [u8],
    offset: u32,
    key: CacheKey,
}

impl Face {
    fn new(data: &'static [u8]) -> Option<Face> {
        let font = FontRef::from_index(data, 0)?;
        Some(Face {
            data,
            offset: font.offset,
            key: font.key,
        })
    }

    fn font(&self) -> FontRef<'static> {
        FontRef {
            data: self.data,
            offset: self.offset,
            key: self.key,
        }
    }

    fn has(&self, c: char) -> bool {
        self.font().charmap().map(c) != 0
    }
}

pub struct Glyph {
    pub face: u16,
    pub id: u16,
    /// Dove comincia nel testo, in byte.
    pub byte: u32,
    /// Dove sta, in unità di koli dall'inizio della riga.
    pub x: f32,
    pub y: f32,
}

pub struct Run {
    pub glyphs: Vec<Glyph>,
    /// La posizione del cursore prima di ogni byte, e alla fine.
    pub stops: Vec<f32>,
}

impl Run {
    pub fn width(&self) -> f32 {
        self.stops.last().copied().unwrap_or(0.0)
    }
}

#[derive(Clone, Copy)]
pub struct Ink {
    pub mask: u32,
    pub left: i32,
    pub top: i32,
}

pub struct Fonts {
    faces: Vec<Face>,
    /// Quanti font del sistema si sono già provati ad aprire.
    tried: usize,
    /// Il font scelto per i caratteri che i nostri non hanno.
    spare: HashMap<char, Option<u16>>,
    emoji: Option<u16>,
    shaper: ShapeContext,
    scaler: ScaleContext,
    runs: Table<(Rc<Run>, u32)>,
    inks: Table<Option<Ink>>,
    now: u32,
}

/// Quanti font ha l'app: normale, medio, forte, codice, codice forte, corsivo, corsivo medio.
const OWN: usize = 7;
/// Gli spazi di una tabulazione.
const TAB: f32 = 4.0;

#[cfg(windows)]
const EMOJI: &[&str] = &["seguiemj.ttf"];
#[cfg(windows)]
const OTHERS: &[&str] = &[
    "seguisym.ttf", "segoeui.ttf", "msyh.ttc", "YuGothR.ttc", "malgun.ttf", "msjh.ttc",
    "Nirmala.ttc", "Nirmala.ttf", "LeelawUI.ttf", "ebrima.ttf", "arial.ttf", "seguihis.ttf",
];
#[cfg(not(windows))]
const EMOJI: &[&str] = &[
    "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
    "/usr/share/fonts/noto/NotoColorEmoji.ttf",
    "/usr/share/fonts/google-noto-emoji/NotoColorEmoji.ttf",
];
#[cfg(not(windows))]
const OTHERS: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf",
    "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
    "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
];

fn system_font(name: &str) -> Option<Face> {
    #[cfg(windows)]
    let path = {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        std::path::Path::new(&root).join("Fonts").join(name)
    };
    #[cfg(not(windows))]
    let path = name;
    let bytes = std::fs::read(path).ok()?;
    // Un font resta aperto finché vive il programma.
    Face::new(Box::leak(bytes.into_boxed_slice()))
}

/// I caratteri che si disegnano a colori anche senza il segno che lo chiede.
fn is_emoji(c: char, next: Option<char>) -> bool {
    let c = c as u32;
    next == Some('\u{fe0f}')
        || (0x1f000..=0x1faff).contains(&c)
        || matches!(c,
            0x231a..=0x231b | 0x23e9..=0x23ec | 0x23f0 | 0x23f3 | 0x25fd..=0x25fe | 0x2614..=0x2615
            | 0x2648..=0x2653 | 0x267f | 0x2693 | 0x26a1 | 0x26aa..=0x26ab | 0x26bd..=0x26be
            | 0x26c4..=0x26c5 | 0x26ce | 0x26d4 | 0x26ea | 0x26f2..=0x26f3 | 0x26f5 | 0x26fa
            | 0x26fd | 0x2705 | 0x270a..=0x270b | 0x2728 | 0x274c | 0x274e | 0x2753..=0x2755
            | 0x2757 | 0x2795..=0x2797 | 0x27b0 | 0x27bf | 0x2b1b..=0x2b1c | 0x2b50 | 0x2b55)
}

/// I caratteri che si attaccano a quello prima.
fn joins(c: char) -> bool {
    matches!(c as u32, 0x200d | 0xfe00..=0xfe0f | 0x1f3fb..=0x1f3ff | 0x300..=0x36f | 0x20d0..=0x20ff | 0xe0020..=0xe007f)
}

impl Fonts {
    pub fn new() -> Fonts {
        let own: [&'static [u8]; OWN] = [
            include_bytes!("../assets/ui-400.ttf"),
            include_bytes!("../assets/ui-500.ttf"),
            include_bytes!("../assets/ui-600.ttf"),
            include_bytes!("../assets/code-400.ttf"),
            include_bytes!("../assets/code-600.ttf"),
            include_bytes!("../assets/ui-400i.ttf"),
            include_bytes!("../assets/ui-500i.ttf"),
        ];
        let faces: Vec<Face> = own.into_iter().filter_map(Face::new).collect();
        assert!(faces.len() == OWN, "the fonts of the app are damaged");
        Fonts {
            faces,
            tried: 0,
            spare: HashMap::new(),
            emoji: None,
            shaper: ShapeContext::new(),
            scaler: ScaleContext::new(),
            runs: Table::default(),
            inks: Table::default(),
            now: 0,
        }
    }

    /// Una nuova immagine: le righe che non si vedono da un po' si dimenticano.
    pub fn tick(&mut self) {
        self.now = self.now.wrapping_add(1);
        if self.now % 256 == 0 && self.runs.len() > 2_000 {
            let now = self.now;
            self.runs.retain(|_, r| now.wrapping_sub(r.1) < 256);
        }
    }

    pub fn forget(&mut self) {
        self.inks.clear();
    }

    fn emoji(&mut self) -> Option<u16> {
        if self.emoji.is_none() {
            let face = EMOJI.iter().find_map(|name| system_font(name));
            // Senza font a colori si usa quello normale, e non si cerca più.
            self.emoji = Some(face.map_or(u16::MAX, |f| {
                self.faces.push(f);
                (self.faces.len() - 1) as u16
            }));
        }
        self.emoji.filter(|&k| k != u16::MAX)
    }

    fn spare(&mut self, c: char) -> Option<u16> {
        if let Some(&found) = self.spare.get(&c) {
            return found;
        }
        let emoji = self.emoji.filter(|&k| k != u16::MAX);
        let mut found = (OWN..self.faces.len())
            .map(|k| k as u16)
            .find(|&k| Some(k) != emoji && self.faces[k as usize].has(c));
        while found.is_none() && self.tried < OTHERS.len() {
            let face = system_font(OTHERS[self.tried]);
            self.tried += 1;
            if let Some(face) = face {
                let has = face.has(c);
                self.faces.push(face);
                if has {
                    found = Some((self.faces.len() - 1) as u16);
                }
            }
        }
        let found = found.or_else(|| {
            let k = self.emoji()?;
            self.faces[k as usize].has(c).then_some(k)
        });
        self.spare.insert(c, found);
        found
    }

    fn face_of(&mut self, c: char, next: Option<char>, first: u16) -> u16 {
        if is_emoji(c, next) {
            if let Some(k) = self.emoji() {
                if self.faces[k as usize].has(c) {
                    return k;
                }
            }
        }
        if self.faces[first as usize].has(c) || c.is_control() || c.is_whitespace() {
            return first;
        }
        // Il font del codice non ha il greco e il cirillico, quello dell'interfaccia sì.
        if self.faces[0].has(c) {
            return 0;
        }
        self.spare(c).unwrap_or(first)
    }

    /// Le lettere di una riga e dove stanno, in unità di koli.
    pub fn run(&mut self, s: &str, style: i64, size: f64) -> Rc<Run> {
        let mut h = mix(style as u64, size.to_bits());
        for part in s.as_bytes().chunks(8) {
            let mut word = [0; 8];
            word[..part.len()].copy_from_slice(part);
            h = mix(h, u64::from_le_bytes(word));
        }
        h = mix(h, s.len() as u64);
        if let Some(found) = self.runs.get_mut(&h) {
            found.1 = self.now;
            return found.0.clone();
        }
        let run = Rc::new(self.lay(s, style, size as f32));
        self.runs.insert(h, (run.clone(), self.now));
        run
    }

    fn lay(&mut self, s: &str, style: i64, size: f32) -> Run {
        let first = style.clamp(0, OWN as i64 - 1) as u16;
        // Pezzi con lo stesso font; una tabulazione fa pezzo da sola, e così i caratteri di
        // controllo, che non si vedono.
        let mut parts: Vec<(usize, usize, u16, bool)> = Vec::new();
        let mut chars = s.char_indices().peekable();
        while let Some((at, c)) = chars.next() {
            let next = chars.peek().map(|&(_, c)| c);
            let end = at + c.len_utf8();
            let tab = c.is_control();
            let face = match parts.last() {
                Some(p) if joins(c) && !p.3 => p.2,
                _ => self.face_of(c, next, first),
            };
            match parts.last_mut() {
                Some(p) if p.2 == face && !p.3 && !tab => p.1 = end,
                _ => parts.push((at, end, face, tab)),
            }
        }
        let mut run = Run {
            glyphs: Vec::with_capacity(s.len()),
            stops: vec![0.0; s.len() + 1],
        };
        let mut x = 0.0f32;
        for (from, to, face, tab) in parts {
            if tab {
                run.stops[from..to].fill(x);
                if !s[from..to].starts_with('\t') {
                    continue;
                }
                let space = {
                    let f = self.faces[first as usize].font();
                    f.glyph_metrics(&[]).scale(size).advance_width(f.charmap().map(' '))
                };
                let step = space * TAB;
                x = ((x / step + 0.001).floor() + 1.0) * step;
                continue;
            }
            let mut shaper = self
                .shaper
                .builder(self.faces[face as usize].font())
                .size(size)
                .build();
            shaper.add_str(&s[from..to]);
            shaper.shape_with(|cluster| {
                let start = x;
                let range = cluster.source.to_range();
                for g in cluster.glyphs {
                    run.glyphs.push(Glyph {
                        face,
                        id: g.id,
                        byte: (from + range.start) as u32,
                        x: x + g.x,
                        y: g.y,
                    });
                    x += g.advance;
                }
                // Dentro una legatura il cursore si ferma tra una lettera e l'altra.
                let (a, b) = (from + range.start, (from + range.end).min(to));
                let count = s[a..b].chars().count().max(1) as f32;
                for (i, (at, c)) in s[a..b].char_indices().enumerate() {
                    let stop = start + (x - start) * i as f32 / count;
                    for k in 0..c.len_utf8() {
                        run.stops[a + at + k] = stop;
                    }
                }
            });
        }
        run.stops[s.len()] = x;
        run
    }

    /// La lettera disegnata a una certa grandezza in pixel, spostata di `sub` quarti di pixel.
    pub fn glyph(
        &mut self,
        face: u16,
        id: u16,
        size: f32,
        sub: u8,
        masks: &mut Vec<Mask>,
    ) -> Option<Ink> {
        let key = u64::from(face) << 48
            | u64::from(id) << 32
            | u64::from((size * 64.0).round() as u32) << 2
            | u64::from(sub & 3);
        if let Some(&found) = self.inks.get(&key) {
            return found;
        }
        let font = self.faces[face as usize].font();
        let mut scaler = self.scaler.builder(font).size(size).hint(false).build();
        let image = Render::new(&[
            Source::ColorOutline(0),
            Source::ColorBitmap(StrikeWith::BestFit),
            Source::Outline,
        ])
        .format(Format::Alpha)
        .offset(Vector::new(f32::from(sub) / 4.0, 0.0))
        .render(&mut scaler, id);
        let ink = image
            .filter(|i| i.placement.width > 0 && i.placement.height > 0 && !i.data.is_empty())
            .map(|i| {
                masks.push(Mask {
                    w: i.placement.width as i32,
                    h: i.placement.height as i32,
                    color: i.content == Content::Color,
                    data: i.data,
                });
                Ink {
                    mask: (masks.len() - 1) as u32,
                    left: i.placement.left,
                    top: i.placement.top,
                }
            });
        self.inks.insert(key, ink);
        ink
    }
}
