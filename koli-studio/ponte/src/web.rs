//! Il browser dentro lo studio: Chrome, Edge o un altro parente, senza finestra sua. Lo
//! guida il protocollo dei suoi strumenti per sviluppatori; le immagini della pagina
//! arrivano da sole a ogni cambiamento. I comandi li compone koli, in JSON.

use std::collections::HashMap;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tungstenite::{Message, WebSocket};

use crate::hand::Shot;
use crate::photo;
use crate::window::DESK;

/// Ciò che si sa della pagina.
#[derive(Default)]
struct Page {
    on: bool,
    ready: bool,
    loading: bool,
    url: String,
    title: String,
    wrong: String,
    /// L'ultima immagine, finché koli non la prende.
    frame: Option<Shot>,
    /// Quanto è larga e alta la pagina che mostra, nelle sue unità.
    shape: (f64, f64),
    answers: HashMap<i64, String>,
    notes: Vec<String>,
    /// Una finestrella aperta dalla pagina, che la ferma finché qualcuno non risponde: che
    /// tipo è e cosa dice.
    dialog: Option<(String, String)>,
}

enum Say {
    Call(i64, String, Value),
    Size(i64, i64, f64),
    End,
}

const AT_ONCE: &str = "Il browser si è chiuso subito.";

static PAGE: Mutex<Option<Page>> = Mutex::new(None);
static MOUTH: Mutex<Option<Sender<Say>>> = Mutex::new(None);
static COUNT: Mutex<i64> = Mutex::new(1000);

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn page(f: impl FnOnce(&mut Page)) {
    f(hold(&PAGE).get_or_insert_with(Page::default));
    DESK.wake();
}

/// Il browser di questo computer, o niente.
pub fn find() -> Option<String> {
    let mut all: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        let roots = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"];
        for tail in [
            r"Google\Chrome\Application\chrome.exe",
            r"Microsoft\Edge\Application\msedge.exe",
            r"BraveSoftware\Brave-Browser\Application\brave.exe",
            r"Chromium\Application\chrome.exe",
        ] {
            all.extend(roots.iter().filter_map(std::env::var_os).map(|r| Path::new(&r).join(tail)));
        }
    }
    #[cfg(not(windows))]
    {
        for name in ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge", "brave-browser"] {
            all.extend(which::which(name));
        }
        all.push("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into());
    }
    all.into_iter().find(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned())
}

/// Apre il browser, se non lo è già, con i suoi dati nella cartella `home`.
pub fn open(home: &str, w: i64, h: i64, scale: f64) -> Result<(), String> {
    if hold(&MOUTH).is_some() {
        return Ok(());
    }
    let program = find().ok_or("Non trovo un browser: serve Chrome o Edge.")?;
    let (say, hear) = channel();
    *hold(&MOUTH) = Some(say);
    *hold(&PAGE) = Some(Page { on: true, loading: true, ..Page::default() });
    let home = PathBuf::from(home);
    std::thread::spawn(move || {
        let mut done = run(&program, &home, &hear, (w, h, scale));
        if done.as_ref().is_err_and(|e| e == AT_ONCE) {
            // Un altro studio sta già usando quei dati: ne servono di suoi.
            done = run(&program, &home.with_file_name("browser-2"), &hear, (w, h, scale));
        }
        *hold(&MOUTH) = None;
        page(|p| {
            p.on = false;
            p.ready = false;
            p.loading = false;
            p.dialog = None;
            if let Err(e) = done {
                p.wrong = e;
            }
        });
    });
    Ok(())
}

/// Chiude il browser e aspetta che lo sia davvero.
pub fn close() {
    if let Some(m) = &*hold(&MOUTH) {
        let _ = m.send(Say::End);
    }
    let until = Instant::now() + Duration::from_secs(2);
    while hold(&MOUTH).is_some() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Un comando per la pagina; la risposta arriva poi da `answer`.
pub fn call(method: &str, params: &str) -> i64 {
    let id = {
        let mut n = hold(&COUNT);
        *n += 1;
        *n
    };
    let params = serde_json::from_str(params).unwrap_or_else(|_| json!({}));
    if let Some(m) = &*hold(&MOUTH) {
        let _ = m.send(Say::Call(id, method.into(), params));
    }
    id
}

pub fn answer(id: i64) -> Option<String> {
    hold(&PAGE).as_mut()?.answers.remove(&id)
}

pub fn size(w: i64, h: i64, scale: f64) {
    if let Some(m) = &*hold(&MOUTH) {
        let _ = m.send(Say::Size(w, h, scale));
    }
}

/// Quanto è larga e alta la pagina dell'ultima immagine, nelle sue unità.
pub fn shape() -> (f64, f64) {
    hold(&PAGE).as_ref().map_or((0.0, 0.0), |p| p.shape)
}

pub fn frame() -> Option<Shot> {
    hold(&PAGE).as_mut()?.frame.take()
}

/// Stato (0 chiuso, 1 si apre, 2 carica, 3 pronto), indirizzo, titolo, errore, e la
/// finestrella aperta: che tipo è e cosa dice.
pub fn state() -> Vec<String> {
    let page = hold(&PAGE);
    let Some(p) = &*page else {
        return ["0", "", "", "", "", ""].map(String::from).to_vec();
    };
    let state = match (p.on, p.ready, p.loading) {
        (false, ..) => "0",
        (_, false, _) => "1",
        (_, _, true) => "2",
        _ => "3",
    };
    let (kind, words) = p.dialog.clone().unwrap_or_default();
    vec![state.into(), p.url.clone(), p.title.clone(), p.wrong.clone(), kind, words]
}

/// Ciò che la pagina ha scritto nella sua console dall'ultima volta.
pub fn notes() -> Vec<String> {
    hold(&PAGE).as_mut().map_or_else(Vec::new, |p| std::mem::take(&mut p.notes))
}

/// Il browser acceso. Si chiude con chi lo ha aperto, anche se lo studio finisce male.
struct Guard {
    child: Child,
    #[cfg(windows)]
    _leash: Option<std::os::windows::io::OwnedHandle>,
}

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Un gruppo di processi che finiscono tutti quando si chiude: il sistema lo chiude da sé
/// anche se lo studio si interrompe.
#[cfg(windows)]
fn leash(child: &Child) -> Option<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    // SAFETY: il gruppo è appena nato ed è solo nostro; la struttura è grande quanto si dice.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return None;
        }
        let owned = OwnedHandle::from_raw_handle(job);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        AssignProcessToJobObject(job, child.as_raw_handle());
        Some(owned)
    }
}

fn start(program: &str, home: &Path, (w, h, scale): (i64, i64, f64)) -> Result<(Guard, String), String> {
    std::fs::create_dir_all(home).map_err(|e| e.to_string())?;
    let port_file = home.join("DevToolsActivePort");
    let _ = std::fs::remove_file(&port_file);
    let mut command = Command::new(program);
    command
        .arg("--headless=new")
        .arg("--remote-debugging-port=0")
        .arg(format!("--user-data-dir={}", home.display()))
        .arg(format!("--window-size={w},{h}"))
        // Le immagini della pagina hanno la nitidezza che c'è qui, non quella chiesta dopo.
        .arg(format!("--force-device-scale-factor={scale}"))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-features=Translate,MediaRouter",
            "--disable-background-networking",
            "--mute-audio",
            "about:blank",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Chrome rifiuta la sua gabbia quando lo avvia l'amministratore di Linux.
    #[cfg(unix)]
    if std::fs::metadata("/proc/self").is_ok_and(|m| std::os::unix::fs::MetadataExt::uid(&m) == 0) {
        command.arg("--no-sandbox");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x0800_0000);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt as _;
        // SAFETY: una sola chiamata al sistema, permessa tra `fork` ed `exec`.
        unsafe {
            command.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                Ok(())
            });
        }
    }
    let child = command.spawn().map_err(|e| format!("Il browser non parte: {e}"))?;
    let mut child = Guard {
        #[cfg(windows)]
        _leash: leash(&child),
        child,
    };
    let until = Instant::now() + Duration::from_secs(25);
    loop {
        if let Ok(text) = std::fs::read_to_string(&port_file) {
            let mut rows = text.lines();
            if let (Some(port), Some(path)) = (rows.next(), rows.next()) {
                return Ok((child, format!("ws://127.0.0.1:{port}{path}")));
            }
        }
        if child.child.try_wait().ok().flatten().is_some() {
            return Err(AT_ONCE.into());
        }
        if Instant::now() > until {
            return Err("Il browser non risponde.".into());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

struct Line {
    socket: WebSocket<TcpStream>,
    session: String,
    /// I numeri dei messaggi mandati da qui, che koli non aspetta.
    own: i64,
}

impl Line {
    fn send(&mut self, id: i64, method: &str, params: &Value) -> Result<(), String> {
        let mut m = json!({ "id": id, "method": method, "params": params });
        if !self.session.is_empty() {
            m["sessionId"] = json!(self.session);
        }
        self.socket.send(Message::text(m.to_string())).map_err(|e| e.to_string())
    }

    fn tell(&mut self, method: &str, params: Value) -> Result<i64, String> {
        self.own += 1;
        self.send(self.own, method, &params)?;
        Ok(self.own)
    }

    /// Il prossimo messaggio, se è già arrivato.
    fn hear(&mut self) -> Result<Option<Value>, String> {
        match self.socket.read() {
            Ok(Message::Text(t)) => Ok(serde_json::from_str(&t).ok()),
            Ok(Message::Close(_)) => Err(String::new()),
            Ok(_) => Ok(None),
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
            {
                Ok(None)
            }
            Err(e) => Err(e.to_string()),
        }
    }

    /// Chiede e aspetta la risposta, per i primi passi.
    fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.tell(method, params)?;
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            if let Some(m) = self.hear()? {
                if m["id"].as_i64() == Some(id) {
                    return Ok(m["result"].clone());
                }
            }
        }
        Err(format!("Il browser non risponde a {method}."))
    }

    fn fit(&mut self, (w, h, scale): (i64, i64, f64)) -> Result<(), String> {
        self.tell(
            "Emulation.setDeviceMetricsOverride",
            json!({ "width": w, "height": h, "deviceScaleFactor": scale, "mobile": false }),
        )?;
        // Un poco di più: se non ci sta per un pixel la rimpicciolisce, e perde nitidezza.
        let (w, h) = ((w as f64 * scale) as i64 + 4, (h as f64 * scale) as i64 + 4);
        self.tell("Page.stopScreencast", json!({}))?;
        self.tell(
            "Page.startScreencast",
            json!({ "format": "jpeg", "quality": 86, "maxWidth": w, "maxHeight": h }),
        )?;
        Ok(())
    }
}

fn run(program: &str, home: &Path, hear: &Receiver<Say>, size: (i64, i64, f64)) -> Result<(), String> {
    let (_browser, address) = start(program, home, size)?;
    let host = address.trim_start_matches("ws://").split('/').next().unwrap_or("").to_string();
    let tcp = TcpStream::connect(&host).map_err(|e| e.to_string())?;
    let _ = tcp.set_nodelay(true);
    let (socket, _) = tungstenite::client(address.as_str(), tcp).map_err(|e| e.to_string())?;
    let _ = socket.get_ref().set_read_timeout(Some(Duration::from_millis(6)));
    let mut line = Line { socket, session: String::new(), own: 0 };
    let target = line.ask("Target.createTarget", json!({ "url": "about:blank" }))?;
    let target = target["targetId"].as_str().unwrap_or("").to_string();
    let session = line.ask("Target.attachToTarget", json!({ "targetId": target, "flatten": true }))?;
    line.tell("Browser.setDownloadBehavior", json!({ "behavior": "deny" }))?;
    line.tell("Target.setDiscoverTargets", json!({ "discover": true }))?;
    line.session = session["sessionId"].as_str().unwrap_or("").to_string();
    for domain in ["Page.enable", "Runtime.enable", "Log.enable", "DOM.enable"] {
        line.tell(domain, json!({}))?;
    }
    line.fit(size)?;
    page(|p| {
        p.ready = true;
        p.loading = false;
    });
    loop {
        loop {
            match hear.try_recv() {
                Ok(Say::Call(id, method, params)) => line.send(id, &method, &params)?,
                Ok(Say::Size(w, h, scale)) => line.fit((w, h, scale))?,
                Ok(Say::End) | Err(TryRecvError::Disconnected) => return Ok(()),
                Err(TryRecvError::Empty) => break,
            }
        }
        if let Some(m) = line.hear()? {
            take(&mut line, &m, &target)?;
        }
    }
}

fn take(line: &mut Line, m: &Value, target: &str) -> Result<(), String> {
    if let Some(id) = m["id"].as_i64() {
        if id > 1000 {
            let body = if m["error"].is_null() { &m["result"] } else { m };
            page(|p| {
                p.answers.insert(id, body.to_string());
            });
        }
        return Ok(());
    }
    let d = &m["params"];
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    match m["method"].as_str().unwrap_or("") {
        "Page.screencastFrame" => {
            line.tell("Page.screencastFrameAck", json!({ "sessionId": d["sessionId"] }))?;
            let bytes = photo::decoded(d["data"].as_str().unwrap_or("").as_bytes());
            let side = |k: &str| d["metadata"][k].as_f64().unwrap_or(0.0);
            let shape = (side("deviceWidth"), side("deviceHeight"));
            if let Ok(shot) = photo::from_jpeg(&bytes) {
                page(|p| {
                    p.frame = Some(shot);
                    p.shape = shape;
                });
            }
        }
        "Page.frameStartedLoading" if d["frameId"] == target => page(|p| p.loading = true),
        "Page.frameStoppedLoading" if d["frameId"] == target => page(|p| p.loading = false),
        "Page.frameNavigated" if d["frame"]["parentId"].is_null() => {
            // Una pagina che non si apre ha un indirizzo suo: si mostra quello cercato.
            let mut url = text(&d["frame"]["unreachableUrl"]);
            if url.is_empty() {
                url = text(&d["frame"]["url"]);
            }
            page(|p| {
                p.url = url;
                p.wrong.clear();
            });
        }
        "Page.navigatedWithinDocument" if d["frameId"] == target => {
            let url = text(&d["url"]);
            page(|p| p.url = url);
        }
        "Target.targetInfoChanged" if d["targetInfo"]["targetId"] == target => {
            let title = text(&d["targetInfo"]["title"]);
            page(|p| p.title = title);
        }
        // Una finestra nuova si apre al posto di questa.
        "Page.windowOpen" => {
            line.tell("Page.navigate", json!({ "url": d["url"] }))?;
        }
        "Target.targetCreated"
            if d["targetInfo"]["type"] == "page" && d["targetInfo"]["openerId"] == target =>
        {
            line.tell("Target.closeTarget", json!({ "targetId": d["targetInfo"]["targetId"] }))?;
        }
        "Page.javascriptDialogOpening" => {
            let (kind, words) = (text(&d["type"]), text(&d["message"]));
            if kind == "beforeunload" {
                line.tell("Page.handleJavaScriptDialog", json!({ "accept": true }))?;
            } else {
                page(|p| p.dialog = Some((kind, words)));
            }
        }
        "Page.javascriptDialogClosed" => page(|p| p.dialog = None),
        "Runtime.consoleAPICalled" => {
            let words: Vec<String> = d["args"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|v| match &v["value"] {
                            Value::Null => text(&v["description"]),
                            Value::String(s) => s.clone(),
                            v => v.to_string(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            note(&text(&d["type"]), &words.join(" "));
        }
        "Runtime.exceptionThrown" => {
            let e = &d["exceptionDetails"];
            let more = text(&e["exception"]["description"]);
            note("error", if more.is_empty() { e["text"].as_str().unwrap_or("") } else { &more });
        }
        "Log.entryAdded" => {
            let e = &d["entry"];
            note(&text(&e["level"]), &format!("{} {}", text(&e["text"]), text(&e["url"])));
        }
        "Target.targetCrashed" | "Inspector.targetCrashed" => return Err("La pagina si è interrotta.".into()),
        _ => {}
    }
    Ok(())
}

fn note(kind: &str, words: &str) {
    let mut row = format!("[{kind}] {words}");
    if row.len() > 2000 {
        let end = (0..=2000).rev().find(|&i| row.is_char_boundary(i)).unwrap_or(0);
        row.truncate(end);
    }
    page(|p| {
        p.notes.push(row);
        if p.notes.len() > 200 {
            p.notes.remove(0);
        }
    });
}
