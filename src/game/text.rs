// Tekst z obrazu. Rozpoznaje go sam Windows, nic nie wychodzi poza ten komputer.
use std::path::Path;
use windows::{Globalization::Language, Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode, SoftwareBitmap}, Media::Ocr::OcrEngine, Storage::{FileAccessMode, Streams::{DataWriter, FileRandomAccessStream}}, core::{HSTRING, Result}};

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub text: String,
}

/// Kawałek obrazu w pamięci: B, G, R, A, wiersz po wierszu.
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Picture {
    /// Jasność punktu, czyli najjaśniejsza z trzech barw.
    pub fn light(&self, x: usize, y: usize) -> u8 {
        let i = (y * self.w + x) * 4;
        self.px[i].max(self.px[i + 1]).max(self.px[i + 2])
    }

    /// Wycinek zamieniony na ciemny tekst na białym tle, powiększony i powtórzony w dół.
    /// Windows czyta tak małe litery dużo lepiej, a pojedyncze krótkie słowo bez powtórzenia często pomija.
    pub fn page(&self, [x, y, w, h]: [usize; 4], times: usize, copies: usize) -> Picture {
        // Biały margines, bo litery przy samym brzegu bywają gubione.
        let edge = 8 * times;
        let (tw, th) = (w * times + 2 * edge, h * times + 2 * edge);
        let mut lights: Vec<u8> = (y..y + h).flat_map(|py| (x..x + w).map(move |px| (px, py))).map(|(px, py)| self.light(px, py)).collect();
        // Tła jest więcej niż liter, więc po nim widać, czy tekst jest jasny, czy ciemny.
        let (low, high) = lights.iter().fold((255, 0), |(a, b), &l| (l.min(a), l.max(b)));
        let span = (high - low).max(1) as u32;
        let dark = lights.iter().filter(|&&l| (l - low) as u32 * 2 < span).count() * 2 > lights.len();
        for l in &mut lights {
            let even = ((*l - low) as u32 * 255 / span) as u8;
            *l = if dark { 255 - even } else { even };
        }
        let light = |px: usize, py: usize| lights[py.min(h - 1) * w + px.min(w - 1)] as f32;
        let mut px = vec![255; tw * th * 4];
        for ty in 0..h * times {
            let sy = ((ty as f32 + 0.5) / times as f32 - 0.5).max(0.);
            for tx in 0..w * times {
                let sx = ((tx as f32 + 0.5) / times as f32 - 0.5).max(0.);
                let (x0, y0, fx, fy) = (sx as usize, sy as usize, sx.fract(), sy.fract());
                let top = light(x0, y0) * (1. - fx) + light(x0 + 1, y0) * fx;
                let low = light(x0, y0 + 1) * (1. - fx) + light(x0 + 1, y0 + 1) * fx;
                let i = ((ty + edge) * tw + tx + edge) * 4;
                px[i..i + 3].fill((top * (1. - fy) + low * fy) as u8);
            }
        }
        Picture { w: tw, h: th * copies, px: px.repeat(copies) }
    }
}

pub struct Reader(OcrEngine);

impl Reader {
    /// `None`, gdy w systemie nie ma żadnego języka do rozpoznawania tekstu.
    pub fn new() -> Result<Option<Self>> {
        let languages: Vec<Language> = OcrEngine::AvailableRecognizerLanguages()?.into_iter().collect();
        let english = |l: &&Language| l.LanguageTag().is_ok_and(|t| t.to_string().starts_with("en"));
        let Some(language) = languages.iter().find(english).or(languages.first()) else { return Ok(None) };
        Ok(Some(Reader(OcrEngine::TryCreateFromLanguage(language)?)))
    }

    fn words(&self, picture: &SoftwareBitmap) -> Result<Vec<Word>> {
        let mut words = Vec::new();
        for line in self.0.RecognizeAsync(picture)?.join()?.Lines()? {
            for word in line.Words()? {
                let r = word.BoundingRect()?;
                words.push(Word { x: r.X, y: r.Y, w: r.Width, h: r.Height, text: word.Text()?.to_string() });
            }
        }
        Ok(words)
    }

    pub fn picture(&self, p: &Picture) -> Result<Vec<Word>> {
        let bytes = DataWriter::new()?;
        bytes.WriteBytes(&p.px)?;
        self.words(&SoftwareBitmap::CreateCopyFromBuffer(&bytes.DetachBuffer()?, BitmapPixelFormat::Bgra8, p.w as i32, p.h as i32)?)
    }

    /// Cały plik. Mały obraz jest powiększany do wysokości 2160 punktów, najwyżej dwa razy.
    pub fn file(&self, file: &Path) -> Result<Vec<Word>> {
        let stream = FileRandomAccessStream::OpenAsync(&HSTRING::from(file), FileAccessMode::Read)?.join()?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let (w, h) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
        let scale = (2160. / h as f32).clamp(1., 2.);
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth((w as f32 * scale) as u32)?;
        transform.SetScaledHeight((h as f32 * scale) as u32)?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Cubic)?;
        self.words(&decoder.GetSoftwareBitmapTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &transform, ExifOrientationMode::IgnoreExifOrientation, ColorManagementMode::DoNotColorManage)?.join()?)
    }
}

/// Windows dzieli jeden wiersz na przypadkowe kawałki, dlatego składamy je sami po położeniu słów.
/// Duży odstęp zaczyna nową kolumnę.
pub fn join_rows(mut words: Vec<Word>) -> Vec<String> {
    struct Row {
        middle: f32,
        h: f32,
        words: Vec<Word>,
    }
    let mut rows: Vec<Row> = Vec::new();
    // Najwyższe słowa ustalają wiersz, a niskie znaki (np. myślnik) dołączają do niego.
    words.sort_by(|a, b| b.h.total_cmp(&a.h));
    for word in words {
        let middle = word.y + word.h / 2.;
        match rows.iter_mut().find(|r| (r.middle - middle).abs() < r.h * 0.45) {
            Some(row) => row.words.push(word),
            None => rows.push(Row { middle, h: word.h, words: vec![word] }),
        }
    }
    rows.sort_by(|a, b| a.middle.total_cmp(&b.middle));
    let mut out: Vec<String> = Vec::new();
    for mut row in rows {
        row.words.sort_by(|a, b| a.x.total_cmp(&b.x));
        let mut end: Option<f32> = None;
        for word in row.words {
            match out.last_mut() {
                Some(line) if end.is_some_and(|end| word.x - end <= row.h * 1.6) => *line += &format!(" {}", word.text),
                _ => out.push(word.text),
            }
            end = Some(end.unwrap_or(0.).max(word.x + word.w));
        }
    }
    out
}

/// Czcionka gry (Bender) ma litery, które Windows myli stale w ten sam sposób: 0 to dla niego Ø, D to O, U to IJ, a małe g to e albo 9.
/// Dlatego takie znaki sprowadzamy do jednego po obu stronach porównania. Kropki giną najczęściej, więc wypadają.
/// Reszta poza literami i cyframi zamienia się w spację.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 4);
    for c in text.chars() {
        let same = match c {
            '.' | '\'' | '’' => continue,
            'U' | 'Ú' | 'Ü' => {
                out.push('l');
                'l'
            }
            '1' | 'i' | 'I' | 'L' | 'J' | '|' | '!' | 'í' | 'ì' | 'î' | 'ï' => 'l',
            '0' | 'D' | 'Q' | 'Ø' | 'ø' | 'ó' | 'ò' | 'ô' | 'ö' => 'o',
            'g' | '9' | 'é' | 'è' | 'ê' | 'ë' => 'e',
            '4' => 'a',
            '5' => 's',
            '8' => 'b',
            '2' => 'z',
            'á' | 'à' | 'â' | 'ä' | 'å' => 'a',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase(),
            _ if out.ends_with(' ') || out.is_empty() => continue,
            _ => ' ',
        };
        out.push(same);
    }
    out.truncate(out.trim_end().len());
    out
}

/// Najmniejsza liczba różnic między nazwą a dowolnym fragmentem wiersza.
pub fn differences(line: &[u8], name: &[u8]) -> usize {
    let (mut prev, mut cur) = (vec![0; line.len() + 1], vec![0; line.len() + 1]);
    for (i, n) in name.iter().enumerate() {
        cur[0] = i + 1;
        for (j, l) in line.iter().enumerate() {
            cur[j + 1] = (prev[j] + (n != l) as usize).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev.into_iter().min().unwrap_or(0)
}

/// Jak bardzo odczytany tekst różni się od całej nazwy, w ćwiartkach błędu. Windows gubi czasem całe słowo, zwykle kaliber,
/// więc dłuższa dziura w tekście kosztuje niewiele więcej niż jeden zły znak. Powyżej `limit` nie liczy dokładnie.
pub fn mismatch(text: &[u8], name: &[u8], limit: usize) -> usize {
    const FAR: usize = usize::MAX / 2;
    if text.len() > name.len() + limit / 4 {
        return FAR;
    }
    // cost[j]: nazwa do tego znaku zgadza się z j znakami tekstu; hole[j]: to samo, ale kończy się dziurą w tekście.
    let mut cost: Vec<usize> = (0..=text.len()).map(|j| j * 4).collect();
    let mut hole = vec![FAR; text.len() + 1];
    for &n in name {
        let mut corner = cost[0];
        hole[0] = (cost[0] + 4).min(hole[0] + 1);
        cost[0] = hole[0];
        let mut least = cost[0];
        for (j, &t) in text.iter().enumerate() {
            hole[j + 1] = (cost[j + 1] + 4).min(hole[j + 1] + 1);
            let next = (corner + if n == t { 0 } else { 4 }).min(hole[j + 1]).min(cost[j] + 4);
            corner = std::mem::replace(&mut cost[j + 1], next);
            least = least.min(next);
        }
        if least > limit {
            return FAR;
        }
    }
    cost[text.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slowa_skladaja_sie_w_wiersze() {
        let word = |text: &str, x: f32, y: f32, w: f32, h: f32| Word { x, y, w, h, text: text.into() };
        let words = vec![word("Swag", 145., 102., 40., 20.), word("Skier", 400., 100., 40., 20.), word("Golden", 100., 100., 40., 20.), word("Debut", 100., 140., 40., 20.), word("-", 188., 110., 8., 3.)];
        assert_eq!(join_rows(words), ["Golden Swag -", "Skier", "Debut"]);
    }

    #[test]
    fn zgubiony_kaliber_nie_myli_nazw() {
        let far = |text: &str, name: &str| mismatch(fold(text).as_bytes(), fold(name).as_bytes(), 40);
        assert_eq!(far("Colt M16A2 5.56x45 assault rifle", "Colt M16A2 5.56x45 assault rifle"), 0);
        assert!(far("B&T MPS-N submachine eun", "B&T MP9-N 9x19 submachine gun") < far("B&T MPS-N submachine eun", "B&T MP9 9x19 submachine gun"));
        assert!(far("Found in raid item", "Bolts") > 40);
    }
}
