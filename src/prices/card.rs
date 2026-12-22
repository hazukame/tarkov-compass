// Karta z ceną nad grą. Wygląda jak czarny dymek z nazwą, który gra pokazuje przy kursorze, i styka się z nim krawędzią.
// To osobne małe okno: nie bierze fokusu, przepuszcza kliknięcia i nie dotyka gry.
use crate::game::text::Picture;
use std::{ffi::c_void, ptr::null_mut, slice};
use windows::{Win32::{Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*}, core::w};

/// Gra używa płatnego Bendera, którego nie wolno dołączyć. Chakra Petch jest do niego najbardziej podobna i wolna (SIL OFL).
const FONT: &[u8] = include_bytes!("../../assets/chakra-petch.ttf");
/// Wysokość wielkich liter i cyfr w tej czcionce.
const CAPS: f32 = 0.7;
// Barwy i odstępy zmierzone na dymku z gry.
const EDGE: [u8; 3] = [82, 89, 90];
const QUIET: [u8; 3] = [163, 166, 168];
const LIGHT: [u8; 3] = [230, 231, 227];
const GOLD: [u8; 3] = [222, 184, 92];
const SIDE: f32 = 17.;
const ENDS: f32 = 13.;
const LINE: f32 = 17.;
const GAP: f32 = 9.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Price,
    Light,
    Quiet,
    /// Warto zabrać albo zachować.
    Good,
}
impl Tone {
    fn size(self) -> f32 {
        if self == Tone::Price { 23. } else { 14. }
    }
}
/// Kawałki jednego wiersza, od lewej.
pub type Row = Vec<(String, Tone)>;

/// Bufor obrazu, po którym umie rysować Windows. Wiersze od góry, bajty B, G, R, A.
pub struct Sheet {
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    pub w: usize,
    pub h: usize,
}
impl Sheet {
    pub fn new(w: usize, h: usize) -> Option<Sheet> {
        let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut bits = null_mut();
        unsafe {
            let dc = CreateCompatibleDC(None);
            let Ok(bitmap) = CreateDIBSection(Some(dc), &BITMAPINFO { bmiHeader: header, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            Some(Sheet { dc, bitmap, old: SelectObject(dc, bitmap.into()), bits: bits as _, w, h })
        }
    }
    pub fn px(&mut self) -> &mut [u8] {
        unsafe {
            let _ = GdiFlush();
            slice::from_raw_parts_mut(self.bits, self.w * self.h * 4)
        }
    }
}
impl Drop for Sheet {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Rysuje kartę. `s` to powiększenie interfejsu gry, a `least` to szerokość dymka, z którym ma się stykać, razem z krawędziami.
pub fn paint(rows: &[Row], s: f32, least: usize) -> Option<Picture> {
    let at = |n: f32| (n * s).round() as i32;
    let letters = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let font = |tone: Tone| unsafe { CreateFontW(-at(tone.size()), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_TT_ONLY_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Chakra Petch")) };
    let fonts = [font(Tone::Price), font(Tone::Light)];
    let pick = |dc: HDC, tone: Tone| unsafe { SelectObject(dc, fonts[(tone != Tone::Price) as usize].into()) };
    let picture = (|| {
        let probe = Sheet::new(1, 1)?;
        let usual = pick(probe.dc, Tone::Quiet);
        let wide = |text: &str, tone: Tone| unsafe {
            pick(probe.dc, tone);
            let mut size = SIZE::default();
            let _ = GetTextExtentPoint32W(probe.dc, &letters(text), &mut size);
            size.cx
        };
        // Lewy brzeg każdego kawałka i linia, na której stoją litery wiersza.
        let mut places = Vec::new();
        let (mut end, mut base) = (0, 0);
        for (i, row) in rows.iter().enumerate() {
            let tallest = row.iter().map(|(_, t)| t.size()).fold(0., f32::max);
            base += match i {
                0 => 1 + at(ENDS + tallest * CAPS),
                1 => at(LINE + 3.),
                _ => at(LINE),
            };
            let mut x = 1 + at(SIDE);
            for (text, tone) in row {
                places.push((x, base, text, *tone));
                x += wide(text, *tone);
                end = end.max(x);
                x += at(GAP);
            }
        }
        unsafe { SelectObject(probe.dc, usual) };
        // Karta szersza od dymka o parę punktów wygląda jak pomyłka, więc wtedy bierze jego szerokość i oddaje kawałek marginesu.
        let full = (end + at(SIDE) + 1) as usize;
        let w = if full <= least + at(10.) as usize { least } else { full };
        let h = (base + at(ENDS) + 1) as usize;
        let mut sheet = Sheet::new(w, h)?;
        unsafe {
            SetBkMode(sheet.dc, TRANSPARENT);
            SetTextAlign(sheet.dc, TA_BASELINE | TA_LEFT);
        }
        let usual = pick(sheet.dc, Tone::Quiet);
        for (x, y, text, tone) in places {
            pick(sheet.dc, tone);
            let [r, g, b] = match tone {
                Tone::Quiet => QUIET,
                Tone::Good => GOLD,
                Tone::Price | Tone::Light => LIGHT,
            };
            unsafe {
                SetTextColor(sheet.dc, COLORREF(u32::from_le_bytes([r, g, b, 0])));
                let _ = TextOutW(sheet.dc, x, y, &letters(text));
            }
        }
        unsafe { SelectObject(sheet.dc, usual) };
        let mut px = sheet.px().to_vec();
        for (i, p) in px.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i % w, i / w);
            if x == 0 || y == 0 || x == w - 1 || y == h - 1 {
                p.copy_from_slice(&[EDGE[2], EDGE[1], EDGE[0], 255]);
            }
            p[3] = 255;
        }
        Some(Picture { w, h, px })
    })();
    fonts.into_iter().for_each(|f| unsafe { _ = DeleteObject(f.into()) });
    picture
}

/// Czcionka działa tylko w tym programie, nie instaluje się w systemie.
pub fn load_font() {
    let mut count = 0;
    unsafe { AddFontMemResourceEx(FONT.as_ptr() as *const c_void, FONT.len() as u32, None, &mut count) };
}

pub struct Card {
    hwnd: HWND,
    /// Gdzie teraz jest na ekranie: x, y, szerokość, wysokość. Puste, gdy jej nie widać.
    pub area: Option<[i32; 4]>,
    pub size: [i32; 2],
    /// Testy sprawdzają, czy skaner nie czyta własnej karty.
    #[cfg(feature = "driver")]
    pub picture: Option<Picture>,
}

/// W testach karta stoi poza ekranem.
const ASIDE: i32 = if cfg!(feature = "driver") { 8000 } else { 0 };

impl Card {
    /// Okno należy do wątku, który je utworzył, i to on musi odbierać jego komunikaty.
    pub fn new() -> Option<Card> {
        unsafe extern "system" fn plain(hwnd: HWND, message: u32, a: WPARAM, b: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(hwnd, message, a, b) }
        }
        load_font();
        unsafe {
            let program = GetModuleHandleW(None).ok()?.into();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), hInstance: program, lpszClassName: w!("TarkovCompassPrice"), ..Default::default() });
            let style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let hwnd = CreateWindowExW(style, w!("TarkovCompassPrice"), w!("Tarkov Compass: price"), WS_POPUP, 0, 0, 1, 1, None, None, Some(program), None).ok()?;
            Some(Card { hwnd, area: None, size: [0, 0], #[cfg(feature = "driver")] picture: None })
        }
    }

    pub fn show(&mut self, picture: Picture, [x, y]: [i32; 2]) {
        let Some(mut sheet) = Sheet::new(picture.w, picture.h) else { return };
        sheet.px().copy_from_slice(&picture.px);
        self.size = [picture.w as i32, picture.h as i32];
        let (to, size) = (POINT { x: x - ASIDE, y }, SIZE { cx: self.size[0], cy: self.size[1] });
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        unsafe {
            let _ = UpdateLayeredWindow(self.hwnd, None, Some(&to), Some(&size), Some(sheet.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
        }
        #[cfg(feature = "driver")]
        (self.picture = Some(picture));
        self.place([x, y]);
    }
    /// Przesuwa kartę bez rysowania jej od nowa. Ukrytą pokazuje.
    pub fn place(&mut self, [x, y]: [i32; 2]) {
        let area = Some([x, y, self.size[0], self.size[1]]);
        if self.area != area {
            let _ = unsafe { SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x - ASIDE, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
            self.area = area;
            #[cfg(feature = "driver")]
            self.note();
        }
    }
    pub fn hide(&mut self) {
        if self.area.take().is_some() {
            let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            #[cfg(feature = "driver")]
            self.note();
        }
    }
    /// Zapisuje dla testów, kiedy i gdzie karta się pojawiła oraz jak wygląda.
    #[cfg(feature = "driver")]
    fn note(&self) {
        use std::io::Write;
        let Ok(scene) = std::env::var("TC_SCREEN") else { return };
        let mut shown = RECT::default();
        let seen = unsafe { _ = GetWindowRect(self.hwnd, &mut shown); IsWindowVisible(self.hwnd).as_bool() };
        let line = format!("{} {:?} okno {:?} widać {seen}\n", crate::game::files::now(), self.area, [shown.left, shown.top, shown.right - shown.left, shown.bottom - shown.top]);
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(format!("{scene}.log")).and_then(|mut f| f.write_all(line.as_bytes()));
        if let (Some(p), Some(_)) = (&self.picture, self.area) {
            let px: Vec<u8> = p.px.chunks_exact(4).flat_map(|c| [c[2], c[1], c[0], 255]).collect();
            let _ = image::save_buffer(format!("{scene}.png"), &px, p.w as u32, p.h as u32, image::ColorType::Rgba8);
        }
    }
    /// Windows uznałby okno, które nie odbiera komunikatów, za zawieszone.
    pub fn pump(&self) {
        let mut message = MSG::default();
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn karta_ma_kolory_i_wymiary_dymka_z_gry() {
        load_font();
        let rows = [vec![("31,589 ₽".into(), Tone::Price), ("Flea market".into(), Tone::Quiet)], vec![("Take it".into(), Tone::Light)]];
        let small = paint(&rows, 1., 0).unwrap();
        assert_eq!(small.px[..4], [90, 89, 82, 255], "krawędź");
        assert_eq!(small.px[(small.w + 1) * 4..][..4], [0, 0, 0, 255], "środek");
        // Tekst zaczyna się 17 punktów od krawędzi, tak jak w grze, i tak samo daleko od niej się kończy.
        let ink = |x: usize| (1..small.h - 1).any(|y| small.light(x, y) > 60);
        let (from, to) = ((1..small.w - 1).find(|&x| ink(x)).unwrap(), (1..small.w - 1).rfind(|&x| ink(x)).unwrap());
        assert!((17..=20).contains(&from) && (16..=20).contains(&(small.w - to)), "{from} {to} {}", small.w);
        assert_eq!([400, small.w - 3, small.w - 30].map(|least| paint(&rows, 1., least).unwrap().w), [400, small.w - 3, small.w]);
        let big = paint(&rows, 2., 0).unwrap();
        assert!(big.w.abs_diff(small.w * 2) < 8 && big.h.abs_diff(small.h * 2) < 4, "{}x{} i {}x{}", small.w, small.h, big.w, big.h);
    }
}
