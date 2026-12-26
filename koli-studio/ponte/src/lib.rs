//! Ciò che a un programma koli manca per avere una finestra: aprirla, disegnarci dentro,
//! sapere cosa fa l'utente, far girare una shell e altri programmi. Tutto il resto, cioè
//! l'interfaccia, è scritto in koli.

mod alive;
mod disk;
mod dress;
mod font;
mod hand;
mod icon;
mod job;
mod paint;
mod photo;
mod post;
mod screen;
mod sign;
mod term;
mod web;
mod window;

use std::cell::RefCell;
use std::time::{Duration, Instant};

use paint::Painter;
use window::DESK;

thread_local! {
    static PAINTER: RefCell<Painter> = RefCell::new(Painter::new());
    /// I testi degli ultimi eventi.
    static TEXTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static CLIPBOARD: RefCell<Option<arboard::Clipboard>> = const { RefCell::new(None) };
}

fn paint<T>(f: impl FnOnce(&mut Painter) -> T) -> T {
    PAINTER.with_borrow_mut(f)
}

fn clipboard<T>(f: impl FnOnce(&mut arboard::Clipboard) -> Option<T>) -> Option<T> {
    CLIPBOARD.with_borrow_mut(|c| {
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        c.as_mut().and_then(f)
    })
}

koli_ffi::export! {
    // La finestra.

    fn open_window(title: &str, width: f64, height: f64) -> Result<(), String> {
        window::open(title, width, height)
    }

    /// Gli eventi arrivati, cinque numeri ciascuno, aspettando al massimo `ms` millisecondi.
    ///
    /// Mentre si aspetta le forme vive continuano a muoversi.
    fn wait_events(ms: i64) -> Result<Vec<f64>, String> {
        let until = Instant::now() + Duration::from_millis(ms.max(0) as u64);
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let beat = paint(|p| p.next_beat());
            let nap = beat.map_or(left, |b| b.min(left));
            let (events, texts, exposed) = DESK.take(nap.as_micros().div_ceil(1000) as i64);
            if exposed {
                paint(Painter::again)?;
            }
            if exposed || !events.is_empty() || Instant::now() >= until {
                TEXTS.set(texts);
                return Ok(events.into_iter().flatten().collect());
            }
            if beat.is_some() {
                paint(Painter::live)?;
            }
        }
    }

    fn event_text(k: i64) -> String {
        TEXTS.with_borrow(|t| usize::try_from(k).ok().and_then(|k| t.get(k).cloned()).unwrap_or_default())
    }

    fn window_width() -> f64 {
        f64::from(DESK.size().0) / DESK.scale()
    }

    fn window_height() -> f64 {
        f64::from(DESK.size().1) / DESK.scale()
    }

    fn window_scale() -> f64 {
        DESK.scale()
    }

    fn set_zoom(zoom: f64) {
        DESK.set_zoom(zoom);
    }

    fn set_title(title: &str) {
        if let Some(w) = DESK.window() {
            w.set_title(title);
        }
    }

    /// Il tema e il fondo che il sistema dà alla finestra.
    fn window_look(dark: bool, frame: i64) {
        window::look(dark, frame);
    }

    fn set_cursor(kind: i64) {
        window::cursor(kind);
    }

    fn minimize() {
        if let Some(w) = DESK.window() {
            w.set_minimized(true);
        }
    }

    fn toggle_maximized() {
        if let Some(w) = DESK.window() {
            w.set_maximized(!w.is_maximized());
        }
    }

    fn is_maximized() -> bool {
        DESK.window().is_some_and(|w| w.is_maximized() || w.fullscreen().is_some())
    }

    fn toggle_fullscreen() {
        window::toggle_fullscreen();
    }

    /// La finestra segue il puntatore finché il tasto è premuto.
    fn drag_window() {
        if let Some(w) = DESK.window() {
            let _ = w.drag_window();
        }
    }

    /// Ridimensiona da un bordo: 1 sopra, poi in senso orario fino a 8.
    fn drag_edge(edge: i64) {
        window::resize_from(edge);
    }

    /// Dove si scrive, per la tastiera delle emoji e i metodi di scrittura.
    fn typing_at(x: f64, y: f64, height: f64) {
        if let Some(w) = DESK.window() {
            let s = DESK.scale();
            w.set_ime_cursor_area(
                winit::dpi::PhysicalPosition::new(x * s, y * s),
                winit::dpi::PhysicalSize::new(1.0, height * s),
            );
        }
    }

    // Il disegno. Le misure sono in unità di koli, i colori opacità, rosso, verde e blu.

    fn begin(color: i64) {
        paint(|p| p.begin(color));
    }

    /// Mostra l'immagine; con `pace` aspetta il ritmo dello schermo.
    fn show(pace: bool) -> Result<(), String> {
        paint(|p| p.show(pace))
    }

    fn rect(x: f64, y: f64, w: f64, h: f64, r: f64, color: i64) {
        paint(|p| p.rect(x, y, w, h, r, color));
    }

    fn dot(x: f64, y: f64, r: f64, color: i64) {
        paint(|p| p.dot(x, y, r, color));
    }

    /// La casella dei messaggi, con la luce che le gira dentro; `power` da 0 a 1.
    fn aura(x: f64, y: f64, w: f64, h: f64, r: f64, power: f64, dark: bool) {
        paint(|p| p.aura(x, y, w, h, r, power, dark));
    }

    /// La sfera che gira, con il centro in `x`, `y`.
    fn orb(x: f64, y: f64, size: f64) {
        paint(|p| p.orb(x, y, size));
    }

    /// I nove punti di chi sta pensando.
    fn lattice(x: f64, y: f64, cell: f64, gap: f64, color: i64) {
        paint(|p| p.lattice(x, y, cell, gap, color));
    }

    /// Copre lo spazio fuori dagli angoli arrotondati.
    fn corners(x: f64, y: f64, w: f64, h: f64, r: f64, color: i64) {
        paint(|p| p.corners(x, y, w, h, r, color));
    }

    fn shadow(x: f64, y: f64, w: f64, h: f64, r: f64, blur: f64, color: i64) {
        paint(|p| p.shadow(x, y, w, h, r, blur, color));
    }

    /// Una sfumatura, dall'alto in basso se `down`, altrimenti da sinistra a destra.
    fn fade(x: f64, y: f64, w: f64, h: f64, from: i64, to: i64, down: bool) {
        paint(|p| p.fade(x, y, w, h, from, to, down));
    }

    fn clip(x: f64, y: f64, w: f64, h: f64) {
        paint(|p| p.clip(x, y, w, h));
    }

    fn unclip() {
        paint(Painter::unclip);
    }

    /// Da qui a `undim` tutto è più trasparente.
    fn dim(by: f64) {
        paint(|p| p.dim(by));
    }

    fn undim() {
        paint(Painter::undim);
    }

    /// Una riga di testo; `y` è a metà altezza delle maiuscole.
    fn write(s: &[u8], x: f64, y: f64, style: i64, size: f64, color: i64) {
        paint(|p| p.text(&String::from_utf8_lossy(s), x, y, style, size, color, &[]));
    }

    /// Una riga di più colori: coppie (dove finisce, colore).
    fn write_spans(s: &[u8], x: f64, y: f64, style: i64, size: f64, color: i64, spans: &[i64]) {
        paint(|p| p.text(&String::from_utf8_lossy(s), x, y, style, size, color, spans));
    }

    fn text_width(s: &[u8], style: i64, size: f64) -> f64 {
        paint(|p| f64::from(p.fonts.run(&String::from_utf8_lossy(s), style, size).width()))
    }

    /// Dove sta il cursore prima di ogni byte, e alla fine: un numero in più dei byte.
    fn text_stops(s: &[u8], style: i64, size: f64) -> Vec<f64> {
        let Ok(text) = std::str::from_utf8(s) else {
            // Non è testo: ogni byte occupa lo stesso spazio.
            let step = size * 0.6;
            return (0..=s.len()).map(|k| k as f64 * step).collect();
        };
        paint(|p| p.fonts.run(text, style, size).stops.iter().map(|&x| f64::from(x)).collect())
    }

    /// Un'icona con il centro in `x`, `y`.
    fn icon(name: &str, x: f64, y: f64, size: f64, color: i64) {
        paint(|p| p.icon(name, x, y, size, color, 0.0));
    }

    fn icon_turned(name: &str, x: f64, y: f64, size: f64, color: i64, angle: f64) {
        paint(|p| p.icon(name, x, y, size, color, angle));
    }

    /// Un pezzo di cornice o un blocco del terminale: riempie la sua casella.
    fn sign(code: i64, x: f64, y: f64, w: f64, h: f64, color: i64) {
        paint(|p| p.sign(code, x, y, w, h, color));
    }

    // Gli appunti.

    fn clipboard_text() -> String {
        clipboard(|c| c.get_text().ok()).unwrap_or_default().replace("\r\n", "\n")
    }

    fn set_clipboard(text: &[u8]) {
        clipboard(|c| c.set_text(String::from_utf8_lossy(text)).ok());
    }

    // I terminali.

    fn term_open(cwd: &str, cols: i64, rows: i64) -> Result<i64, String> {
        term::open(cwd, cols, rows)
    }

    fn term_busy(id: i64) -> bool {
        term::busy(id)
    }

    fn term_write(id: i64, text: &[u8]) {
        term::write(id, text);
    }

    fn term_resize(id: i64, cols: i64, rows: i64) {
        term::resize(id, cols, rows);
    }

    fn term_scroll(id: i64, by: i64) {
        term::scroll(id, by);
    }

    fn term_close(id: i64) {
        term::close(id);
    }

    /// Fotografa lo schermo; le tre funzioni dopo leggono la foto.
    fn term_snap(id: i64) -> i64 {
        term::snap(id)
    }

    fn term_rows(id: i64) -> Vec<String> {
        term::rows(id)
    }

    /// Pezzi di otto numeri: riga, colonna, colonne, inizio, fine, colore, sfondo, segni.
    /// Con il segno 16 il pezzo è di `sign`, e il suo numero è `segni / 256`.
    fn term_runs(id: i64) -> Vec<i64> {
        term::runs(id)
    }

    /// Riga e colonna del cursore, se si vede, colonne, righe, righe sopra, quante, finito, modi.
    fn term_state(id: i64) -> Vec<i64> {
        term::state(id)
    }

    fn term_title(id: i64) -> String {
        term::title(id)
    }

    // I processi.

    fn job_start(program: &str, args: Vec<&str>, cwd: &str, input: &[u8]) -> Result<i64, String> {
        job::start(program, &args, cwd, input, false, &[])
    }

    /// Come `job_start`, ma il programma resta in ascolto di `job_write`. `env` sono coppie
    /// nome=valore.
    fn job_open(program: &str, args: Vec<&str>, cwd: &str, env: Vec<&str>) -> Result<i64, String> {
        job::start(program, &args, cwd, b"", true, &env)
    }

    fn job_write(id: i64, text: &[u8]) {
        job::write(id, text);
    }

    /// Dice al programma che non c'è altro.
    fn job_hush(id: i64) {
        job::hush(id);
    }

    fn job_read(id: i64) -> Vec<u8> {
        job::read(id, false)
    }

    fn job_errors(id: i64) -> Vec<u8> {
        job::read(id, true)
    }

    fn job_code(id: i64) -> Option<i64> {
        job::code(id)
    }

    fn job_stop(id: i64) {
        job::stop(id);
    }

    fn find_program(name: &str) -> Option<String> {
        job::find(name)
    }

    // La porta da cui gli agenti usano lo studio.

    fn post_open() -> Result<i64, String> {
        post::open()
    }

    fn post_token() -> String {
        post::token()
    }

    /// La prossima chiamata (numero, chi chiama, messaggio), o niente.
    fn post_next() -> Vec<String> {
        post::next().map_or_else(Vec::new, |(id, from, body)| vec![id.to_string(), from, body])
    }

    fn post_reply(id: i64, body: &str) {
        post::reply(id, body);
    }

    // Lo schermo, il puntatore e la tastiera del computer.

    /// Gli schermi, quattro numeri ciascuno; prima il principale.
    fn screens() -> Vec<i64> {
        hand::screens()
    }

    /// Una foto di quella parte di schermo, tenuta come immagine `id` (o una nuova con -1).
    fn screen_look(id: i64, x: i64, y: i64, w: i64, h: i64) -> Result<i64, String> {
        let (w, h, px) = hand::look(x, y, w, h)?;
        Ok(paint(|p| p.keep(id, w, h, px)))
    }

    fn hand_go(x: i64, y: i64) -> Result<(), String> {
        hand::go(x, y)
    }

    /// Un tasto del mouse: 0 sinistro, 1 destro, 2 centrale.
    fn hand_button(which: i64, down: bool) -> Result<(), String> {
        hand::button(which, down)
    }

    fn hand_wheel(dx: i64, dy: i64) -> Result<(), String> {
        hand::wheel(dx, dy)
    }

    fn hand_press(name: &str, down: bool) -> Result<(), String> {
        hand::press(name, down)
    }

    fn hand_say(words: &str) -> Result<(), String> {
        hand::say(words)
    }

    fn hand_at() -> Vec<i64> {
        hand::at()
    }

    /// Se chi sta al computer tiene premuto Esc, in qualunque finestra.
    fn hand_escape() -> bool {
        hand::escape()
    }

    /// La finestra diventa una striscia in alto, sopra le altre, o torna com'era.
    fn window_small(on: bool, w: f64, h: f64) {
        window::small(on, w, h);
    }

    // Le immagini.

    fn picture(id: i64, x: f64, y: f64, w: f64, h: f64, r: f64) {
        paint(|p| p.picture(id, x, y, w, h, r));
    }

    fn picture_open(id: i64, path: &str) -> Result<i64, String> {
        let (w, h, px) = photo::open(path)?;
        Ok(paint(|p| p.keep(id, w, h, px)))
    }

    /// Larghezza e altezza.
    fn picture_size(id: i64) -> Vec<i64> {
        let (w, h) = paint(|p| p.picture_size(id));
        vec![i64::from(w), i64::from(h)]
    }

    /// Una copia più piccola dell'immagine, con il lato lungo di `most` pixel al massimo.
    fn picture_small(id: i64, most: i64) -> i64 {
        paint(|p| p.sized(id, most).map_or(-1, |(w, h, px)| p.keep(-1, w, h, px)))
    }

    /// L'immagine in base64, con il lato lungo di `most` pixel al massimo: JPEG o PNG.
    fn picture_code(id: i64, most: i64, png: bool) -> String {
        paint(|p| p.sized(id, most)).map_or_else(String::new, |(w, h, px)| {
            let bytes = if png { photo::png(w, h, &px) } else { photo::jpeg(w, h, &px) };
            photo::code(&bytes.unwrap_or_default())
        })
    }

    fn picture_save(id: i64, path: &str) -> Result<(), String> {
        let (w, h, px) = paint(|p| p.sized(id, 0)).ok_or("there is no picture")?;
        std::fs::write(path, photo::png(w, h, &px)?).map_err(|e| e.to_string())
    }

    /// Un file che solo chi usa lo studio può leggere.
    fn write_secret(path: &str, body: &str) -> Result<(), String> {
        disk::write_secret(path, body)
    }

    /// Un file qualsiasi in base64.
    fn file_code(path: &str) -> Result<String, String> {
        std::fs::read(path).map(|b| photo::code(&b)).map_err(|e| e.to_string())
    }

    /// Salva in `path` l'immagine copiata negli appunti, se c'è.
    fn clipboard_picture(path: &str) -> bool {
        clipboard(|c| c.get_image().ok()).is_some_and(|i| {
            photo::png(i.width as i32, i.height as i32, &i.bytes)
                .is_ok_and(|b| std::fs::write(path, b).is_ok())
        })
    }

    // Il browser.

    fn web_find() -> Option<String> {
        web::find()
    }

    fn web_open(home: &str, w: i64, h: i64, scale: f64) -> Result<(), String> {
        web::open(home, w, h, scale)
    }

    fn web_close() {
        web::close();
    }

    /// Stato (0 chiuso, 1 si apre, 2 carica, 3 pronto), indirizzo, titolo ed errore.
    fn web_state() -> Vec<String> {
        web::state()
    }

    fn web_size(w: i64, h: i64, scale: f64) {
        web::size(w, h, scale);
    }

    /// Un comando del protocollo di Chrome; la risposta la dà `web_answer`.
    fn web_call(method: &str, params: &str) -> i64 {
        web::call(method, params)
    }

    fn web_answer(id: i64) -> Option<String> {
        web::answer(id)
    }

    fn web_notes() -> Vec<String> {
        web::notes()
    }

    /// Se la pagina è cambiata la mette nell'immagine `id` (o in una nuova con -1).
    fn web_frame(id: i64) -> i64 {
        web::frame().map_or(id, |(w, h, px)| paint(|p| p.keep(id, w, h, px)))
    }

    /// Quanto è larga e alta la pagina dell'ultima immagine, nelle sue unità.
    fn web_shape() -> Vec<f64> {
        let (w, h) = web::shape();
        vec![w, h]
    }

    // I file.

    fn list_files(path: &str) -> Result<Vec<String>, String> {
        disk::list(path)
    }

    fn walk_files(root: &str, max: i64) -> Vec<String> {
        disk::walk(root, max)
    }

    /// Le impronte dei file dell'ultima `walk_files`.
    fn walked_stamps() -> Vec<i64> {
        disk::walked_stamps()
    }

    /// Tiene d'occhio una cartella: `files_changed` dice se da allora è cambiato qualcosa.
    fn watch_files(root: &str, max: i64) {
        disk::watch(root, max);
    }

    fn files_changed() -> bool {
        disk::changed()
    }

    fn file_stamp(path: &str) -> Option<i64> {
        disk::stamp(path)
    }

    fn file_size(path: &str) -> i64 {
        disk::size(path)
    }

    fn full_path(path: &str) -> String {
        disk::full(path)
    }

    fn program_folder() -> String {
        disk::home()
    }

    fn pick_folder() -> Option<String> {
        disk::pick(false).pop()
    }

    fn pick_files() -> Vec<String> {
        disk::pick(true)
    }

    /// Dà a un `.exe` l'icona dell'app e il nome `name`, e lo fa aprire senza console.
    fn dress_program(path: &str, name: &str) -> Result<(), String> {
        dress::dress(path, name)
    }

    fn visit(link: &str) {
        disk::visit(link);
    }
}
