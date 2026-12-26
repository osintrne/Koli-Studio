//! Lo schermo e le mani: una foto di ciò che si vede, il puntatore e la tastiera. Le usa un
//! agente solo quando chi sta al computer gli ha dato il permesso. Le misure sono in pixel
//! veri, con l'origine del sistema.

use crate::window::DESK;

/// Una foto: larghezza, altezza e pixel (rosso, verde, blu, opacità).
pub type Shot = (i32, i32, Vec<u8>);

/// Gli schermi, quattro numeri ciascuno (x, y, larghezza, altezza); prima il principale.
pub fn screens() -> Vec<i64> {
    let Some(w) = DESK.window() else { return Vec::new() };
    let first = w.primary_monitor();
    let mut all: Vec<_> = w.available_monitors().collect();
    all.sort_by_key(|m| Some(m) != first.as_ref());
    all.iter()
        .flat_map(|m| {
            let (p, s) = (m.position(), m.size());
            [i64::from(p.x), i64::from(p.y), i64::from(s.width), i64::from(s.height)]
        })
        .collect()
}

/// I nomi dei tasti che gli agenti usano, ridotti a uno solo per tasto.
fn plain(name: &str) -> String {
    let low = name.trim().to_lowercase();
    match low.as_str() {
        "return" | "kp_enter" => "enter",
        "esc" => "escape",
        "control" | "control_l" | "ctrl_l" | "controlleft" => "ctrl",
        "option" | "alt_l" => "alt",
        "shift_l" => "shift",
        "meta" | "cmd" | "command" | "windows" | "super_l" | "win" => "super",
        "arrowup" => "up",
        "arrowdown" => "down",
        "arrowleft" => "left",
        "arrowright" => "right",
        "page_up" | "prior" | "pgup" => "pageup",
        "page_down" | "next" | "pgdn" => "pagedown",
        "del" => "delete",
        "ins" => "insert",
        "back_space" | "back" => "backspace",
        "spacebar" => "space",
        "plus" => "+",
        "minus" => "-",
        _ => low.as_str(),
    }
    .to_string()
}

#[cfg(windows)]
mod system {
    use super::Shot;
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
        GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT,
        DIB_RGB_COLORS, SRCCOPY,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };

    pub fn look(x: i32, y: i32, w: i32, h: i32) -> Result<Shot, String> {
        let mut px = vec![0u8; (w * h * 4) as usize];
        // SAFETY: gli oggetti creati si liberano tutti, e `px` contiene w * h pixel.
        let rows = unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let copy = CreateCompatibleDC(screen);
            let map = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(copy, map);
            let done = BitBlt(copy, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT);
            SelectObject(copy, old);
            let mut info: BITMAPINFO = core::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..info.bmiHeader
            };
            let rows = if done == 0 {
                0
            } else {
                GetDIBits(copy, map, 0, h as u32, px.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS)
            };
            DeleteObject(map);
            DeleteDC(copy);
            ReleaseDC(std::ptr::null_mut(), screen);
            rows
        };
        if rows == 0 {
            return Err("the screen cannot be captured right now".into());
        }
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        Ok((w, h, px))
    }

    fn send(all: &[INPUT]) -> Result<(), String> {
        // SAFETY: `all` è una lista valida di eventi della misura dichiarata.
        let sent = unsafe { SendInput(all.len() as u32, all.as_ptr(), size_of::<INPUT>() as i32) };
        if sent as usize == all.len() {
            Ok(())
        } else {
            Err("Windows blocked the input: the window in front may run as administrator".into())
        }
    }

    fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        }
    }

    fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        }
    }

    pub fn go(x: i32, y: i32) -> Result<(), String> {
        // SAFETY: sola lettura delle misure dello schermo.
        let (left, top, w, h) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        // Il sistema vuole una posizione da 0 a 65535, al centro del pixel.
        let part = |v: i32, n: i32| ((f64::from(v) + 0.5) * 65536.0 / f64::from(n.max(1))) as i32;
        send(&[mouse(
            part(x - left, w),
            part(y - top, h),
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        )])
    }

    pub fn button(which: i64, down: bool) -> Result<(), String> {
        let flag = match (which, down) {
            (1, true) => MOUSEEVENTF_RIGHTDOWN,
            (1, false) => MOUSEEVENTF_RIGHTUP,
            (2, true) => MOUSEEVENTF_MIDDLEDOWN,
            (2, false) => MOUSEEVENTF_MIDDLEUP,
            (_, true) => MOUSEEVENTF_LEFTDOWN,
            (_, false) => MOUSEEVENTF_LEFTUP,
        };
        send(&[mouse(0, 0, 0, flag)])
    }

    pub fn wheel(dx: i32, dy: i32) -> Result<(), String> {
        let mut all = Vec::new();
        if dy != 0 {
            all.push(mouse(0, 0, dy * 120, MOUSEEVENTF_WHEEL));
        }
        if dx != 0 {
            all.push(mouse(0, 0, dx * 120, MOUSEEVENTF_HWHEEL));
        }
        send(&all)
    }

    fn code(name: &str) -> Option<(u16, bool)> {
        let vk = match name {
            "enter" => VK_RETURN,
            "tab" => VK_TAB,
            "escape" => VK_ESCAPE,
            "backspace" => VK_BACK,
            "delete" => return Some((VK_DELETE, true)),
            "insert" => return Some((VK_INSERT, true)),
            "space" => VK_SPACE,
            "up" => return Some((VK_UP, true)),
            "down" => return Some((VK_DOWN, true)),
            "left" => return Some((VK_LEFT, true)),
            "right" => return Some((VK_RIGHT, true)),
            "home" => return Some((VK_HOME, true)),
            "end" => return Some((VK_END, true)),
            "pageup" => return Some((VK_PRIOR, true)),
            "pagedown" => return Some((VK_NEXT, true)),
            "printscreen" | "print" => return Some((VK_SNAPSHOT, true)),
            "menu" => return Some((VK_APPS, true)),
            "super" => return Some((VK_LWIN, true)),
            "ctrl" => VK_LCONTROL,
            "alt" => VK_LMENU,
            "shift" => VK_LSHIFT,
            "capslock" | "caps_lock" => VK_CAPITAL,
            _ => {
                if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
                    if (1..=24).contains(&n) {
                        return Some((VK_F1 + n - 1, false));
                    }
                }
                let mut letters = name.chars();
                let (Some(c), None) = (letters.next(), letters.next()) else { return None };
                let mut two = [0u16; 2];
                if c.encode_utf16(&mut two).len() != 1 {
                    return None;
                }
                // SAFETY: traduce una lettera nel tasto della tastiera in uso.
                let found = unsafe { VkKeyScanW(two[0]) };
                if found == -1 {
                    return None;
                }
                (found & 0xff) as u16
            }
        };
        Some((vk, false))
    }

    pub fn press(name: &str, down: bool) -> Result<(), String> {
        let (vk, far) = code(name).ok_or_else(|| format!("unknown key: {name}"))?;
        // SAFETY: traduce un numero di tasto in un altro.
        let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16;
        let mut flags = 0;
        if far {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !down {
            flags |= KEYEVENTF_KEYUP;
        }
        send(&[key(vk, scan, flags)])
    }

    pub fn say(text: &str) -> Result<(), String> {
        for c in text.chars() {
            if c == '\n' || c == '\t' {
                let name = if c == '\n' { "enter" } else { "tab" };
                press(name, true)?;
                press(name, false)?;
            } else if c != '\r' {
                let mut two = [0u16; 2];
                for unit in c.encode_utf16(&mut two) {
                    send(&[key(0, *unit, KEYEVENTF_UNICODE)])?;
                    send(&[key(0, *unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)])?;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        Ok(())
    }

    pub fn at() -> Option<(i32, i32)> {
        let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        // SAFETY: scrive in `p`.
        (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
    }

    pub fn escape() -> bool {
        // SAFETY: legge lo stato di un tasto.
        unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE)) as u16 & 0x8000 != 0 }
    }
}

#[cfg(not(windows))]
mod system {
    use super::Shot;
    use std::cell::RefCell;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat, Window};
    use x11rb::protocol::xtest::ConnectionExt as _;
    use x11rb::rust_connection::RustConnection;

    struct Hands {
        c: RustConnection,
        root: Window,
    }

    thread_local! {
        static HANDS: RefCell<Option<Hands>> = const { RefCell::new(None) };
    }

    fn hands<T>(f: impl FnOnce(&Hands) -> Result<T, String>) -> Result<T, String> {
        HANDS.with_borrow_mut(|h| {
            if h.is_none() {
                let (c, n) = x11rb::connect(None)
                    .map_err(|_| "the screen can be used only in an X11 session".to_string())?;
                let root = c.setup().roots[n].root;
                *h = Some(Hands { c, root });
            }
            match h {
                Some(h) => f(h),
                None => Err("no screen".into()),
            }
        })
    }

    fn text<E: std::fmt::Display>(e: E) -> String {
        e.to_string()
    }

    pub fn look(x: i32, y: i32, w: i32, h: i32) -> Result<Shot, String> {
        hands(|s| {
            let image = s
                .c
                .get_image(ImageFormat::Z_PIXMAP, s.root, x as i16, y as i16, w as u16, h as u16, !0)
                .map_err(text)?
                .reply()
                .map_err(text)?;
            let mut px = image.data;
            if px.len() < (w * h * 4) as usize {
                return Err("this screen has an unusual colour format".into());
            }
            for p in px.chunks_exact_mut(4) {
                p.swap(0, 2);
                p[3] = 255;
            }
            Ok((w, h, px))
        })
    }

    fn fake(s: &Hands, kind: u8, detail: u8, x: i32, y: i32) -> Result<(), String> {
        s.c.xtest_fake_input(kind, detail, 0, s.root, x as i16, y as i16, 0)
            .map_err(text)?
            .check()
            .map_err(text)
    }

    pub fn go(x: i32, y: i32) -> Result<(), String> {
        hands(|s| fake(s, 6, 0, x, y))
    }

    pub fn button(which: i64, down: bool) -> Result<(), String> {
        let n = match which {
            1 => 3,
            2 => 2,
            _ => 1,
        };
        hands(|s| fake(s, if down { 4 } else { 5 }, n, 0, 0))
    }

    pub fn wheel(dx: i32, dy: i32) -> Result<(), String> {
        hands(|s| {
            let turn = |n: i32, minus: u8, plus: u8| -> Result<(), String> {
                for _ in 0..n.abs() {
                    let b = if n < 0 { minus } else { plus };
                    fake(s, 4, b, 0, 0)?;
                    fake(s, 5, b, 0, 0)?;
                }
                Ok(())
            };
            turn(dy, 5, 4)?;
            turn(dx, 6, 7)
        })
    }

    fn symbol(name: &str) -> Option<u32> {
        Some(match name {
            "enter" => 0xff0d,
            "tab" => 0xff09,
            "escape" => 0xff1b,
            "backspace" => 0xff08,
            "delete" => 0xffff,
            "insert" => 0xff63,
            "space" => 0x20,
            "up" => 0xff52,
            "down" => 0xff54,
            "left" => 0xff51,
            "right" => 0xff53,
            "home" => 0xff50,
            "end" => 0xff57,
            "pageup" => 0xff55,
            "pagedown" => 0xff56,
            "printscreen" | "print" => 0xff61,
            "menu" => 0xff67,
            "super" => 0xffeb,
            "ctrl" => 0xffe3,
            "alt" => 0xffe9,
            "shift" => 0xffe1,
            "capslock" | "caps_lock" => 0xffe5,
            _ => {
                if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
                    if (1..=24).contains(&n) {
                        return Some(0xffbe + n - 1);
                    }
                }
                let mut letters = name.chars();
                let (Some(c), None) = (letters.next(), letters.next()) else { return None };
                return Some(letter(c));
            }
        })
    }

    fn letter(c: char) -> u32 {
        match u32::from(c) {
            n @ (0x20..=0x7e | 0xa0..=0xff) => n,
            n => 0x0100_0000 | n,
        }
    }

    /// Il tasto che scrive un simbolo, e se vuole il maiuscolo. Se nessuno lo scrive se ne
    /// presta uno libero.
    fn find(s: &Hands, sym: u32) -> Result<(u8, bool, bool), String> {
        let (lo, hi) = (s.c.setup().min_keycode, s.c.setup().max_keycode);
        let map = s
            .c
            .get_keyboard_mapping(lo, hi - lo + 1)
            .map_err(text)?
            .reply()
            .map_err(text)?;
        let per = usize::from(map.keysyms_per_keycode).max(1);
        for shift in 0..2usize.min(per) {
            for (i, row) in map.keysyms.chunks(per).enumerate() {
                if row.get(shift) == Some(&sym) {
                    return Ok((lo + i as u8, shift == 1, false));
                }
            }
        }
        let free = map
            .keysyms
            .chunks(per)
            .rposition(|row| row.iter().all(|&k| k == 0))
            .ok_or("no free key to write this letter")?;
        let code = lo + free as u8;
        s.c.change_keyboard_mapping(1, code, per as u8, &vec![sym; per])
            .map_err(text)?
            .check()
            .map_err(text)?;
        std::thread::sleep(std::time::Duration::from_millis(12));
        Ok((code, false, true))
    }

    pub fn press(name: &str, down: bool) -> Result<(), String> {
        let sym = symbol(name).ok_or_else(|| format!("unknown key: {name}"))?;
        hands(|s| {
            let (code, _, _) = find(s, sym)?;
            fake(s, if down { 2 } else { 3 }, code, 0, 0)
        })
    }

    pub fn say(words: &str) -> Result<(), String> {
        hands(|s| {
            let shift = find(s, 0xffe1)?.0;
            for c in words.chars().filter(|&c| c != '\r') {
                let sym = match c {
                    '\n' => 0xff0d,
                    '\t' => 0xff09,
                    c => letter(c),
                };
                let (code, high, lent) = find(s, sym)?;
                if high {
                    fake(s, 2, shift, 0, 0)?;
                }
                fake(s, 2, code, 0, 0)?;
                fake(s, 3, code, 0, 0)?;
                if high {
                    fake(s, 3, shift, 0, 0)?;
                }
                std::thread::sleep(std::time::Duration::from_millis(if lent { 14 } else { 4 }));
                if lent {
                    s.c.change_keyboard_mapping(1, code, 1, &[0])
                        .map_err(text)?
                        .check()
                        .map_err(text)?;
                }
            }
            Ok(())
        })
    }

    pub fn at() -> Option<(i32, i32)> {
        hands(|s| {
            let p = s.c.query_pointer(s.root).map_err(text)?.reply().map_err(text)?;
            Ok((i32::from(p.root_x), i32::from(p.root_y)))
        })
        .ok()
    }

    pub fn escape() -> bool {
        hands(|s| {
            let (code, _, lent) = find(s, 0xff1b)?;
            let keys = s.c.query_keymap().map_err(text)?.reply().map_err(text)?;
            Ok(!lent && keys.keys[usize::from(code / 8)] >> (code % 8) & 1 == 1)
        })
        .unwrap_or(false)
    }
}

pub fn look(x: i64, y: i64, w: i64, h: i64) -> Result<Shot, String> {
    if w < 1 || h < 1 || w * h > 200_000_000 {
        return Err("there is nothing to look at there".into());
    }
    system::look(x as i32, y as i32, w as i32, h as i32)
}

pub fn go(x: i64, y: i64) -> Result<(), String> {
    system::go(x as i32, y as i32)
}

pub fn button(which: i64, down: bool) -> Result<(), String> {
    system::button(which, down)
}

pub fn wheel(dx: i64, dy: i64) -> Result<(), String> {
    system::wheel(dx.clamp(-60, 60) as i32, dy.clamp(-60, 60) as i32)
}

pub fn press(name: &str, down: bool) -> Result<(), String> {
    system::press(&plain(name), down)
}

pub fn say(words: &str) -> Result<(), String> {
    system::say(words)
}

pub fn at() -> Vec<i64> {
    system::at().map_or_else(Vec::new, |(x, y)| vec![i64::from(x), i64::from(y)])
}

pub fn escape() -> bool {
    system::escape()
}
