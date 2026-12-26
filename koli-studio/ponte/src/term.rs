//! I terminali: una shell vera in uno pseudo-terminale, e lo schermo che ne risulta.

use std::io::{Read, Write};
use std::num::NonZeroU16;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use vt100::{Callbacks, Color, Parser, Screen};

use crate::sign;
use crate::window::DESK;

/// Ciò che i programmi chiedono al terminale e la risposta da scrivere.
#[derive(Default)]
struct Answers {
    reply: Vec<u8>,
    title: String,
}

impl Callbacks for Answers {
    fn set_window_title(&mut self, _: &mut Screen, title: &[u8]) {
        self.title = String::from_utf8_lossy(title).into_owned();
    }

    fn unhandled_csi(
        &mut self,
        screen: &mut Screen,
        first: Option<u8>,
        _: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        let n = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
        match (c, first, n) {
            // Dov'è il cursore: ConPTY lo chiede all'avvio e aspetta la risposta.
            ('n', None, 6) => {
                let (row, col) = screen.cursor_position();
                let text = format!("\x1b[{};{}R", row + 1, col + 1);
                self.reply.extend_from_slice(text.as_bytes());
            }
            ('n', None, 5) => self.reply.extend_from_slice(b"\x1b[0n"),
            ('c', None, _) => self.reply.extend_from_slice(b"\x1b[?62;22c"),
            ('c', Some(b'>'), _) => self.reply.extend_from_slice(b"\x1b[>0;10;1c"),
            _ => {}
        }
    }

    fn unhandled_osc(&mut self, _: &mut Screen, params: &[&[u8]]) {
        // I colori del terminale, per i programmi che scelgono il tema da soli.
        let color = match (params, DESK.dark()) {
            ([b"10", b"?"], true) => "10;rgb:ecec/ecec/eeee",
            ([b"10", b"?"], false) => "10;rgb:1818/1818/1b1b",
            ([b"11", b"?"], true) => "11;rgb:0909/0909/0b0b",
            ([b"11", b"?"], false) => "11;rgb:ffff/ffff/ffff",
            _ => return,
        };
        self.reply
            .extend_from_slice(format!("\x1b]{color}\x1b\\").as_bytes());
    }
}

/// Lo schermo come l'ha visto l'ultima `snap`.
#[derive(Default)]
struct View {
    rows: Vec<String>,
    runs: Vec<i64>,
    state: Vec<i64>,
}

struct Term {
    parser: Arc<Mutex<Parser<Answers>>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    over: Arc<AtomicBool>,
    version: Arc<AtomicI64>,
    view: Mutex<View>,
    /// Il processo della shell.
    shell: Option<u32>,
}

static ALL: Mutex<Vec<Option<Arc<Term>>>> = Mutex::new(Vec::new());

fn hold<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn get(id: i64) -> Option<Arc<Term>> {
    hold(&ALL).get(usize::try_from(id).ok()?)?.clone()
}

fn side(n: i64) -> NonZeroU16 {
    NonZeroU16::new(n.clamp(2, 1000) as u16).unwrap_or(NonZeroU16::MIN)
}

/// La shell dell'utente.
fn shell() -> CommandBuilder {
    #[cfg(windows)]
    {
        for name in ["pwsh.exe", "powershell.exe"] {
            if let Ok(path) = which::which(name) {
                let mut c = CommandBuilder::new(path);
                c.arg("-NoLogo");
                return c;
            }
        }
        CommandBuilder::new(std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into()))
    }
    #[cfg(not(windows))]
    CommandBuilder::new(std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into()))
}

pub fn open(cwd: &str, cols: i64, rows: i64) -> Result<i64, String> {
    let (cols, rows) = (side(cols), side(rows));
    let pair = native_pty_system()
        .openpty(PtySize {
            rows: rows.get(),
            cols: cols.get(),
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| format!("cannot open a terminal: {e}"))?;
    let mut command = shell();
    if std::path::Path::new(cwd).is_dir() {
        command.cwd(cwd);
    }
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    command.env("TERM_PROGRAM", "koli-studio");
    let mut child = pair
        .slave
        .spawn_command(command)
        .map_err(|e| format!("cannot start the shell: {e}"))?;
    drop(pair.slave);
    let killer = child.clone_killer();
    let shell = child.process_id();
    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|e| e.to_string())?;
    let writer = Arc::new(Mutex::new(
        pair.master.take_writer().map_err(|e| e.to_string())?,
    ));
    let parser = Arc::new(Mutex::new(Parser::new_with_callbacks(
        rows,
        cols,
        4000,
        Answers::default(),
    )));
    let over = Arc::new(AtomicBool::new(false));
    let version = Arc::new(AtomicI64::new(1));
    {
        let (parser, writer) = (parser.clone(), writer.clone());
        let version = version.clone();
        std::thread::spawn(move || {
            let mut bytes = [0u8; 16384];
            while let Ok(n) = reader.read(&mut bytes) {
                if n == 0 {
                    break;
                }
                let reply = {
                    let mut p = hold(&parser);
                    p.process(&bytes[..n]);
                    std::mem::take(&mut p.callbacks_mut().reply)
                };
                if !reply.is_empty() {
                    let mut w = hold(&writer);
                    let _ = w.write_all(&reply).and_then(|()| w.flush());
                }
                version.fetch_add(1, Ordering::AcqRel);
                DESK.wake();
            }
        });
    }
    {
        // ConPTY non chiude la lettura quando la shell finisce: lo si chiede al processo.
        let (over, version) = (over.clone(), version.clone());
        std::thread::spawn(move || {
            let _ = child.wait();
            over.store(true, Ordering::Release);
            version.fetch_add(1, Ordering::AcqRel);
            DESK.wake();
        });
    }
    let term = Arc::new(Term {
        parser,
        writer,
        master: Mutex::new(pair.master),
        killer: Mutex::new(killer),
        over,
        version,
        view: Mutex::default(),
        shell,
    });
    let mut all = hold(&ALL);
    all.push(Some(term));
    Ok((all.len() - 1) as i64)
}

/// Se la shell sta eseguendo qualcosa: ciò che si scrive andrebbe a quel programma.
pub fn busy(id: i64) -> bool {
    let Some(t) = get(id) else { return false };
    let Some(shell) = t.shell else { return false };
    #[cfg(unix)]
    {
        let leader = hold(&t.master).process_group_leader();
        leader.is_some_and(|p| u32::try_from(p) != Ok(shell))
    }
    #[cfg(windows)]
    has_children(shell)
}

#[cfg(windows)]
fn has_children(parent: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    // SAFETY: la struttura dice quanto è grande e la lista si chiude alla fine.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if all == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut one: PROCESSENTRY32W = std::mem::zeroed();
        one.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        let mut more = Process32FirstW(all, &mut one) != 0;
        while more && !found {
            if one.th32ParentProcessID == parent {
                let end = one.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
                let name = String::from_utf16_lossy(&one.szExeFile[..end]);
                found = !name.eq_ignore_ascii_case("conhost.exe");
            }
            more = Process32NextW(all, &mut one) != 0;
        }
        CloseHandle(all);
        found
    }
}

pub fn write(id: i64, text: &[u8]) {
    let Some(t) = get(id) else { return };
    {
        // Chi scrive vuole vedere dove scrive.
        hold(&t.parser).screen_mut().set_scrollback(0);
    }
    let mut w = hold(&t.writer);
    let _ = w.write_all(text).and_then(|()| w.flush());
}

pub fn resize(id: i64, cols: i64, rows: i64) {
    let Some(t) = get(id) else { return };
    let (cols, rows) = (side(cols), side(rows));
    let mut p = hold(&t.parser);
    if p.screen().size() == (rows, cols) {
        return;
    }
    p.screen_mut().set_size(rows, cols);
    drop(p);
    let _ = hold(&t.master).resize(PtySize {
        rows: rows.get(),
        cols: cols.get(),
        pixel_width: 0,
        pixel_height: 0,
    });
    t.version.fetch_add(1, Ordering::AcqRel);
}

pub fn scroll(id: i64, by: i64) {
    let Some(t) = get(id) else { return };
    let mut p = hold(&t.parser);
    let at = p.screen().scrollback() as i64;
    p.screen_mut().set_scrollback((at + by).max(0) as usize);
    t.version.fetch_add(1, Ordering::AcqRel);
}

pub fn close(id: i64) {
    let term = usize::try_from(id)
        .ok()
        .and_then(|k| hold(&ALL).get_mut(k).and_then(Option::take));
    if let Some(t) = term {
        let _ = hold(&t.killer).kill();
        // Chiudere uno pseudo-terminale di Windows può aspettare chi lo legge.
        std::thread::spawn(move || drop(t));
    }
}

/// Un colore per koli: -1 quello normale, 0..=255 della tavolozza, altrimenti rosso, verde
/// e blu sopra 2^24.
fn code(c: Color) -> i64 {
    match c {
        Color::Default => -1,
        Color::Idx(n) => i64::from(n),
        Color::Rgb(r, g, b) => 1 << 24 | i64::from(r) << 16 | i64::from(g) << 8 | i64::from(b),
    }
}

/// Fotografa lo schermo e ritorna la sua versione: `rows`, `runs` e `state` leggono la foto.
pub fn snap(id: i64) -> i64 {
    let Some(t) = get(id) else { return 0 };
    let version = t.version.load(Ordering::Acquire);
    let mut view = hold(&t.view);
    if view.state.last() == Some(&version) {
        return version;
    }
    let p = hold(&t.parser);
    let s = p.screen();
    let (rows, cols) = s.size();
    view.rows.clear();
    view.runs.clear();
    for r in 0..rows.get() {
        let mut text = String::new();
        // Riga, colonna, colonne, inizio e fine nel testo, colore, sfondo, segni.
        let mut run: Option<[i64; 8]> = None;
        for c in 0..cols.get() {
            let Some(cell) = s.cell(r, c) else { continue };
            if cell.is_wide_continuation() {
                if let Some(run) = &mut run {
                    run[2] += 1;
                }
                continue;
            }
            let from = text.len() as i64;
            text.push_str(if cell.has_contents() { cell.contents() } else { " " });
            let marks = i64::from(cell.bold())
                + 2 * i64::from(cell.dim())
                + 4 * i64::from(cell.underline())
                + 8 * i64::from(cell.inverse())
                + cell
                    .contents()
                    .chars()
                    .next()
                    .and_then(sign::code)
                    .map_or(0, |k| 16 + (k << 8));
            let look = (code(cell.fgcolor()), code(cell.bgcolor()), marks);
            match &mut run {
                Some(u) if (u[5], u[6], u[7]) == look && !cell.is_wide() => {
                    u[2] += 1;
                    u[4] = text.len() as i64;
                }
                _ => {
                    if let Some(u) = run.take() {
                        view.runs.extend(u);
                    }
                    let to = text.len() as i64;
                    let at = (i64::from(r), i64::from(c));
                    run = Some([at.0, at.1, 1, from, to, look.0, look.1, look.2]);
                }
            }
            // Un carattere largo fa pezzo da solo: le colonne dopo restano allineate.
            if cell.is_wide() {
                if let Some(mut u) = run.take() {
                    u[2] = 2;
                    view.runs.extend(u);
                }
            }
        }
        if let Some(u) = run {
            view.runs.extend(u);
        }
        view.rows.push(text);
    }
    let (row, col) = s.cursor_position();
    let mouse = i64::from(s.mouse_protocol_mode() != vt100::MouseProtocolMode::None);
    view.state = vec![
        i64::from(row),
        i64::from(col),
        i64::from(!s.hide_cursor() && s.scrollback() == 0),
        i64::from(cols.get()),
        i64::from(rows.get()),
        s.scrollback() as i64,
        s.scrollback_len() as i64,
        i64::from(t.over.load(Ordering::Acquire)),
        i64::from(s.application_cursor())
            + 2 * i64::from(s.bracketed_paste())
            + 4 * mouse
            + 8 * i64::from(s.alternate_screen()),
        version,
    ];
    version
}

pub fn rows(id: i64) -> Vec<String> {
    get(id).map_or_else(Vec::new, |t| hold(&t.view).rows.clone())
}

pub fn runs(id: i64) -> Vec<i64> {
    get(id).map_or_else(Vec::new, |t| hold(&t.view).runs.clone())
}

pub fn state(id: i64) -> Vec<i64> {
    get(id).map_or_else(|| vec![0; 10], |t| hold(&t.view).state.clone())
}

pub fn title(id: i64) -> String {
    get(id).map_or_else(String::new, |t| hold(&t.parser).callbacks().title.clone())
}
