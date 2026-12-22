// Odczyt listy questów ze zrzutu ekranu gry. Tekst rozpoznaje sam Windows, nic nie wychodzi poza ten komputer.
// Działa tylko wtedy, gdy klikniesz „Read the list from a screenshot”. Każdy wynik i tak zatwierdzasz. Gra musi być po angielsku.
use crate::{data::pack::Pack, game::text::{Reader, differences, fold, join_rows}};
use std::{collections::HashSet, fs, path::Path, thread::sleep, time::Duration};

/// Trwające dodawanie questów ze zrzutów.
#[derive(Clone, Default)]
pub struct Scan {
    pub busy: bool,
    pub shots: usize,
    pub found: Vec<Guess>,
    pub error: Option<&'static str>,
}

/// Numery questów z paczki, które pasują do jednego wiersza. Pewny jest tylko pojedynczy.
#[derive(Clone, Debug, PartialEq)]
pub struct Guess {
    pub ids: Vec<usize>,
    pub sure: bool,
}

/// Szuka nazw questów w odczytanych wierszach. Odczyt bywa niedokładny, więc dopuszcza drobne różnice.
/// Quest „Reserve” nazywa się tak samo jak mapa (`places`), więc sam nie jest pewny.
fn find_quests(lines: &[String], quests: &[&str], places: &[&str]) -> Vec<Guess> {
    let allowed = |length: usize| match length {
        0..7 => 0,
        7..12 => 1,
        12..20 => 2,
        _ => 3,
    };
    let places: HashSet<String> = places.iter().map(|p| fold(p)).collect();
    let folded: Vec<String> = quests.iter().map(|q| fold(q)).collect();
    let mut names: Vec<(usize, &str, f32)> = Vec::new();
    for (i, name) in folded.iter().enumerate() {
        names.push((i, name, 0.));
        // Sam początek bez „Part 2” też coś mówi: pokażemy wszystkie części do wyboru.
        names.extend(name.rsplit_once(" part ").filter(|(_, part)| !part.contains(' ')).map(|(base, _)| (i, base, 0.6)));
    }
    let mut found: Vec<Guess> = Vec::new();
    for raw in lines {
        let line = format!(" {} ", fold(raw));
        let length = line.len() - 2;
        if length < 4 {
            continue;
        }
        let (mut best, mut ids) = (f32::INFINITY, Vec::new());
        for &(i, name, extra) in &names {
            let limit = allowed(name.len());
            // Nazwa musi wypełniać większość wiersza. Dzięki temu nie łapiemy słów z opisu zadania.
            if name.len() > length + limit || (name.len() as f32) < length as f32 * 0.6 {
                continue;
            }
            let whole = format!(" {name} ");
            let d = if limit == 0 { !line.contains(&whole) as usize } else { differences(line.as_bytes(), whole.as_bytes()) };
            if d > limit {
                continue;
            }
            // Reszta wiersza też kosztuje: przy „Fuel Shortage” quest „Shortage” ma przegrać.
            let score = d as f32 + extra + 0.3 * length.saturating_sub(name.len()) as f32;
            if score < best - 0.05 {
                (best, ids) = (score, vec![i]);
            } else if score < best + 0.05 {
                ids.push(i);
            }
        }
        ids.sort();
        ids.dedup();
        if (1..=8).contains(&ids.len()) && !found.iter().any(|f| f.ids == ids) {
            let sure = ids.len() == 1 && !places.contains(&folded[ids[0]]);
            found.push(Guess { ids, sure });
        }
    }
    // Gdy inny wiersz rozstrzygnął, która to część, niepewny zestaw jest zbędny.
    let sure: HashSet<usize> = found.iter().filter(|f| f.sure).map(|f| f.ids[0]).collect();
    found.retain(|f| f.sure || !f.ids.iter().any(|id| sure.contains(id)));
    found
}

/// Questy widoczne na zrzucie. Frakcja gracza (`side`) rozstrzyga między wersjami questa o tej samej nazwie.
pub fn read(file: &Path, pack: &Pack, side: Option<&str>) -> Result<Vec<Guess>, &'static str> {
    // Gra zapisuje plik przez chwilę. Czekamy, aż przestanie rosnąć.
    let mut last = 0;
    for _ in 0..40 {
        let size = fs::metadata(file).map_or(0, |m| m.len());
        if size > 0 && size == last {
            break;
        }
        last = size;
        sleep(Duration::from_millis(150));
    }
    let words = Reader::new().and_then(|r| r.map(|r| r.file(file)).transpose()).map_err(|_| "Couldn't read this screenshot. Take it again.")?;
    let lines = join_rows(words.ok_or("Windows has no text recognition installed on this computer. Add your quests by hand.")?);
    let quests: Vec<&str> = pack.quests.iter().map(|q| if q.is_foreign(side) { "" } else { &q.name }).collect();
    let places: Vec<&str> = pack.maps.iter().map(|m| m.name.as_str()).collect();
    Ok(find_quests(&lines, &quests, &places))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: &[&str] = &["Debut", "Gunsmith - Part 1", "Gunsmith - Part 10", "Gunsmith - Part 2", "Golden Swag", "Reserve", "Fuel Crisis", "Shortage", "Fuel Shortage"];
    fn found(lines: &[&str]) -> Vec<Guess> {
        find_quests(&lines.iter().map(|l| l.to_string()).collect::<Vec<_>>(), NAMES, &["Reserve", "Customs"])
    }
    fn sure(lines: &[&str]) -> Vec<&'static str> {
        found(lines).into_iter().filter(|f| f.sure).map(|f| NAMES[f.ids[0]]).collect()
    }

    #[test]
    fn nazwy_dokladne_i_z_literowkami() {
        assert_eq!(sure(&["Debut", "Golden Swag", "Fuel Crisis"]), ["Debut", "Golden Swag", "Fuel Crisis"]);
        assert_eq!(sure(&["G0lden 5wag", "Fue1 Crlsis"]), ["Golden Swag", "Fuel Crisis"]);
        assert_eq!(sure(&["Gunsmith - Part 10"]), ["Gunsmith - Part 10"]);
        assert_eq!(sure(&["Gunsmith - Part 1"]), ["Gunsmith - Part 1"]);
        assert_eq!(sure(&["Fuel Shortage"]), ["Fuel Shortage"], "a nie sam „Shortage”");
        assert_eq!(sure(&["Shortage"]), ["Shortage"]);
    }

    #[test]
    fn niepewne_sa_do_wyboru_a_zwykly_tekst_odpada() {
        assert_eq!(found(&["Reserve"]), [Guess { ids: vec![5], sure: false }]);
        assert_eq!(found(&["Gunsmith"]), [Guess { ids: vec![1, 2, 3], sure: false }]);
        assert_eq!(found(&["Gunsmith", "Gunsmith - Part 2"]), [Guess { ids: vec![3], sure: true }]);
        assert_eq!(find_quests(&["Drip-Out - Part 1".into()], &["", "Drip-Out - Part 1"], &[]), [Guess { ids: vec![1], sure: true }], "pusta nazwa to quest drugiej frakcji");
        assert_eq!(found(&["TASKS", "Prapor", "Find the golden lighter with swag in the dorms and bring it back to Skier", "42 000", ""]), []);
    }
}
