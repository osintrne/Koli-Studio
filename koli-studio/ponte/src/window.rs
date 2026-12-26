//! La finestra. Il ciclo di eventi del sistema gira in un filo suo; il programma koli
//! resta nel filo principale, prende gli eventi da una coda e disegna quando vuole.
//! Così la finestra risponde sempre, anche mentre la si sposta o la si ridimensiona.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopBuilder};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{CursorIcon, Fullscreen, Icon, ResizeDirection, Theme, Window, WindowId, WindowLevel};

// I tipi di evento, come li legge `ui.koli`. Ogni evento sono cinque numeri.
const MOVE: f64 = 1.0;
const DOWN: f64 = 2.0;
const UP: f64 = 3.0;
const WHEEL: f64 = 4.0;
const KEY: f64 = 5.0;
const TEXT: f64 = 6.0;
const SIZE: f64 = 7.0;
const FOCUS: f64 = 8.0;
const CLOSE: f64 = 9.0;
const DROP: f64 = 10.0;
const LEAVE: f64 = 11.0;
const WAKE: f64 = 12.0;

#[derive(Default)]
struct Queue {
    events: Vec<[f64; 5]>,
    texts: Vec<String>,
}

/// Tutto ciò che i due fili condividono.
pub struct Desk {
    queue: Mutex<Queue>,
    bell: Condvar,
    /// Larghezza e altezza in pixel, una per metà.
    size: AtomicU64,
    /// Pixel per unità di koli: la scala dello schermo e lo zoom scelto dall'utente.
    screen: AtomicU64,
    zoom: AtomicU64,
    /// Il sistema ha perso il contenuto della finestra: va mostrato di nuovo.
    exposed: AtomicBool,
    /// L'ultima misura disegnata, per tenere il bordo e il contenuto insieme.
    painted: Mutex<(u32, u32)>,
    painted_bell: Condvar,
    shown: AtomicBool,
    /// Se la finestra è quella in primo piano.
    focus: AtomicBool,
    /// Se il tema è scuro: lo chiedono i programmi nel terminale.
    dark: AtomicBool,
    window: OnceLock<Arc<Window>>,
}

pub static DESK: Desk = Desk {
    queue: Mutex::new(Queue {
        events: Vec::new(),
        texts: Vec::new(),
    }),
    bell: Condvar::new(),
    size: AtomicU64::new(0),
    screen: AtomicU64::new(0x3ff0_0000_0000_0000),
    zoom: AtomicU64::new(0x3ff0_0000_0000_0000),
    exposed: AtomicBool::new(false),
    painted: Mutex::new((0, 0)),
    painted_bell: Condvar::new(),
    shown: AtomicBool::new(false),
    focus: AtomicBool::new(true),
    dark: AtomicBool::new(true),
    window: OnceLock::new(),
};

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Desk {
    pub fn window(&self) -> Option<&Arc<Window>> {
        self.window.get()
    }

    /// Una finestra che non c'è, per le prove.
    #[cfg(test)]
    pub fn pretend(&self, w: u32, h: u32) {
        self.set_size(PhysicalSize::new(w, h));
        self.screen.store(1f64.to_bits(), Ordering::Release);
        self.zoom.store(1f64.to_bits(), Ordering::Release);
    }

    pub fn size(&self) -> (u32, u32) {
        let s = self.size.load(Ordering::Acquire);
        ((s >> 32) as u32, s as u32)
    }

    fn set_size(&self, s: PhysicalSize<u32>) {
        let packed = u64::from(s.width) << 32 | u64::from(s.height);
        self.size.store(packed, Ordering::Release);
    }

    pub fn scale(&self) -> f64 {
        f64::from_bits(self.screen.load(Ordering::Acquire))
            * f64::from_bits(self.zoom.load(Ordering::Acquire))
    }

    pub fn dark(&self) -> bool {
        self.dark.load(Ordering::Acquire)
    }

    pub fn focused(&self) -> bool {
        self.focus.load(Ordering::Acquire)
    }

    /// Se la finestra si vede: ridotta a icona non serve disegnare niente.
    pub fn visible(&self) -> bool {
        self.shown.load(Ordering::Acquire)
            && !self.window().is_some_and(|w| w.is_minimized() == Some(true))
    }

    pub fn set_zoom(&self, zoom: f64) {
        self.zoom
            .store(zoom.clamp(0.5, 3.0).to_bits(), Ordering::Release);
    }

    fn push(&self, event: [f64; 5]) {
        let mut q = hold(&self.queue);
        // Di più movimenti di fila conta l'ultimo; le rotelle si sommano.
        match q.events.last_mut() {
            Some(last) if last[0] == event[0] && (event[0] == MOVE || event[0] == SIZE) => {
                *last = event;
            }
            Some(last) if last[0] == WHEEL && event[0] == WHEEL && last[3] == event[3] => {
                last[1] += event[1];
                last[2] += event[2];
            }
            Some(last) if last[0] == WAKE && event[0] == WAKE => {}
            _ => q.events.push(event),
        }
        drop(q);
        self.bell.notify_all();
    }

    fn push_text(&self, kind: f64, text: String) {
        let mut q = hold(&self.queue);
        let at = q.texts.len() as f64;
        q.texts.push(text);
        q.events.push([kind, at, 0.0, 0.0, 0.0]);
        drop(q);
        self.bell.notify_all();
    }

    /// Un processo o un terminale ha qualcosa di nuovo da mostrare.
    pub fn wake(&self) {
        self.push([WAKE, 0.0, 0.0, 0.0, 0.0]);
    }

    /// Gli eventi arrivati, aspettando al massimo `ms` millisecondi (negativo: per sempre).
    /// Il secondo valore dice se la finestra va mostrata di nuovo.
    pub fn take(&self, ms: i64) -> (Vec<[f64; 5]>, Vec<String>, bool) {
        let until = u64::try_from(ms)
            .ok()
            .map(|ms| Instant::now() + Duration::from_millis(ms));
        let mut q = hold(&self.queue);
        loop {
            let exposed = self.exposed.swap(false, Ordering::AcqRel);
            if exposed || !q.events.is_empty() {
                return (
                    std::mem::take(&mut q.events),
                    std::mem::take(&mut q.texts),
                    exposed,
                );
            }
            q = match until {
                None => self.bell.wait(q).unwrap_or_else(PoisonError::into_inner),
                Some(until) => {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return (Vec::new(), Vec::new(), false);
                    }
                    self.bell
                        .wait_timeout(q, left)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
            };
        }
    }

    /// Da chiamare dopo aver mostrato un'immagine di queste misure.
    pub fn done(&self, size: (u32, u32)) {
        *hold(&self.painted) = size;
        self.painted_bell.notify_all();
        if !self.shown.swap(true, Ordering::AcqRel) {
            if let Some(w) = self.window() {
                w.set_visible(true);
                w.focus_window();
            }
        }
    }

    /// La finestra va mostrata di nuovo per intero.
    fn expose(&self) {
        self.exposed.store(true, Ordering::Release);
        // Il lucchetto evita di suonare tra il controllo e l'attesa.
        drop(hold(&self.queue));
        self.bell.notify_all();
    }

    /// Il filo della finestra aspetta che il contenuto abbia la nuova misura: il bordo
    /// non corre avanti mentre si ridimensiona.
    fn wait_painted(&self, size: (u32, u32)) {
        if !self.shown.load(Ordering::Acquire) {
            return;
        }
        let until = Instant::now() + Duration::from_millis(48);
        let mut p = hold(&self.painted);
        while *p != size {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            p = self
                .painted_bell
                .wait_timeout(p, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

struct Click {
    when: Instant,
    x: f64,
    y: f64,
    button: f64,
    count: f64,
}

struct Handler {
    title: String,
    width: f64,
    height: f64,
    ready: Option<mpsc::Sender<Result<(), String>>>,
    mods: ModifiersState,
    /// Il puntatore, in pixel.
    x: f64,
    y: f64,
    click: Option<Click>,
}

impl Handler {
    fn create(&self, target: &ActiveEventLoop) -> Result<Arc<Window>, String> {
        let icon = |side: u32| {
            Icon::from_rgba(crate::icon::app_icon(side as usize), side, side).ok()
        };
        #[allow(unused_mut)]
        let mut look = Window::default_attributes()
            .with_title(&self.title)
            .with_inner_size(LogicalSize::new(self.width, self.height))
            .with_min_inner_size(LogicalSize::new(640.0, 420.0))
            .with_decorations(false)
            .with_visible(false)
            .with_window_icon(icon(32));
        #[cfg(windows)]
        {
            use winit::platform::windows::{CornerPreference, WindowAttributesExtWindows as _};
            look = look
                .with_corner_preference(CornerPreference::Round)
                .with_taskbar_icon(icon(256));
        }
        #[cfg(target_os = "linux")]
        {
            use winit::platform::wayland::WindowAttributesExtWayland as _;
            look = look.with_name("koli-studio", "koli-studio");
        }
        // Al centro dello schermo, senza superarne i bordi.
        if let Some(m) = target
            .primary_monitor()
            .or_else(|| target.available_monitors().next())
        {
            let scale = m.scale_factor();
            let area = m.size().to_logical::<f64>(scale);
            let at = m.position().to_logical::<f64>(scale);
            let w = self.width.min(area.width - 48.0).max(640.0);
            let h = self.height.min(area.height - 96.0).max(420.0);
            look = look
                .with_inner_size(LogicalSize::new(w, h))
                .with_position(LogicalPosition::new(
                    at.x + (area.width - w) / 2.0,
                    at.y + ((area.height - h) / 2.0 - 16.0).max(0.0),
                ));
        }
        let window = target
            .create_window(look)
            .map_err(|e| format!("cannot open the window: {e}"))?;
        window.set_ime_allowed(true);
        Ok(Arc::new(window))
    }

    fn mods(&self) -> f64 {
        let m = self.mods;
        f64::from(
            u8::from(m.shift_key())
                + 2 * u8::from(m.control_key())
                + 4 * u8::from(m.alt_key())
                + 8 * u8::from(m.super_key()),
        )
    }

    fn at(&self) -> (f64, f64) {
        let s = DESK.scale();
        (self.x / s, self.y / s)
    }

    fn key(&self, e: &KeyEvent) {
        if e.state != ElementState::Pressed {
            return;
        }
        let code = code_of(e);
        if code != 0 {
            DESK.push([KEY, code as f64, self.mods(), f64::from(e.repeat), 0.0]);
        }
        // AltGr arriva come Ctrl e Alt insieme: sulla tastiera italiana scrive `@ # [ ]`.
        let (ctrl, alt) = (self.mods.control_key(), self.mods.alt_key());
        if ctrl != alt || self.mods.super_key() {
            return;
        }
        if let Some(text) = e.text.as_deref() {
            if !text.is_empty() && !text.chars().any(char::is_control) {
                DESK.push_text(TEXT, text.to_string());
            }
        }
    }

    fn button(&mut self, state: ElementState, button: MouseButton) {
        let which = match button {
            MouseButton::Left => 0.0,
            MouseButton::Right => 1.0,
            MouseButton::Middle => 2.0,
            MouseButton::Back => 3.0,
            MouseButton::Forward => 4.0,
            MouseButton::Other(_) => return,
        };
        let (x, y) = self.at();
        if state == ElementState::Released {
            DESK.push([UP, x, y, which, 16.0 * self.mods()]);
            return;
        }
        let now = Instant::now();
        let count = match &self.click {
            Some(c)
                if c.button == which
                    && now - c.when < Duration::from_millis(420)
                    && (c.x - x).abs() < 4.0
                    && (c.y - y).abs() < 4.0 =>
            {
                c.count % 3.0 + 1.0
            }
            _ => 1.0,
        };
        self.click = Some(Click {
            when: now,
            x,
            y,
            button: which,
            count,
        });
        DESK.push([DOWN, x, y, which, count.min(15.0) + 16.0 * self.mods()]);
    }
}

impl ApplicationHandler for Handler {
    fn resumed(&mut self, target: &ActiveEventLoop) {
        let Some(ready) = self.ready.take() else {
            return;
        };
        let made = self.create(target).map(|w| {
            DESK.set_size(w.inner_size());
            DESK.screen
                .store(w.scale_factor().to_bits(), Ordering::Release);
            let _ = DESK.window.set(w);
        });
        let failed = made.is_err();
        let _ = ready.send(made);
        if failed {
            target.exit();
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                (self.x, self.y) = (position.x, position.y);
                let (x, y) = self.at();
                DESK.push([MOVE, x, y, 0.0, 0.0]);
            }
            WindowEvent::CursorLeft { .. } => DESK.push([LEAVE, 0.0, 0.0, 0.0, 0.0]),
            WindowEvent::MouseInput { state, button, .. } => self.button(state, button),
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y, fine) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => {
                        (f64::from(x) * 96.0, f64::from(y) * 96.0, 0.0)
                    }
                    MouseScrollDelta::PixelDelta(p) => {
                        let s = DESK.scale();
                        (p.x / s, p.y / s, 1.0)
                    }
                };
                DESK.push([WHEEL, x, y, fine, self.mods()]);
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => self.key(&event),
            WindowEvent::Ime(Ime::Commit(text)) if !text.is_empty() => {
                DESK.push_text(TEXT, text);
            }
            WindowEvent::Resized(size) => {
                DESK.set_size(size);
                DESK.push([SIZE, 0.0, 0.0, 0.0, 0.0]);
                if size.width > 0 && size.height > 0 {
                    DESK.wait_painted((size.width, size.height));
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                DESK.screen.store(scale_factor.to_bits(), Ordering::Release);
                DESK.push([SIZE, 0.0, 0.0, 0.0, 0.0]);
            }
            WindowEvent::Focused(on) => {
                DESK.focus.store(on, Ordering::Release);
                DESK.push([FOCUS, f64::from(on), 0.0, 0.0, 0.0]);
            }
            WindowEvent::CloseRequested => DESK.push([CLOSE, 0.0, 0.0, 0.0, 0.0]),
            WindowEvent::DroppedFile(path) => {
                DESK.push_text(DROP, path.to_string_lossy().into_owned());
            }
            WindowEvent::RedrawRequested => {
                DESK.expose();
            }
            _ => {}
        }
    }
}

/// Il numero di un tasto: i tasti speciali da 1 a 40, gli altri il loro carattere maiuscolo.
fn code_of(e: &KeyEvent) -> u32 {
    // Il tasto a sinistra dell'1 apre il terminale su ogni tastiera.
    if e.physical_key == PhysicalKey::Code(KeyCode::Backquote) {
        return u32::from('`');
    }
    match e.key_without_modifiers() {
        Key::Named(n) => match n {
            NamedKey::Enter => 1,
            NamedKey::Escape => 2,
            NamedKey::Backspace => 3,
            NamedKey::Delete => 4,
            NamedKey::Tab => 5,
            NamedKey::ArrowLeft => 6,
            NamedKey::ArrowRight => 7,
            NamedKey::ArrowUp => 8,
            NamedKey::ArrowDown => 9,
            NamedKey::Home => 10,
            NamedKey::End => 11,
            NamedKey::PageUp => 12,
            NamedKey::PageDown => 13,
            NamedKey::F1 => 14,
            NamedKey::F2 => 15,
            NamedKey::F5 => 18,
            NamedKey::F11 => 24,
            NamedKey::F12 => 25,
            NamedKey::Space => 32,
            _ => 0,
        },
        Key::Character(s) => s
            .chars()
            .next()
            .and_then(|c| c.to_uppercase().next())
            .map_or(0, u32::from),
        _ => 0,
    }
}

fn run(title: String, width: f64, height: f64, ready: mpsc::Sender<Result<(), String>>) {
    let mut builder: EventLoopBuilder<()> = EventLoop::builder();
    #[cfg(windows)]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows as _;
        builder.with_any_thread(true);
    }
    #[cfg(target_os = "linux")]
    {
        use winit::platform::{wayland, x11};
        x11::EventLoopBuilderExtX11::with_any_thread(&mut builder, true);
        wayland::EventLoopBuilderExtWayland::with_any_thread(&mut builder, true);
    }
    let events = match builder.build() {
        Ok(events) => events,
        Err(e) => {
            let _ = ready.send(Err(format!("no screen to open a window on: {e}")));
            return;
        }
    };
    events.set_control_flow(ControlFlow::Wait);
    let mut handler = Handler {
        title,
        width,
        height,
        ready: Some(ready),
        mods: ModifiersState::empty(),
        x: -1.0,
        y: -1.0,
        click: None,
    };
    let _ = events.run_app(&mut handler);
    DESK.push([CLOSE, 0.0, 0.0, 0.0, 0.0]);
}

/// Apre la finestra e torna quando esiste.
pub fn open(title: &str, width: f64, height: f64) -> Result<(), String> {
    if DESK.window().is_some() {
        return Err("the window is already open".into());
    }
    #[cfg(windows)]
    console();
    let (ready, opened) = mpsc::channel();
    let title = title.to_string();
    std::thread::Builder::new()
        .name("window".into())
        .spawn(move || run(title, width, height, ready))
        .map_err(|e| e.to_string())?;
    opened
        .recv()
        .unwrap_or_else(|_| Err("the window did not open".into()))
}

/// Un programma koli è un programma da console: se la console è nata solo per lui
/// (doppio clic), si chiude. Gli errori vanno allora in un file.
#[cfg(windows)]
fn console() {
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::System::Console::{
        FreeConsole, GetConsoleProcessList, SetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };
    let mut ids = [0u32; 2];
    // SAFETY: `ids` ha due posti.
    let count = unsafe { GetConsoleProcessList(ids.as_mut_ptr(), 2) };
    if count >= 2 {
        return;
    }
    if count == 1 {
        // SAFETY: nessun argomento.
        unsafe { FreeConsole() };
    }
    let log = std::env::temp_dir().join("koli-studio.log");
    if let Ok(file) = std::fs::File::create(log) {
        let handle = file.into_raw_handle();
        // SAFETY: il file resta aperto per tutta la vita del programma.
        unsafe {
            SetStdHandle(STD_ERROR_HANDLE, handle.cast());
            SetStdHandle(STD_OUTPUT_HANDLE, handle.cast());
        }
    }
}

/// Se questo Windows sa togliere la riga attorno alle finestre: l'ombra ne lascia una in
/// alto, e senza saperlo fare è meglio stare senza ombra.
#[cfg(windows)]
fn borderless(window: &Window) -> bool {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR};
    use winit::platform::windows::WindowExtWindows as _;
    use winit::raw_window_handle::RawWindowHandle;
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    const NONE: u32 = 0xffff_fffe;
    // Lo sa fare da Windows 11 in poi.
    // SAFETY: la struttura è tutta zeri e dice quanto è grande.
    let build = unsafe {
        let mut v: OSVERSIONINFOW = std::mem::zeroed();
        v.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
        RtlGetVersion(&mut v);
        v.dwBuildNumber
    };
    if build < 22000 {
        return false;
    }
    // SAFETY: la finestra vive quanto il programma, e il sistema accetta ogni filo.
    let Ok(handle) = (unsafe { window.window_handle_any_thread() }) else { return false };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return false };
    // SAFETY: il valore è un numero di quattro byte, come si dice.
    unsafe {
        DwmSetWindowAttribute(
            h.hwnd.get() as *mut core::ffi::c_void,
            DWMWA_BORDER_COLOR as u32,
            std::ptr::from_ref(&NONE).cast(),
            size_of::<u32>() as u32,
        ) == 0
    }
}

/// Ciò che disegna il sistema segue i colori dell'app: `frame` è il fondo della finestra.
pub fn look(dark: bool, frame: i64) {
    DESK.dark.store(dark, Ordering::Release);
    let Some(w) = DESK.window() else { return };
    w.set_theme(Some(if dark { Theme::Dark } else { Theme::Light }));
    #[cfg(windows)]
    {
        use winit::platform::windows::{Color, WindowExtWindows as _};
        let color = |c: i64| Some(Color::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8));
        w.set_title_background_color(color(frame));
        // Nessuna riga attorno: basta l'ombra.
        w.set_undecorated_shadow(borderless(w));
    }
    #[cfg(not(windows))]
    let _ = frame;
}

pub fn cursor(kind: i64) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    if LAST.swap(kind as u64, Ordering::Relaxed) == kind as u64 {
        return;
    }
    let icon = match kind {
        1 => CursorIcon::Pointer,
        2 => CursorIcon::Text,
        3 => CursorIcon::EwResize,
        4 => CursorIcon::NsResize,
        5 => CursorIcon::NwseResize,
        6 => CursorIcon::NeswResize,
        _ => CursorIcon::Default,
    };
    if let Some(w) = DESK.window() {
        w.set_cursor(icon);
    }
}

pub fn resize_from(edge: i64) {
    let way = match edge {
        1 => ResizeDirection::North,
        2 => ResizeDirection::NorthEast,
        3 => ResizeDirection::East,
        4 => ResizeDirection::SouthEast,
        5 => ResizeDirection::South,
        6 => ResizeDirection::SouthWest,
        7 => ResizeDirection::West,
        _ => ResizeDirection::NorthWest,
    };
    if let Some(w) = DESK.window() {
        let _ = w.drag_resize_window(way);
    }
}

/// Com'era la finestra prima di diventare piccola.
static BEFORE: Mutex<Option<(PhysicalSize<u32>, winit::dpi::PhysicalPosition<i32>, bool)>> = Mutex::new(None);

/// Tra poco si mostra tutto di nuovo: quando cambia di colpo, la finestra può perdere ciò che
/// c'era anche dopo averlo ricevuto.
fn expose_soon() {
    std::thread::spawn(|| {
        for wait in [120, 480] {
            std::thread::sleep(Duration::from_millis(wait));
            DESK.expose();
        }
    });
}

/// Riduce la finestra a una striscia in alto, sopra tutte le altre, mentre un agente usa lo
/// schermo; con `on` falso la rimette com'era. La striscia non compare nelle foto.
pub fn small(on: bool, w: f64, h: f64) {
    let Some(window) = DESK.window() else { return };
    let mut before = hold(&BEFORE);
    if on == before.is_some() {
        return;
    }
    hidden_from_photos(window, on);
    if on {
        let big = window.is_maximized();
        if big {
            window.set_maximized(false);
        }
        let at = window.outer_position().unwrap_or_default();
        *before = Some((window.inner_size(), at, big));
        window.set_min_inner_size(None::<PhysicalSize<u32>>);
        window.set_window_level(WindowLevel::AlwaysOnTop);
        let k = DESK.scale();
        let size = PhysicalSize::new((w * k) as u32, (h * k) as u32);
        let _ = window.request_inner_size(size);
        if let Some(m) = window.current_monitor().or_else(|| window.primary_monitor()) {
            let x = m.position().x + (m.size().width as i32 - size.width as i32) / 2;
            window.set_outer_position(winit::dpi::PhysicalPosition::new(x, m.position().y + (14.0 * k) as i32));
        }
    } else if let Some((size, at, big)) = before.take() {
        window.set_window_level(WindowLevel::Normal);
        // Il minimo prima della misura: su Windows cambiarlo rimette la finestra com'è adesso.
        window.set_min_inner_size(Some(LogicalSize::new(640.0, 420.0)));
        let _ = window.request_inner_size(size);
        window.set_outer_position(at);
        if big {
            window.set_maximized(true);
        }
        // Su Windows è già davanti, e chiedere la tastiera premerebbe Alt nell'altra app.
        #[cfg(not(windows))]
        window.focus_window();
    }
    expose_soon();
}

#[cfg(windows)]
fn hidden_from_photos(window: &Window, on: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };
    use winit::platform::windows::WindowExtWindows as _;
    use winit::raw_window_handle::RawWindowHandle;
    // SAFETY: la finestra vive quanto il programma, e il sistema accetta ogni filo.
    if let Ok(handle) = unsafe { window.window_handle_any_thread() } {
        if let RawWindowHandle::Win32(h) = handle.as_raw() {
            let how = if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
            // SAFETY: cambia solo se la finestra compare nelle foto dello schermo.
            unsafe { SetWindowDisplayAffinity(h.hwnd.get() as *mut core::ffi::c_void, how) };
        }
    }
}

#[cfg(not(windows))]
fn hidden_from_photos(_: &Window, _: bool) {}

pub fn toggle_fullscreen() {
    if let Some(w) = DESK.window() {
        let full = w.fullscreen().is_none();
        w.set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
        expose_soon();
    }
}

/// Durata di un'immagine sullo schermo della finestra.
pub fn frame_time() -> Duration {
    let mhz = DESK
        .window()
        .and_then(|w| w.current_monitor())
        .and_then(|m| m.refresh_rate_millihertz())
        .unwrap_or(60_000)
        .clamp(30_000, 240_000);
    Duration::from_micros(1_000_000_000 / u64::from(mhz))
}
