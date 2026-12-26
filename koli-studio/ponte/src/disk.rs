//! Ciò che la libreria `fs` di koli non dice: cosa è una cartella, l'albero dei file di
//! un progetto e quando un file è cambiato.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant, UNIX_EPOCH};

use crate::window::DESK;

/// Cartelle che non contengono lavoro dell'utente.
const SKIP: &[&str] = &[
    ".git", "node_modules", "target", "__pycache__", ".venv", "venv", ".next", ".cache", ".idea",
    ".vs", ".svn", ".gradle", ".turbo",
];

/// Cartelle prima, poi i nomi senza badare alle maiuscole.
fn sort(names: &mut [String]) {
    names.sort_by_cached_key(|n| (!n.ends_with('/'), n.to_lowercase()));
}

/// I nomi in una cartella; quelli delle cartelle finiscono con `/`.
pub fn list(path: &str) -> Result<Vec<String>, String> {
    let entries = fs::read_dir(path).map_err(|e| format!("{path}: {e}"))?;
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            if name == ".git" || name == ".DS_Store" {
                return None;
            }
            // `metadata` segue i collegamenti.
            let dir = fs::metadata(e.path()).is_ok_and(|m| m.is_dir());
            Some(if dir { name + "/" } else { name })
        })
        .collect();
    sort(&mut names);
    Ok(names)
}

/// Le impronte dei file dell'ultima `walk`, nello stesso ordine.
static STAMPS: Mutex<Vec<i64>> = Mutex::new(Vec::new());

/// I file sotto una cartella, con il percorso relativo; al massimo `max`.
pub fn walk(root: &str, max: i64) -> Vec<String> {
    let (names, stamps) = tree(root, usize::try_from(max).unwrap_or(0));
    *STAMPS.lock().unwrap_or_else(|e| e.into_inner()) = stamps;
    names
}

fn tree(root: &str, max: usize) -> (Vec<String>, Vec<i64>) {
    let mut out = Vec::new();
    let mut stamps = Vec::new();
    let mut dirs = vec![String::new()];
    'all: while let Some(dir) = dirs.pop() {
        let Ok(entries) = fs::read_dir(Path::new(root).join(&dir)) else {
            continue;
        };
        let mut names: Vec<(String, bool, i64)> = entries
            .flatten()
            .filter_map(|e| {
                let kind = e.file_type().ok()?;
                let name = e.file_name().into_string().ok()?;
                let stamp = if kind.is_dir() {
                    0
                } else {
                    e.metadata().ok().and_then(|m| stamp_of(&m)).unwrap_or(0)
                };
                Some((name, kind.is_dir(), stamp))
            })
            .collect();
        names.sort_by_cached_key(|n| n.0.to_lowercase());
        for (name, is_dir, stamp) in &names {
            if !is_dir {
                out.push(format!("{dir}{name}"));
                stamps.push(*stamp);
                if out.len() >= max {
                    break 'all;
                }
            }
        }
        for (name, is_dir, _) in names.into_iter().rev() {
            if is_dir && !SKIP.contains(&name.as_str()) {
                dirs.push(format!("{dir}{name}/"));
            }
        }
    }
    (out, stamps)
}

pub fn walked_stamps() -> Vec<i64> {
    STAMPS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// La cartella tenuta d'occhio, quanti file se ne guardano e se è cambiata.
static WATCHED: Mutex<(String, usize)> = Mutex::new((String::new(), 0));
static CHANGED: AtomicBool = AtomicBool::new(false);

/// Tiene d'occhio una cartella: quando cambia un file, l'app si sveglia e `changed` lo dice.
pub fn watch(root: &str, max: i64) {
    static START: Once = Once::new();
    *WATCHED.lock().unwrap_or_else(|e| e.into_inner()) =
        (root.to_string(), usize::try_from(max).unwrap_or(0));
    CHANGED.store(false, Ordering::Release);
    START.call_once(|| {
        std::thread::spawn(look);
    });
}

pub fn changed() -> bool {
    CHANGED.swap(false, Ordering::AcqRel)
}

/// Guarda la cartella ogni tanto, meno spesso se è grande: così pesa sempre poco. Con la
/// finestra in secondo piano non serve: tornando, l'app guarda da sola.
fn look() {
    let mut last: Option<(String, u64)> = None;
    let mut rest = Duration::from_millis(1200);
    loop {
        std::thread::sleep(rest);
        let (root, max) = WATCHED.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if root.is_empty() || !DESK.focused() {
            last = None;
            continue;
        }
        let from = Instant::now();
        let (names, stamps) = tree(&root, max);
        let mut h = DefaultHasher::new();
        names.hash(&mut h);
        stamps.hash(&mut h);
        let seen = h.finish();
        rest = (from.elapsed() * 40).clamp(Duration::from_millis(1200), Duration::from_secs(20));
        if last.as_ref().is_some_and(|(r, s)| *r == root && *s != seen) {
            CHANGED.store(true, Ordering::Release);
            DESK.wake();
        }
        last = Some((root, seen));
    }
}

/// Un'impronta: l'ora dell'ultima modifica in millisecondi, mescolata con la lunghezza.
fn stamp_of(m: &fs::Metadata) -> Option<i64> {
    let ms = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((ms.as_millis() as i64).wrapping_mul(1021) ^ m.len() as i64)
}

/// L'impronta di un file.
pub fn stamp(path: &str) -> Option<i64> {
    stamp_of(&fs::metadata(path).ok()?)
}

pub fn size(path: &str) -> i64 {
    fs::metadata(path).map_or(-1, |m| m.len() as i64)
}

/// Il percorso intero, senza `.` e `..` e con `/` anche su Windows.
pub fn full(path: &str) -> String {
    let p = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let text = p.to_string_lossy().into_owned();
    let text = if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text
    };
    if text.len() > 3 {
        text.trim_end_matches('/').to_string()
    } else {
        text
    }
}

/// La cartella del programma koli in esecuzione.
pub fn home() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| full(&d.to_string_lossy())))
        .unwrap_or_else(|| ".".into())
}

/// Chiede una cartella con la finestra del sistema.
pub fn pick(files: bool) -> Vec<String> {
    #[cfg(windows)]
    {
        let mut dialog = rfd::FileDialog::new();
        if let Some(w) = crate::window::DESK.window() {
            struct Any<'a>(&'a winit::window::Window);
            use winit::raw_window_handle::{
                DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
            };
            impl HasWindowHandle for Any<'_> {
                fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
                    use winit::platform::windows::WindowExtWindows as _;
                    // SAFETY: serve solo a dire quale finestra sta sotto.
                    unsafe { self.0.window_handle_any_thread() }
                }
            }
            impl HasDisplayHandle for Any<'_> {
                fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
                    self.0.display_handle()
                }
            }
            dialog = dialog.set_parent(&Any(w));
        }
        let chosen = if files { dialog.pick_files() } else { dialog.pick_folder().map(|p| vec![p]) };
        chosen
            .unwrap_or_default()
            .iter()
            .map(|p| full(&p.to_string_lossy()))
            .collect()
    }
    #[cfg(not(windows))]
    {
        let ask = |program: &str, args: &[&str]| {
            let out = std::process::Command::new(program).args(args).output().ok()?;
            let rows = String::from_utf8(out.stdout).ok()?;
            let paths: Vec<String> = rows.lines().map(str::trim).filter(|r| !r.is_empty()).map(full).collect();
            (out.status.success() && !paths.is_empty()).then_some(paths)
        };
        let found = if files {
            ask("zenity", &["--file-selection", "--multiple", "--separator=\n"])
                .or_else(|| ask("kdialog", &["--getopenfilename", "--multiple", "--separate-output", "."]))
        } else {
            ask("zenity", &["--file-selection", "--directory"])
                .or_else(|| ask("kdialog", &["--getexistingdirectory"]))
        };
        found.unwrap_or_default()
    }
}

/// Apre un indirizzo web nel browser.
pub fn visit(link: &str) {
    if !(link.starts_with("https://") || link.starts_with("http://")) {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide = |s: &str| -> Vec<u16> {
            std::ffi::OsStr::new(s).encode_wide().chain([0]).collect()
        };
        let (verb, link) = (wide("open"), wide(link));
        // SAFETY: le due stringhe finiscono con zero.
        unsafe {
            windows_sys::Win32::UI::Shell::ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                link.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
            );
        }
    }
    #[cfg(not(windows))]
    if let Ok(mut c) = std::process::Command::new("xdg-open").arg(link).spawn() {
        std::thread::spawn(move || c.wait());
    }
}

/// Scrive un file con una parola segreta: su Linux lo legge solo il suo padrone, su Windows
/// sta già nella cartella personale.
pub fn write_secret(path: &str, body: &str) -> Result<(), String> {
    use std::io::Write as _;
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    open.open(path)
        .and_then(|mut f| f.write_all(body.as_bytes()))
        .map_err(|e| e.to_string())
}
