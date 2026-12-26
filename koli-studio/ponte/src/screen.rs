//! L'immagine finita passa dalla memoria alla finestra, solo nelle parti cambiate.

use std::sync::Arc;

use winit::window::Window;

use crate::paint::Area;

#[cfg(windows)]
#[derive(Default)]
pub struct Screen;

#[cfg(windows)]
impl Screen {
    /// Copia `areas` di `frame`, larga e alta `size`.
    ///
    /// Non dichiara mai ridisegnata la finestra: se il sistema ne ha perso una parte lo
    /// dice con `WM_PAINT`, e un'immagine mandata nel frattempo non deve farlo tacere.
    pub fn put(
        &mut self,
        window: &Arc<Window>,
        frame: &[u32],
        size: (i32, i32),
        areas: &[Area],
    ) -> Result<(), String> {
        use windows_sys::Win32::Graphics::Gdi::{
            GdiFlush, GetDC, ReleaseDC, SetDIBitsToDevice, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
            DIB_RGB_COLORS,
        };
        use winit::platform::windows::WindowExtWindows as _;
        use winit::raw_window_handle::RawWindowHandle;

        // SAFETY: serve solo a copiare l'immagine, che Windows permette da ogni filo; la
        // finestra vive quanto il programma.
        let handle = unsafe { window.window_handle_any_thread() }.map_err(|e| e.to_string())?;
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return Err("not a Windows window".into());
        };
        let hwnd = handle.hwnd.get() as *mut core::ffi::c_void;
        // SAFETY: ogni pezzo sta dentro `frame`, controllato con la fetta qui sotto.
        unsafe {
            let dc = GetDC(hwnd);
            if dc.is_null() {
                return Err(format!(
                    "cannot draw in the window: {}",
                    std::io::Error::last_os_error()
                ));
            }
            for a in areas {
                let (w, h) = (a.x1 - a.x0, a.y1 - a.y0);
                let rows = &frame[(a.y0 * size.0) as usize..(a.y1 * size.0) as usize];
                let mut info: BITMAPINFO = core::mem::zeroed();
                info.bmiHeader = BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size.0,
                    // Negativa: la prima riga è quella in alto.
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..core::mem::zeroed()
                };
                let (cw, ch) = (w as u32, h as u32);
                let bits = rows.as_ptr().cast();
                SetDIBitsToDevice(
                    dc, a.x0, a.y0, cw, ch, a.x0, 0, 0, ch, bits, &info, DIB_RGB_COLORS,
                );
            }
            // Adesso, non insieme alla prossima immagine.
            GdiFlush();
            ReleaseDC(hwnd, dc);
        }
        Ok(())
    }
}

#[cfg(not(windows))]
#[derive(Default)]
pub struct Screen(Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>);

#[cfg(not(windows))]
impl Screen {
    /// Copia `areas` di `frame`, larga e alta `size`.
    pub fn put(
        &mut self,
        window: &Arc<Window>,
        frame: &[u32],
        size: (i32, i32),
        areas: &[Area],
    ) -> Result<(), String> {
        use std::num::NonZeroU32;

        let fail = |e: softbuffer::SoftBufferError| format!("cannot draw in the window: {e}");
        if self.0.is_none() {
            let context = softbuffer::Context::new(window.clone()).map_err(fail)?;
            self.0 = Some(softbuffer::Surface::new(&context, window.clone()).map_err(fail)?);
        }
        let surface = self.0.as_mut().ok_or("no surface")?;
        let side = |v: i32| NonZeroU32::new(v.max(1) as u32).unwrap_or(NonZeroU32::MIN);
        surface.resize(side(size.0), side(size.1)).map_err(fail)?;
        let mut buffer = surface.buffer_mut().map_err(fail)?;
        if buffer.age() != 1 || buffer.len() != frame.len() {
            let n = buffer.len().min(frame.len());
            buffer[..n].copy_from_slice(&frame[..n]);
            buffer.present().map_err(fail)?;
        } else {
            let mut damage = Vec::with_capacity(areas.len());
            for a in areas {
                for y in a.y0..a.y1 {
                    let row = (y * size.0 + a.x0) as usize..(y * size.0 + a.x1) as usize;
                    buffer[row.clone()].copy_from_slice(&frame[row]);
                }
                damage.push(softbuffer::Rect {
                    x: a.x0 as u32,
                    y: a.y0 as u32,
                    width: side(a.x1 - a.x0),
                    height: side(a.y1 - a.y0),
                });
            }
            buffer.present_with_damage(&damage).map_err(fail)?;
        }
        // Chiedere il prossimo foglio spedisce questo: adesso, non insieme alla prossima immagine.
        surface.buffer_mut().map_err(fail)?;
        Ok(())
    }
}
