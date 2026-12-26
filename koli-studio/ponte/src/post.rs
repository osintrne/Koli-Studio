//! La porta da cui gli agenti usano lo studio: un piccolo server HTTP che ascolta solo su
//! questo computer e capisce il protocollo MCP. Qui si leggono e si scrivono i messaggi;
//! cosa fare lo decide koli, che li prende uno alla volta con `next` e risponde.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use crate::window::DESK;

/// Un messaggio più lungo di così non è di un agente.
const MOST: usize = 24 << 20;

struct Call {
    /// Chi chiama: la parola dopo `/mcp/`.
    from: String,
    body: String,
    answer: Sender<String>,
}

struct Office {
    port: u16,
    token: String,
}

static OFFICE: OnceLock<Office> = OnceLock::new();
static WAITING: Mutex<VecDeque<(i64, Call)>> = Mutex::new(VecDeque::new());
static TAKEN: Mutex<Vec<(i64, Sender<String>)>> = Mutex::new(Vec::new());
static COUNT: Mutex<i64> = Mutex::new(0);

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Apre la porta, una volta sola, e ne ritorna il numero.
pub fn open() -> Result<i64, String> {
    if let Some(o) = OFFICE.get() {
        return Ok(i64::from(o.port));
    }
    let door = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    let port = door.local_addr().map_err(|e| e.to_string())?.port();
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let _ = OFFICE.set(Office { port, token });
    std::thread::spawn(move || {
        for guest in door.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = serve(guest);
            });
        }
    });
    Ok(i64::from(port))
}

/// La parola segreta che ogni chiamata deve portare con sé: nuova a ogni avvio.
pub fn token() -> String {
    OFFICE.get().map_or_else(String::new, |o| o.token.clone())
}

/// La prossima chiamata: numero, chi chiama e messaggio.
pub fn next() -> Option<(i64, String, String)> {
    let (id, call) = hold(&WAITING).pop_front()?;
    hold(&TAKEN).push((id, call.answer));
    Some((id, call.from, call.body))
}

pub fn reply(id: i64, body: &str) {
    let mut taken = hold(&TAKEN);
    if let Some(at) = taken.iter().position(|(k, _)| *k == id) {
        let (_, answer) = taken.swap_remove(at);
        let _ = answer.send(body.to_string());
    }
}

struct Letter {
    method: String,
    path: String,
    allowed: bool,
    body: Vec<u8>,
    stay: bool,
}

fn read(from: &mut BufReader<TcpStream>, office: &Office) -> Option<Letter> {
    let mut line = String::new();
    if from.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut words = line.split_whitespace();
    let mut letter = Letter {
        method: words.next()?.to_string(),
        path: words.next()?.to_string(),
        allowed: false,
        body: Vec::new(),
        stay: !line.trim_end().ends_with("1.0"),
    };
    let (mut length, mut local, mut foreign) = (0usize, false, false);
    let mut chunked = false;
    for _ in 0..200 {
        line.clear();
        if from.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let row = line.trim_end();
        if row.is_empty() {
            break;
        }
        let Some((name, value)) = row.split_once(':') else { continue };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.parse().ok()?,
            "transfer-encoding" => chunked = value.eq_ignore_ascii_case("chunked"),
            "authorization" => {
                letter.allowed = value.strip_prefix("Bearer ").is_some_and(|t| same(t, &office.token));
            }
            // Una pagina web non può arrivare qui nemmeno fingendo un altro nome.
            "host" => {
                local = value == format!("127.0.0.1:{}", office.port)
                    || value == format!("localhost:{}", office.port);
            }
            "origin" => foreign = true,
            "connection" if value.eq_ignore_ascii_case("close") => letter.stay = false,
            _ => {}
        }
    }
    letter.allowed &= local && !foreign;
    if chunked {
        loop {
            line.clear();
            from.read_line(&mut line).ok()?;
            let n = usize::from_str_radix(line.trim().split(';').next()?, 16).ok()?;
            if n + letter.body.len() > MOST {
                return None;
            }
            let at = letter.body.len();
            letter.body.resize(at + n, 0);
            from.read_exact(&mut letter.body[at..]).ok()?;
            line.clear();
            from.read_line(&mut line).ok()?;
            if n == 0 {
                break;
            }
        }
    } else {
        if length > MOST {
            return None;
        }
        letter.body.resize(length, 0);
        from.read_exact(&mut letter.body).ok()?;
    }
    Some(letter)
}

/// Confronta due parole senza dire, dal tempo che ci mette, dove smettono di essere uguali.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn short(to: &mut TcpStream, code: &str) -> std::io::Result<()> {
    write!(to, "HTTP/1.1 {code}\r\ncontent-length: 0\r\n\r\n")
}

fn serve(guest: TcpStream) -> std::io::Result<()> {
    let Some(office) = OFFICE.get() else { return Ok(()) };
    let _ = guest.set_nodelay(true);
    let mut to = guest.try_clone()?;
    let mut from = BufReader::new(guest);
    while let Some(letter) = read(&mut from, office) {
        if !letter.allowed {
            short(&mut to, "401 Unauthorized")?;
            return Ok(());
        }
        let Some(who) = letter.path.strip_prefix("/mcp/") else {
            short(&mut to, "404 Not Found")?;
            continue;
        };
        if letter.method == "DELETE" {
            short(&mut to, "200 OK")?;
            continue;
        }
        if letter.method != "POST" {
            // Non c'è niente da raccontare senza una domanda.
            short(&mut to, "405 Method Not Allowed")?;
            continue;
        }
        let body = String::from_utf8_lossy(&letter.body).into_owned();
        // Un avviso non ha numero e non vuole risposta.
        if !body.contains("\"id\"") {
            short(&mut to, "202 Accepted")?;
            continue;
        }
        let (send, take) = channel();
        let id = {
            let mut n = hold(&COUNT);
            *n += 1;
            *n
        };
        let from_who = who.split(['?', '/']).next().unwrap_or("").to_string();
        hold(&WAITING).push_back((id, Call { from: from_who, body, answer: send }));
        DESK.wake();
        // Molte risposte sono immediate. Le altre arrivano a pezzi, con un segno di vita
        // ogni tanto: così chi aspetta non pensa che la linea sia caduta.
        match take.recv_timeout(Duration::from_millis(900)) {
            Ok(body) => {
                write!(
                    to,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n",
                    body.len()
                )?;
                to.write_all(body.as_bytes())?;
            }
            Err(RecvTimeoutError::Timeout) => {
                write!(
                    to,
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncache-control: no-cache\r\ntransfer-encoding: chunked\r\n\r\n"
                )?;
                let mut piece = |s: &str| -> std::io::Result<()> {
                    write!(to, "{:x}\r\n{s}\r\n", s.len())?;
                    to.flush()
                };
                loop {
                    match take.recv_timeout(Duration::from_secs(8)) {
                        Ok(body) => {
                            piece(&format!("event: message\ndata: {body}\n\n"))?;
                            break;
                        }
                        Err(RecvTimeoutError::Timeout) => piece(": ci sono\n\n")?,
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
                to.write_all(b"0\r\n\r\n")?;
            }
            Err(RecvTimeoutError::Disconnected) => short(&mut to, "500 Internal Server Error")?,
        }
        to.flush()?;
        if !letter.stay {
            break;
        }
    }
    Ok(())
}
