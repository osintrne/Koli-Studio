//! Un programma di koli nasce da console e senza icona. Qui un `.exe` riceve l'icona e il
//! nome dell'app, e si apre senza la finestra nera dietro.

/// Le misure che Windows usa per un'icona.
const SIDES: [usize; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

/// Un'icona come la vuole una risorsa: intestazione, righe dal basso, maschera.
fn picture(side: usize) -> Vec<u8> {
    let rgba = crate::icon::app_icon(side);
    let mut out = Vec::with_capacity(40 + side * side * 5);
    for v in [40, side as u32, 2 * side as u32] {
        out.extend(v.to_le_bytes());
    }
    for v in [1u16, 32] {
        out.extend(v.to_le_bytes());
    }
    out.resize(40, 0);
    let rows = || rgba.chunks_exact(side * 4).rev();
    for p in rows().flat_map(|r| r.chunks_exact(4)) {
        out.extend([p[2], p[1], p[0], p[3]]);
    }
    for row in rows() {
        let mut bits = vec![0u8; side.div_ceil(32) * 4];
        for (x, p) in row.chunks_exact(4).enumerate() {
            if p[3] == 0 {
                bits[x / 8] |= 128 >> (x % 8);
            }
        }
        out.extend(bits);
    }
    out
}

/// L'indice delle icone: la numero `k` ha come nome `k + 1`.
fn group(pictures: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for v in [0u16, 1, pictures.len() as u16] {
        out.extend(v.to_le_bytes());
    }
    for (k, p) in pictures.iter().enumerate() {
        // 256 si scrive 0.
        let side = SIDES[k] as u8;
        out.extend([side, side, 0, 0]);
        for v in [1u16, 32] {
            out.extend(v.to_le_bytes());
        }
        out.extend((p.len() as u32).to_le_bytes());
        out.extend((k as u16 + 1).to_le_bytes());
    }
    out
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn bytes(s: &[u16]) -> Vec<u8> {
    s.iter().flat_map(|c| c.to_le_bytes()).collect()
}

/// Un nodo della scheda del programma; `count` è la misura del valore nella sua unità.
fn node(key: &str, value: &[u8], count: usize, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0, 0];
    out.extend((count as u16).to_le_bytes());
    out.extend(u16::from(text).to_le_bytes());
    out.extend(bytes(&wide(key)));
    for part in std::iter::once(value).chain(children.iter().map(Vec::as_slice)) {
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend(part);
    }
    let size = (out.len() as u16).to_le_bytes();
    out[..2].copy_from_slice(&size);
    out
}

/// La scheda del programma: il nome che si legge nella barra e in Gestione attività.
fn card(name: &str) -> Vec<u8> {
    let version = env!("CARGO_PKG_VERSION");
    let mut n = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let mut next = || n.next().unwrap_or(0);
    let (high, low) = (next() << 16 | next(), next() << 16);
    let fixed: Vec<u8> = [
        0xfeef_04bd, 0x0001_0000, high, low, high, low, 0x3f, 0, 0x0004_0004, 1, 0, 0, 0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();
    let line = |key: &str, value: &str| {
        let v = wide(value);
        node(key, &bytes(&v), v.len(), true, &[])
    };
    let lines = [
        line("FileDescription", name),
        line("FileVersion", version),
        line("ProductName", name),
        line("ProductVersion", version),
    ];
    let table = node("041004b0", &[], 0, true, &lines);
    let language = bytes(&[0x0410, 0x04b0]);
    let children = [
        node("StringFileInfo", &[], 0, true, &[table]),
        node(
            "VarFileInfo",
            &[],
            0,
            true,
            &[node("Translation", &language, 4, false, &[])],
        ),
    ];
    node("VS_VERSION_INFO", &fixed, fixed.len(), false, &children)
}

/// Da programma da console a programma con finestra.
fn quiet(file: &mut [u8]) -> Option<()> {
    let at = u32::from_le_bytes(file.get(60..64)?.try_into().ok()?) as usize;
    if file.get(at..at + 4)? != b"PE\0\0" {
        return None;
    }
    file.get_mut(at + 92..at + 94)?.copy_from_slice(&[2, 0]);
    Some(())
}

pub fn dress(path: &str, name: &str) -> Result<(), String> {
    let mut file = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    quiet(&mut file).ok_or_else(|| format!("{path}: not a Windows program"))?;
    std::fs::write(path, file).map_err(|e| format!("{path}: {e}"))?;
    let pictures: Vec<_> = SIDES.iter().map(|&s| picture(s)).collect();
    let mut parts = vec![(14, 1, group(&pictures)), (16, 1, card(name))];
    for (k, p) in pictures.into_iter().enumerate() {
        parts.push((3, k as u16 + 1, p));
    }
    store(path, &parts)
}

/// Mette le risorse (tipo, nome, contenuto) nel programma.
#[cfg(windows)]
fn store(path: &str, parts: &[(u16, u16, Vec<u8>)]) -> Result<(), String> {
    use windows_sys::Win32::System::LibraryLoader::{
        BeginUpdateResourceW, EndUpdateResourceW, UpdateResourceW,
    };
    let fail = || format!("{path}: {}", std::io::Error::last_os_error());
    let id = |n: u16| usize::from(n) as *const u16;
    // SAFETY: i nomi sono numeri, come Windows permette, e i dati vivono fino alla fine.
    unsafe {
        let file = BeginUpdateResourceW(wide(path).as_ptr(), 1);
        if file.is_null() {
            return Err(fail());
        }
        for (kind, name, data) in parts {
            let done = UpdateResourceW(
                file,
                id(*kind),
                id(*name),
                0x0410,
                data.as_ptr().cast(),
                data.len() as u32,
            );
            if done == 0 {
                let e = fail();
                EndUpdateResourceW(file, 1);
                return Err(e);
            }
        }
        if EndUpdateResourceW(file, 0) == 0 {
            return Err(fail());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn store(path: &str, _: &[(u16, u16, Vec<u8>)]) -> Result<(), String> {
    Err(format!("{path}: an icon can be added only on Windows"))
}
