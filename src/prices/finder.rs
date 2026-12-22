// Znajduje na obrazie z gry miejsca, w których stoi nazwa przedmiotu.
use crate::game::text::Picture;

/// Ramka z nazwą przy kursorze to czarne pole z cienką szarą krawędzią. Zwraca jej wnętrze: x, y, szerokość, wysokość.
/// `s` to powiększenie interfejsu gry: 1 przy 1920 na 1080.
pub fn boxes(p: &Picture, s: f32) -> Vec<[usize; 4]> {
    let black = |x: usize, y: usize| p.light(x, y) <= 16;
    let edge = |x: usize, y: usize| (40..150).contains(&p.light(x, y));
    let (narrow, wide, calm) = ((36. * s) as usize, (330. * s) as usize, (5. * s) as usize);
    // Pasy samej czerni tej samej szerokości w kolejnych wierszach: początek, koniec, od którego wiersza.
    let mut open: Vec<[usize; 3]> = Vec::new();
    let mut out: Vec<[usize; 4]> = Vec::new();
    for y in 0..p.h {
        let mut runs = Vec::new();
        let mut x = 0;
        while x < p.w {
            let from = x;
            while x < p.w && black(x, y) {
                x += 1;
            }
            if from > 0 && x < p.w && (narrow..wide).contains(&(x - from)) && edge(from - 1, y) && edge(x, y) {
                runs.push([from, x, open.iter().find(|o| o[0] == from && o[1] == x).map_or(y, |o| o[2])]);
            }
            x += 1;
        }
        for &[from, to, top] in &runs {
            if y - top != calm || top == 0 || out.iter().any(|b| b[0] == from && b[1] == top) {
                continue;
            }
            let line = |y: usize| (from..to).filter(|&x| edge(x, y)).count() * 10 >= (to - from) * 9;
            if !line(top - 1) {
                continue;
            }
            // Lewy i prawy margines są puste aż do dolnej krawędzi.
            let bottom = (y..p.h).find(|&y| !black(from + 2, y) || !black(to - 3, y)).unwrap_or(p.h);
            // Jeden wiersz tekstu to 37 punktów wysokości, każdy następny dodaje 16. Kratki ekwipunku mają 63, więc odpadają.
            let extra = (bottom - top) as f32 / s - 37.;
            if bottom < p.h && line(bottom) && extra > -3. && extra < 70. && (extra + 4.) % 16. < 8. {
                out.push([from, top, to - from, bottom - top]);
            }
        }
        open = runs;
    }
    out.retain(|&[x, y, w, h]| (y..y + h).any(|y| (x..x + w).any(|x| p.light(x, y) > 110)));
    out
}

/// Gdy patrzysz na rzecz leżącą na ziemi, gra rysuje na środku dłoń, nad nią szare pole z czynnością,
/// a pod nią czarne pole z krótką nazwą. Zwraca pole z nazwą. `middle` to środek gry na obrazie.
pub fn label(p: &Picture, middle: [usize; 2], s: f32) -> Option<[usize; 4]> {
    let [cx, cy] = middle;
    let at = |y: f32| (cy as f32 + y * s).round() as usize;
    // Czy środkowy kawałek wiersza ma jasność z podanego przedziału.
    let row = |y: usize, from: u8, to: u8| {
        let half = (8. * s) as usize;
        (cx - half..=cx + half).filter(|&x| (from..=to).contains(&p.light(x, y))).count() * 10 >= half * 18
    };
    if (cy as f32) < 42. * s || (cx as f32) < 30. * s || cy as f32 + 46. * s > p.h as f32 {
        return None;
    }
    let hand = [(-1., 0.), (0., 3.), (2., 1.)].iter().all(|&(x, y)| p.light((cx as f32 + x * s) as usize, at(y)) > 185);
    let action = row(at(-39.), 0, 24) && row(at(-36.9), 100, 165) && row(at(-25.6), 100, 165) && row(at(-23.6), 0, 24);
    // Przy ciałach i skrzynkach stoi tam „SEARCH”, szersze niż „TAKE”. One nie mają ceny, a „Safe” to także nazwa klucza.
    let action = action && {
        let reach = |step: isize| (1..).take_while(|n| (90..=175).contains(&p.light(cx.wrapping_add_signed(step * n).min(p.w - 1), at(-36.9))) && cx.wrapping_add_signed(step * n) < p.w).count();
        ((reach(-1) + reach(1)) as f32) < 45. * s
    };
    let (top, bottom) = (at(31.), at(43.));
    if !hand || !action || !row(top, 0, 32) || !row(bottom - 1, 0, 32) {
        return None;
    }
    // Pole kończy się tam, gdzie kończy się czerń albo gdzie po ostatniej literze jest już sam odstęp.
    let gap = (9. * s) as usize;
    let black = |x: usize| p.light(x, top) <= 40 || p.light(x, bottom - 1) <= 40;
    let ink = |x: usize| (top..bottom).any(|y| p.light(x, y) > 110);
    let reach = |step: isize| {
        let (mut x, mut last) = (cx, cx);
        while x > 0 && x + 1 < p.w && x.abs_diff(last) <= gap && black(x) {
            if ink(x) {
                last = x;
            }
            x = x.wrapping_add_signed(step);
        }
        last
    };
    let (from, to) = (reach(-1).saturating_sub(3), (reach(1) + 4).min(p.w));
    (to - from > (6. * s) as usize).then_some([from, top, to - from, bottom - top])
}

/// Pasek handlarzy: dziewięć kart zawsze w tej samej kolejności i w tych samych miejscach, a po prawej poziom gracza.
/// `left` to lewy brzeg interfejsu, bo na szerokich ekranach stoi on na środku. Zwraca lojalność kolejnych handlarzy:
/// 0 to zamknięty, 4 to korona, czyli najwyższy poziom. `None`, gdy to nie ten ekran.
pub fn loyalty(p: &Picture, left: f32, s: f32) -> Option<[u8; 9]> {
    let light = |x: f32, y: f32| {
        let (x, y) = ((left + x * s) as usize, (y * s) as usize);
        if x < p.w && y < p.h { p.light(x, y) as f32 } else { 0. }
    };
    let plate = |i: usize| {
        let x = 125. * i as f32;
        let corners = [light(x + 17., 62.), light(x + 32.5, 62.), light(x + 17., 77.)];
        let (low, high) = corners.iter().fold((f32::MAX, 0f32), |(a, b), &c| (a.min(c), b.max(c)));
        (low > 80. && low > high * 0.7).then_some((low + high) / 2.)
    };
    let mut out = [0; 9];
    for (i, out) in out.iter_mut().enumerate() {
        let (x, plate) = (125. * i as f32, plate(i)?);
        // Na tej wysokości I, II i III to osobne kreski, a korona to jedna szeroka plama.
        let (mut strokes, mut widest) = (0, 0.);
        for y in [71., 72., 72.7] {
            let (mut found, mut run) = (0, 0.);
            for step in 0..60 {
                if light(x + 18. + step as f32 * 0.25, y) < plate * 0.62 {
                    found += (run == 0.) as u8;
                    run += 0.25;
                    widest = f32::max(widest, run);
                } else {
                    run = 0.;
                }
            }
            strokes = strokes.max(found);
        }
        let level = if widest >= 7. { 4 } else { strokes };
        if !(1..=4).contains(&level) {
            return None;
        }
        // Portret zamkniętego handlarza jest przyciemniony. Fence jest otwarty od początku, a jego portret i tak jest czarny.
        let mut face: Vec<f32> = (0..55).flat_map(|dy| (0..95).map(move |dx| (dx, dy))).map(|(dx, dy)| light(x + 20. + dx as f32, 85. + dy as f32)).collect();
        face.sort_by(f32::total_cmp);
        *out = if i != 2 && face[face.len() * 49 / 50] < plate * 0.68 { 0 } else { level };
    }
    // Dziesiąta karta oznaczałaby, że gra zmieniła układ.
    (plate(9).unwrap_or(0.) < plate(8)? * 0.7).then_some(out)
}

/// Gdzie stoi ten pasek.
pub fn strip(left: f32, s: f32) -> [usize; 4] {
    [left as usize, (56. * s) as usize, (1250. * s) as usize, (85. * s) as usize]
}

/// Gdzie na ekranie handlarzy stoi poziom gracza: raz jako „LVL 27”, raz na tabliczce.
pub fn levels(left: f32, s: f32) -> [[usize; 4]; 2] {
    [[1481., 152., 52., 20.], [1739., 56., 33., 25.]].map(|[x, y, w, h]| [(left + x * s) as usize, (y * s) as usize, (w * s) as usize, (h * s) as usize])
}

/// Poziom z odczytanego napisu. Cyfry bywają odczytane jako podobne litery.
pub fn number(text: &str) -> Option<u8> {
    let text = text.trim_matches(|c: char| !c.is_alphanumeric());
    let digits = text.rsplit("VL").next()?.trim_start_matches(['L', ' ']);
    let same = |c: char| match c {
        'Ø' | 'ø' | 'O' | 'o' | 'D' | 'Q' => '0',
        'I' | 'l' | 'i' => '1',
        'Z' | 'z' => '2',
        'A' => '4',
        'S' | 's' => '5',
        'G' => '6',
        'B' => '8',
        'g' => '9',
        c => c,
    };
    digits.chars().map(same).collect::<String>().parse().ok().filter(|n| (1..80).contains(n))
}

#[cfg(test)]
mod tests {
    #[test]
    fn poziom_z_napisu() {
        assert_eq!(["LVL 27", "LVL ZØ", ".58.", "LVL S", "BODY", ""].map(super::number), [Some(27), Some(20), Some(58), Some(5), None, None]);
    }
}
