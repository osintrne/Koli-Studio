//! I processi che lavorano in silenzio: il compilatore koli e gli agenti. Quello che
//! scrivono si accumula finché koli non lo legge.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::window::DESK;

#[derive(Default)]
struct Job {
    /// Dove si scrive a un programma che resta aperto; niente quando non ascolta più.
    ears: Mutex<Option<Sender<Vec<u8>>>>,
    out: Mutex<Vec<u8>>,
    err: Mutex<Vec<u8>>,
    code: Mutex<Option<i64>>,
    pid: u32,
}

static ALL: Mutex<Vec<Arc<Job>>> = Mutex::new(Vec::new());

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn get(id: i64) -> Option<Arc<Job>> {
    hold(&ALL).get(usize::try_from(id).ok()?).cloned()
}

fn collect(mut from: impl Read + Send + 'static, job: Arc<Job>, error: bool) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut bytes = [0u8; 16384];
        while let Ok(n) = from.read(&mut bytes) {
            if n == 0 {
                break;
            }
            let to = if error { &job.err } else { &job.out };
            hold(to).extend_from_slice(&bytes[..n]);
            DESK.wake();
        }
    })
}

/// Avvia un programma e gli dà `input`. Con `keep` resta in ascolto: `write` aggiunge altro.
/// `env` sono coppie nome=valore in più.
pub fn start(
    program: &str,
    args: &[&str],
    cwd: &str,
    input: &[u8],
    keep: bool,
    env: &[&str],
) -> Result<i64, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .env("NO_COLOR", "1")
        // Se lo studio è nato dentro un agente, i suoi agenti non sono figli di quello.
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        .envs(env.iter().filter_map(|e| e.split_once('=')))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if !cwd.is_empty() {
        command.current_dir(cwd);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // Senza aprire una finestra della console.
        command.creation_flags(0x0800_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        // Un gruppo suo: fermarlo ferma anche i processi che ha avviato.
        command.process_group(0);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("cannot start {program}: {e}"))?;
    let job = Arc::new(Job {
        pid: child.id(),
        ..Job::default()
    });
    if let Some(mut stdin) = child.stdin.take() {
        let (send, take) = channel::<Vec<u8>>();
        let _ = send.send(input.to_vec());
        if keep {
            *hold(&job.ears) = Some(send);
        }
        // Un filo suo: chi scrive non aspetta mai chi legge.
        std::thread::spawn(move || {
            for bytes in take {
                if stdin.write_all(&bytes).and_then(|()| stdin.flush()).is_err() {
                    break;
                }
            }
        });
    }
    let readers: Vec<_> = [
        child.stdout.take().map(|o| collect(o, job.clone(), false)),
        child.stderr.take().map(|e| collect(e, job.clone(), true)),
    ]
    .into_iter()
    .flatten()
    .collect();
    {
        let job = job.clone();
        std::thread::spawn(move || {
            let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
            // Il codice arriva dopo l'ultimo byte. Un programma avviato da questo e ancora
            // acceso può tenere aperta l'uscita: non lo si aspetta all'infinito.
            let end = Instant::now() + Duration::from_secs(2);
            while Instant::now() < end && !readers.iter().all(JoinHandle::is_finished) {
                std::thread::sleep(Duration::from_millis(5));
            }
            *hold(&job.code) = Some(i64::from(code));
            DESK.wake();
        });
    }
    let mut all = hold(&ALL);
    all.push(job);
    Ok((all.len() - 1) as i64)
}

/// Scrive a un programma avviato con `keep`.
pub fn write(id: i64, bytes: &[u8]) {
    if let Some(ears) = get(id).and_then(|j| hold(&j.ears).clone()) {
        let _ = ears.send(bytes.to_vec());
    }
}

/// Non c'è altro da dire: molti programmi a questo punto finiscono da soli.
pub fn hush(id: i64) {
    if let Some(job) = get(id) {
        *hold(&job.ears) = None;
    }
}

/// Ciò che è arrivato dall'ultima lettura.
pub fn read(id: i64, error: bool) -> Vec<u8> {
    get(id).map_or_else(Vec::new, |j| {
        std::mem::take(&mut *hold(if error { &j.err } else { &j.out }))
    })
}

pub fn code(id: i64) -> Option<i64> {
    get(id).and_then(|j| *hold(&j.code))
}

pub fn stop(id: i64) {
    let Some(job) = get(id) else { return };
    if hold(&job.code).is_some() {
        return;
    }
    let pid = job.pid.to_string();
    #[cfg(windows)]
    let (program, args) = ("taskkill", ["/T", "/F", "/PID", pid.as_str()]);
    #[cfg(not(windows))]
    let group = format!("-{pid}");
    #[cfg(not(windows))]
    let (program, args) = ("kill", ["-TERM", "--", group.as_str()]);
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x0800_0000);
    }
    if let Ok(mut c) = command.spawn() {
        std::thread::spawn(move || c.wait());
    }
}

/// Dove sta un programma: nel PATH o nelle cartelle in cui si installano di solito.
pub fn find(name: &str) -> Option<String> {
    if let Ok(found) = which::which(name) {
        return Some(found.to_string_lossy().into_owned());
    }
    let var = |v: &str| std::env::var_os(v).map(std::path::PathBuf::from);
    let mut dirs = Vec::new();
    if cfg!(windows) {
        if let Some(local) = var("LOCALAPPDATA") {
            dirs.push(local.join("Programs").join("koli"));
            // Dove li mettono i loro installatori: nel PATH di chi è già acceso non ci sono.
            dirs.push(local.join("Programs").join("OpenAI").join("Codex").join("bin"));
            dirs.push(local.join("agy").join("bin"));
            dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
        }
        if let Some(roaming) = var("APPDATA") {
            dirs.push(roaming.join("npm"));
        }
        if let Some(home) = var("USERPROFILE") {
            dirs.push(home.join(".local").join("bin"));
            dirs.push(home.join(".cargo").join("bin"));
        }
    } else if let Some(home) = var("HOME") {
        dirs.push(home.join(".local").join("bin"));
        dirs.push(home.join(".cargo").join("bin"));
        dirs.push(home.join(".npm-global").join("bin"));
    }
    let list = std::env::join_paths(dirs).ok()?;
    let here = std::env::current_dir().ok()?;
    which::which_in(name, Some(list), here)
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}
