// Ile dostaniesz za przedmiot i od kogo. Skąd te zasady: docs/prices.md.
use crate::{app::{sight::plain, tracker::Mode}, data::raw, game::{files::Ms, text::{fold, mismatch}}};
use serde::{Deserialize, Serialize};
use std::{array::from_fn, collections::{HashMap, HashSet}};

/// Rośnie, gdy zmienia się to, co zapisujemy na dysku.
pub const VERSION: u32 = 1;

/// Handlarze, którzy coś kupują, w tej samej kolejności co na pasku w grze.
pub const BUYERS: [(&str, &str); 9] = [
    ("54cb50c76803fa8b248b4571", "Prapor"), ("54cb57776803fa99248b456e", "Therapist"), ("579dc571d53a0658a154fbec", "Fence"),
    ("58330581ace78e27b8b10cee", "Skier"), ("5935c25fb3acc3127c3d8cd9", "Peacekeeper"), ("5a7c2eca46aef81a7ca2145d", "Mechanic"),
    ("5ac3b934156ae10c4430e83c", "Ragman"), ("5c0647fdd443bc2504c2d371", "Jaeger"), ("6617beeaa9cfa777ca915b7c", "Ref"),
];
/// Therapist, Fence i Ragman handlują z każdym od początku.
const OPEN: [u8; 9] = [0, 1, 1, 0, 0, 0, 1, 0, 0];
/// Ruble, dolary i euro.
const MONEY: [&str; 3] = ["5449016a4bdc2d6f028b456f", "5696686a4bdc2da3298b456a", "569668774bdc2da2298b4568"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Good {
    pub id: String,
    pub name: String,
    pub short: String,
    /// Cena podstawowa. Od niej gra liczy prowizję pchlego targu.
    base: u32,
    /// Ile kratek zajmuje i ile sztuk mieści się w jednym stosie.
    pub slots: u16,
    pub stack: u16,
    /// Ile daje każdy handlarz na pierwszym poziomie lojalności. 0 znaczy, że tego nie kupuje.
    offers: [u32; 9],
    /// Za ile schodzi na pchlim targu i od którego poziomu wolno to tam wystawić.
    flea: Option<(u32, u8)>,
    /// Zwykła rzecz na wymianę. Z nich liczymy, co jest teraz dużo warte.
    barter: bool,
    /// Pancerz z płytami. Cena jest bez nich, bo nie widać, jakie są w środku.
    pub plates: bool,
    /// Czyje zdjęcie pokazać, gdy nie swoje: sama broń to na zdjęciu tylko komora zamkowa.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<String>,
}

/// Ceny wszystkich przedmiotów w jednym trybie gry.
#[derive(Default, Serialize, Deserialize)]
pub struct Goods {
    pub version: u32,
    pub mode: Mode,
    pub at: Ms,
    /// Od którego poziomu działa pchli targ. Puste, gdy jest wyłączony.
    pub flea: Option<u8>,
    /// Stawki prowizji: od ceny podstawowej i od ceny, o którą prosisz.
    fees: [f64; 2],
    /// Jaką część ceny podstawowej płaci każdy handlarz na kolejnych poziomach lojalności.
    rates: [Vec<f64>; 9],
    pub items: Vec<Good>,
}

/// Co masz odblokowane w tym trybie gry.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Access {
    pub level: u8,
    /// Lojalność u każdego handlarza. 0 to zamknięty.
    pub traders: [u8; 9],
    /// Centrum wywiadowcze na trzecim poziomie obniża prowizję pchlego targu o 30%.
    pub intel: bool,
}
impl Default for Access {
    fn default() -> Self {
        Access { level: 1, traders: OPEN, intel: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sale {
    pub price: u32,
    /// Numer handlarza albo nic, czyli pchli targ.
    pub to: Option<usize>,
    /// Czy możesz tam sprzedać już teraz.
    pub open: bool,
}
impl Sale {
    pub fn place(&self) -> &'static str {
        self.to.map_or("Flea market", |t| BUYERS[t].1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Worth {
    Take,
    Maybe,
    Leave,
}
impl Worth {
    pub fn words(self) -> &'static str {
        match self {
            Worth::Take => "Take it",
            Worth::Maybe => "If you have room",
            Worth::Leave => "Leave it",
        }
    }
}

impl Good {
    /// Ile to daje za kratkę albo za pełny stos, gdy to nie to samo co cena.
    pub fn each(&self, price: u32) -> Option<String> {
        if self.stack > 1 {
            return Some(format!("{} per stack of {}", roubles(price * self.stack as u32), self.stack));
        }
        (self.slots > 1).then(|| format!("{} per slot", roubles(price / self.slots as u32)))
    }
}

impl Goods {
    pub fn build(raw: &raw::Items, texts: &raw::Texts, traders: &[raw::Trader], mode: Mode, at: Ms) -> Goods {
        let by_id: HashMap<&str, &raw::Item> = raw.items.iter().map(|i| (i.id.as_str(), i)).collect();
        let of = |item: &raw::Item, which: fn(&raw::Properties) -> &Option<String>| Some(*by_id.get(which(item.properties.as_ref()?).as_deref()?)?);
        let is = |item: &raw::Item, kind: &str| item.types.iter().any(|t| t == kind);
        let paid = |item: &raw::Item| -> [u32; 9] { from_fn(|t| item.sell_to_trader.iter().find(|o| o.trader == BUYERS[t].0).map_or(0, |o| o.price as u32)) };
        let usual: HashSet<&str> = raw.items.iter().filter_map(|i| i.properties.as_ref()?.default_preset.as_deref()).collect();
        let bases: HashSet<&str> = raw.items.iter().filter_map(|i| i.properties.as_ref()?.base_item.as_deref()).collect();

        let mut items = Vec::new();
        for item in raw.items.iter().filter(|i| !MONEY.contains(&i.id.as_str())) {
            let base = of(item, |p| &p.base_item);
            // Zwykły zestaw ma w grze samą nazwę broni albo pancerza, więc osobno liczą się tylko nazwane wersje broni.
            if usual.contains(item.id.as_str()) || base.is_some_and(|b| !is(b, "gun")) {
                continue;
            }
            let text = |what: &str| texts.get(&format!("{} {what}", item.id)).map(str::trim).filter(|t| !t.is_empty());
            let (Some(name), Some(short)) = (text("Name"), text("ShortName")) else { continue };
            // Znaleziona broń ma na sobie zwykły zestaw części. tarkov.dev dolicza za same części także tych, którzy tej broni nie wezmą.
            let whole = of(item, |p| &p.default_preset).unwrap_or(item);
            let (mut offers, own) = (paid(whole), paid(base.unwrap_or(item)));
            offers.iter_mut().zip(own).filter(|(_, own)| *own == 0).for_each(|(offer, _)| *offer = 0);
            let mut value = whole.base_price.unwrap_or(0.) as u32;
            // Paczka amunicji to w danych samo pudełko, a liczą się naboje, które z niej wyjmiesz.
            for inside in item.contains_items.iter().filter(|_| is(item, "ammoBox")) {
                let Some(round) = by_id.get(inside.item.as_str()) else { continue };
                value += round.base_price.unwrap_or(0.) as u32 * inside.count;
                offers.iter_mut().zip(paid(round)).for_each(|(offer, each)| *offer += each * inside.count);
            }
            let banned = is(item, "noFlea") || base.is_some_and(|b| is(b, "noFlea"));
            let cheapest = [item.last_low_price, item.avg24h_price].into_iter().flatten().filter(|p| *p >= 1.).reduce(f64::min);
            items.push(Good {
                id: item.id.clone(),
                name: name.into(),
                short: short.into(),
                base: value,
                slots: whole.width.unwrap_or(1).max(1) as u16 * whole.height.unwrap_or(1).max(1) as u16,
                // Dokumenty mają w danych stos po 999 sztuk, ale tylu nikt nie nosi.
                stack: item.stack_max_size.filter(|n| (1..=100).contains(n)).unwrap_or(1) as u16,
                offers,
                flea: cheapest.filter(|_| !banned).map(|p| (p as u32, item.min_level_for_flea.unwrap_or(0))),
                barter: is(item, "barter"),
                plates: bases.contains(item.id.as_str()) && (is(item, "armor") || is(item, "rig")),
                face: (whole.id != item.id).then(|| whole.id.clone()),
            });
        }
        let rates = from_fn(|t| {
            let mut levels: Vec<(u8, f64)> = traders.iter().filter(|r| r.id == BUYERS[t].0).flat_map(|r| r.levels.iter()).map(|l| (l.level, l.pay_rate)).filter(|l| l.0 > 0).collect();
            levels.sort_by_key(|l| l.0);
            levels.into_iter().map(|l| l.1).collect()
        });
        let flea = &raw.flea_market;
        Goods { version: VERSION, mode, at, flea: flea.enabled.then_some(flea.min_player_level), fees: [flea.sell_offer_fee_rate, flea.sell_requirement_fee_rate], rates, items }
    }

    /// Prowizja pchlego targu. Rośnie tym szybciej, im bardziej cena odbiega od podstawowej.
    fn fee(&self, base: u32, ask: u32, me: &Access) -> u32 {
        let (base, ask) = (base.max(1) as f64, ask.max(1) as f64);
        let above = (ask / base).log10();
        let bend = |x: f64| if x > 0. { x.powf(1.08) } else { x };
        let fee = base * self.fees[0] * 4f64.powf(bend(-above)) + ask * self.fees[1] * 4f64.powf(bend(above));
        (fee * if me.intel { 0.7 } else { 1. }).ceil() as u32
    }

    /// Wszystkie miejsca, w których da się to sprzedać, od najlepszego. Także te, których jeszcze nie masz.
    pub fn sales(&self, good: &Good, me: &Access) -> Vec<Sale> {
        let mut out: Vec<Sale> = (0..BUYERS.len()).filter(|t| good.offers[*t] > 0).map(|t| {
            let rate = |level: u8| self.rates[t].get(level.max(1) as usize - 1).or(self.rates[t].last()).copied().unwrap_or(1.);
            let price = (good.offers[t] as f64 * rate(me.traders[t]) / rate(1)) as u32;
            Sale { price, to: Some(t), open: me.traders[t] > 0 }
        }).collect();
        if let (Some(from), Some((price, own))) = (self.flea, good.flea) {
            out.push(Sale { price: price.saturating_sub(self.fee(good.base, price, me)), to: None, open: me.level >= from.max(own) });
        }
        out.retain(|s| s.price > 0);
        out.sort_by_key(|s| std::cmp::Reverse(s.price));
        out
    }
    /// Najwięcej, ile możesz dostać już teraz.
    pub fn best(&self, good: &Good, me: &Access) -> Option<Sale> {
        self.sales(good, me).into_iter().find(|s| s.open)
    }
    /// Ile poziomów lojalności ma ten handlarz.
    pub fn levels(&self, trader: usize) -> u8 {
        self.rates[trader].len().max(1) as u8
    }
    /// Przedmioty, które mają w nazwie wszystkie wpisane słowa. Najpierw ten o dokładnie takiej krótkiej nazwie, potem od najkrótszej pełnej.
    pub fn search(&self, text: &str) -> Vec<&Good> {
        let text = plain(text);
        let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
        if words.is_empty() {
            return vec![];
        }
        // „gpu” to karta graficzna, a nie części z „Magpul” w nazwie. Środek słowa liczy się dopiero, gdy nic się tak nie zaczyna.
        let find = |start: &str| -> Vec<&Good> {
            let has = |g: &&Good| { let name = format!(" {}", plain(&format!("{} {}", g.name, g.short))); words.iter().all(|w| name.contains(&format!("{start}{w}"))) };
            self.items.iter().filter(has).collect()
        };
        let mut hits = find(" ");
        if hits.is_empty() {
            hits = find("");
        }
        hits.sort_by_cached_key(|g| (plain(&g.short) != text, g.name.len()));
        hits.truncate(8);
        hits
    }
    /// Od którego poziomu wolno wystawić tę rzecz na pchlim targu.
    pub fn flea_from(&self, good: &Good) -> Option<u8> {
        Some(self.flea?.max(good.flea?.1))
    }

    /// Dwie granice ceny za kratkę, które dzielą zwykłe rzeczy na wymianę na trzy równe części: tanie, średnie i drogie.
    /// Liczą się z cen, które możesz dostać Ty, więc rosną razem z Twoim poziomem.
    pub fn marks(&self, me: &Access) -> [u32; 2] {
        let mut all: Vec<u32> = self.items.iter().filter(|g| g.barter).filter_map(|g| Some(self.best(g, me)?.price / g.slots as u32)).collect();
        all.sort_unstable();
        // Do dwóch cyfr, bo dokładniejsza granica i tak nic nie znaczy.
        let round = |n: u32| {
            let unit = 10u32.pow(n.max(1).ilog10().saturating_sub(1));
            (n + unit / 2) / unit * unit
        };
        [1, 2].map(|third| round(all.get(all.len() * third / 3).copied().unwrap_or(0)))
    }
}

/// Czy warto brać. Duża droga rzecz nie jest śmieciem, nawet gdy kratka wychodzi tanio, bo broń można nieść na plecach.
pub fn worth(price: u32, slots: u16, marks: [u32; 2]) -> Worth {
    let each = price / slots.max(1) as u32;
    if each >= marks[1] {
        Worth::Take
    } else if each >= marks[0] || price >= marks[1] {
        Worth::Maybe
    } else {
        Worth::Leave
    }
}

pub fn thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(d);
    }
    out
}
pub fn roubles(n: u32) -> String {
    format!("{} ₽", thousands(n))
}

/// Nazwy przygotowane do porównywania z tekstem odczytanym z ekranu.
#[derive(Default)]
pub struct Names {
    long: Vec<(String, u16)>,
    short: Vec<(String, u16)>,
}

impl Names {
    pub fn new(goods: &Goods) -> Names {
        let mut names = Names::default();
        for (i, good) in goods.items.iter().enumerate() {
            names.long.push((fold(&good.name), i as u16));
            // Krótką nazwę gra pisze czasem samymi dużymi literami, a te Windows myli inaczej.
            let both = [fold(&good.short), fold(&good.short.to_uppercase())];
            if both[0] != both[1] {
                names.short.push((both[1].clone(), i as u16));
            }
            names.short.push((both[0].clone(), i as u16));
        }
        names
    }

    /// Przedmioty, których pełna nazwa jest najbliższa odczytanej, i odległość od niej. Kilka, gdy nie da się ich odróżnić.
    pub fn long(&self, text: &str) -> Option<(usize, Vec<u16>)> {
        closest(&self.long, &fold(text), text.len() * 4 / 3 + 4)
    }
    /// To samo dla krótkiej nazwy, która może stać w którymkolwiek z odczytanych wierszy.
    pub fn short(&self, lines: &[String]) -> Option<(usize, Vec<u16>)> {
        lines.iter().filter_map(|line| closest(&self.short, &fold(line), 16)).min_by_key(|(far, _)| *far)
    }
}

fn closest(names: &[(String, u16)], text: &str, mut limit: usize) -> Option<(usize, Vec<u16>)> {
    if text.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for (name, i) in names {
        let far = mismatch(text.as_bytes(), name.as_bytes(), limit);
        // Inne napisy z gry różnią się od każdej nazwy bardziej niż jednym znakiem na osiem.
        if far > limit || far * 2 > name.len() {
            continue;
        }
        if far < limit {
            limit = far;
            out.clear();
        }
        if !out.contains(i) {
            out.push(*i);
        }
    }
    (!out.is_empty()).then_some((limit, out))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn good(name: &str, short: &str, base: u32, slots: u16, buyers: &[(usize, f64)], flea: Option<(u32, u8)>) -> Good {
        let offers = from_fn(|t| buyers.iter().find(|b| b.0 == t).map_or(0, |b| (base as f64 * b.1) as u32));
        Good { id: short.to_lowercase(), name: name.into(), short: short.into(), base, slots, stack: 1, offers, flea, barter: true, plates: false, face: None }
    }
    const THERAPIST: usize = 1;
    const MECHANIC: usize = 5;
    const REF: usize = 8;
    pub fn goods() -> Goods {
        let card = good("Graphics card", "GPU", 198_000, 2, &[(THERAPIST, 0.51), (REF, 0.4)], Some((165_000, 40)));
        let bolts = good("Bolts", "Bolts", 12_467, 1, &[(MECHANIC, 0.45), (THERAPIST, 0.3)], Some((29_000, 0)));
        let coin = good("Physical Bitcoin", "0.2BTC", 633_190, 1, &[(THERAPIST, 0.51)], None);
        let nails = good("Pack of nails", "Nails", 2_000, 1, &[(THERAPIST, 0.51)], None);
        let rates = from_fn(|t| if t == REF { vec![0.4, 0.45, 0.45, 0.5] } else { vec![0.5; 4] });
        Goods { version: VERSION, flea: Some(15), fees: [0.05, 0.05], rates, items: vec![card, bolts, coin, nails], ..Default::default() }
    }
    fn me(level: u8, traders: &[(usize, u8)]) -> Access {
        Access { level, traders: from_fn(|t| traders.iter().find(|x| x.0 == t).map_or(0, |x| x.1)), intel: false }
    }

    #[test]
    fn prowizja_jak_w_grze() {
        let (g, mut a) = (goods(), me(40, &[]));
        assert_eq!([165_000, 180_000].map(|ask| g.fee(198_000, ask, &a)), [18_221, 18_849]);
        a.intel = true;
        assert_eq!(g.fee(198_000, 165_000, &a), 12_755);
    }

    #[test]
    fn najlepsza_cena_zalezy_od_tego_co_masz_odblokowane() {
        let g = goods();
        let best = |item: usize, level, traders: &[(usize, u8)]| g.best(&g.items[item], &me(level, traders)).map(|s| (s.place(), s.price));
        assert_eq!(best(1, 14, &[(THERAPIST, 1)]), Some(("Therapist", 3_740)));
        assert_eq!(best(1, 14, &[(THERAPIST, 1), (MECHANIC, 1)]), Some(("Mechanic", 5_610)));
        assert_eq!(best(1, 14, &[]), None, "pchli targ jest zamknięty do 15 poziomu");
        assert_eq!(best(1, 15, &[(MECHANIC, 1)]).unwrap().0, "Flea market");
        // Kartę graficzną wolno tam wystawić dopiero od 40 poziomu.
        assert_eq!(best(0, 39, &[(THERAPIST, 4)]), Some(("Therapist", 100_980)));
        assert_eq!(best(0, 40, &[(THERAPIST, 4)]), Some(("Flea market", 165_000 - 18_221)));
        assert_eq!(best(2, 60, &[]), None, "bitcoina nie ma na pchlim targu");
        // Zamknięte miejsca też są na liście, ale jako niedostępne.
        assert_eq!(g.sales(&g.items[0], &me(1, &[])).iter().map(|s| (s.place(), s.open)).collect::<Vec<_>>(), [("Flea market", false), ("Therapist", false), ("Ref", false)]);
    }

    #[test]
    fn lojalnosc_zmienia_cene_tylko_u_refa() {
        let g = goods();
        let price = |t, level| g.best(&g.items[0], &me(1, &[(t, level)])).unwrap().price;
        assert_eq!([1, 2, 3, 4].map(|l| price(THERAPIST, l)), [100_980; 4]);
        assert_eq!([1, 2, 3, 4].map(|l| price(REF, l)), [79_200, 89_100, 89_100, 99_000]);
    }

    #[test]
    fn czy_warto_brac() {
        assert_eq!([(20_000, 1), (20_000, 2), (3_000, 1), (36_000, 12), (9_000, 12)].map(|(price, slots)| worth(price, slots, [4_000, 15_000])), [Worth::Take, Worth::Maybe, Worth::Leave, Worth::Maybe, Worth::Leave]);
    }

    #[test]
    fn nazwa_mimo_literowek_a_inne_napisy_odpadaja() {
        let (g, names) = (goods(), Names::new(&goods()));
        let long = |text: &str| names.long(text).map(|(_, found)| found.iter().map(|i| g.items[*i as usize].short.as_str()).collect::<Vec<_>>().join(" "));
        assert_eq!(long("Graphics card").as_deref(), Some("GPU"));
        assert_eq!(long("Graphlcs carO").as_deref(), Some("GPU"));
        assert_eq!(long("Physica1 Bitcoin").as_deref(), Some("0.2BTC"));
        assert_eq!([long("Unknown item"), long("SEARCH"), long("")], [None, None, None]);
        assert_eq!(names.short(&["Ø.2BTC".into()]).map(|f| f.1), Some(vec![2]));
        assert_eq!(names.short(&["BODY".into()]), None);
    }

    #[test]
    fn tysiace() {
        assert_eq!([999, 5000, 1_234_567].map(thousands), ["999", "5,000", "1,234,567"]);
    }

    #[test]
    fn szukanie_zaczyna_od_krotkiej_nazwy() {
        let mut g = goods();
        g.items.extend([good("Magpul grip", "Grip", 1, 1, &[], None), good("Graphics card box", "GPU box", 1, 1, &[], None)]);
        let names = |text: &str| g.search(text).into_iter().map(|g| g.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names("gpu"), ["Graphics card", "Graphics card box"]);
        assert_eq!(names("Card graph"), ["Graphics card", "Graphics card box"]);
        assert_eq!(names("agpu"), ["Magpul grip"]);
        assert!(names(" ,").is_empty() && names("nothing like this").is_empty());
    }

    #[test]
    fn bron_liczy_sie_z_czesciami_a_paczka_z_nabojami() {
        let item = |id: &str, price: u32, more: &str| format!(r#"{{"id":"{id}","basePrice":{},"sellToTrader":[{{"trader":"{}","priceRUB":{price}}}],{more}}}"#, price * 2, BUYERS[MECHANIC].0);
        let items = [
            item("gun", 450, r#""types":["gun"],"properties":{"defaultPreset":"set"}"#),
            item("set", 2_250, r#""types":["preset"],"width":4,"height":2,"properties":{"baseItem":"gun"}"#),
            item("round", 45, r#""types":["ammo","noFlea"],"stackMaxSize":60,"lastLowPrice":80"#),
            item("box", 450, r#""types":["ammoBox"],"lastLowPrice":9000,"minLevelForFlea":20,"containsItems":[{"item":"round","count":30}]"#),
        ];
        let raw = serde_json::from_str(&format!(r#"{{"items":[{}],"fleaMarket":{{"enabled":true,"minPlayerLevel":15}}}}"#, items.join(","))).unwrap();
        let texts = ["gun", "set", "round", "box"].map(|id| format!(r#""{id} Name":"{id}","{id} ShortName":"{id}""#)).join(",");
        let g = Goods::build(&raw, &serde_json::from_str(&format!("{{{texts}}}")).unwrap(), &[], Mode::Regular, 0);
        let all: Vec<_> = g.items.iter().map(|i| (i.name.as_str(), i.offers[MECHANIC], i.base, i.slots, i.stack, i.flea, i.face.as_deref())).collect();
        assert_eq!(all, [("gun", 2_250, 4_500, 8, 1, None, Some("set")), ("round", 45, 90, 1, 60, None, None), ("box", 1_800, 3_600, 1, 1, Some((9_000, 20)), None)]);
    }

    /// Prawdziwe dane: folder z plikami items.json, items_en.json i traders.json.
    #[test]
    #[ignore]
    fn na_prawdziwych_danych() {
        #[derive(Deserialize)]
        struct Data<T> {
            data: T,
        }
        fn read<T: serde::de::DeserializeOwned>(name: &str) -> T {
            let file = format!("{}/{name}.json", std::env::var("TC_PRICES").unwrap());
            serde_json::from_slice::<Data<T>>(&std::fs::read(file).unwrap()).unwrap().data
        }
        let prefix = std::env::var("TC_PREFIX").unwrap_or_default();
        let traders: raw::Many<raw::Trader> = read(&format!("{prefix}traders"));
        let g = Goods::build(&read(&format!("{prefix}items")), &read("items_en"), &traders, Mode::Regular, 0);
        println!("{} rzeczy, pchli targ od {:?}, prowizja {:?}, plik {} KB", g.items.len(), g.flea, g.fees, serde_json::to_vec(&g).unwrap().len() / 1024);
        println!("stawki {:?}", g.rates);
        let all = |level| Access { level, traders: [1; 9], intel: false };
        for (who, a) in [("nowy", Access::default()), ("bez pchlego", all(14)), ("15", all(15)), ("45", all(45))] {
            println!("{who}: progi {:?}", g.marks(&a));
        }
        for name in ["Graphics card", "LEDX Skin Transilluminator", "Bolts", "Screw nuts", "Salewa first aid kit", "Duct tape", "Physical Bitcoin", "Colt M16A2 5.56x45 assault rifle", "Kalashnikov AK-74N 5.45x39 assault rifle", "PACA Soft Armor", "5.11 Tactical Hexgrid plate carrier", "GP coin", "5.45x39mm BP gs", "7.62x51mm M80 ammo pack (20 pcs)"] {
            for good in g.items.iter().filter(|i| i.name == name) {
                let say = |a: &Access| g.best(good, a).map_or("nikt".into(), |s| format!("{} {} ({:?})", roubles(s.price), s.place(), worth(s.price, good.slots, g.marks(a))));
                println!("{name} [{} kr., stos {}, płyty {}] nowy: {} | 45: {} | pchli od {:?}", good.slots, good.stack, good.plates, say(&Access::default()), say(&all(45)), g.flea_from(good));
            }
        }
        let names = Names::new(&g);
        let start = std::time::Instant::now();
        let mut wrong = 0;
        for good in g.items.iter().step_by(37) {
            let (far, found) = names.long(&good.name).unwrap();
            wrong += (far != 0 || !found.iter().any(|i| g.items[*i as usize].id == good.id)) as usize;
        }
        println!("własne nazwy: złych {wrong}, {:.2} ms na jedną", start.elapsed().as_secs_f64() * 1000. / g.items.len().div_ceil(37) as f64);
    }
}
