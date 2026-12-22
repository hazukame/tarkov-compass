// Geometria map. Gra podaje x i z w metrach, y to wysokość.
// „Plan” to te same metry po obróceniu mapy: u rośnie w prawo, v w dół ekranu.
use crate::data::pack::{At, Chart, Zone};

/// Zrzut ekranu zapisuje wysokość oczu postaci, a nie stóp.
pub const EYES: f32 = 1.5;

pub type Rect = [[f32; 2]; 2];

pub fn to_plan(x: f32, z: f32, rotation: f32) -> [f32; 2] {
    let (s, c) = rotation.to_radians().sin_cos();
    [x * c - z * s, -(x * s + z * c)]
}

pub fn from_plan(u: f32, v: f32, rotation: f32) -> [f32; 2] {
    let (s, c) = rotation.to_radians().sin_cos();
    [u * c - v * s, -u * s - v * c]
}

/// Prostokąt mapy na planie: [lewo, góra, prawo, dół].
pub fn plan_rect([[x1, z1], [x2, z2]]: Rect, rotation: f32) -> [f32; 4] {
    let p = [[x1, z1], [x1, z2], [x2, z1], [x2, z2]].map(|[x, z]| to_plan(x, z, rotation));
    let (us, vs) = (p.map(|p| p[0]), p.map(|p| p[1]));
    let (min, max) = (|a: [f32; 4]| a.into_iter().fold(f32::INFINITY, f32::min), |a: [f32; 4]| a.into_iter().fold(f32::NEG_INFINITY, f32::max));
    [min(us), min(vs), max(us), max(vs)]
}

pub fn distance(a: At, b: At) -> f32 {
    (a.x - b.x).hypot(a.z - b.z)
}

/// O ile stopni trzeba się obrócić, żeby patrzeć na cel. Plus to w prawo.
pub fn turn_to(me: At, heading: f32, target: At) -> f32 {
    ((target.x - me.x).atan2(target.z - me.z).to_degrees() - heading + 180.).rem_euclid(360.) - 180.
}

/// Kąt strzałki na ekranie dla kierunku z gry: 0 to w górę, plus to zgodnie z zegarem.
pub fn screen_angle(heading: f32, rotation: f32) -> f32 {
    let (s, c) = heading.to_radians().sin_cos();
    let [u, v] = to_plan(s, c, rotation);
    u.atan2(-v).to_degrees()
}

pub fn in_shape(x: f32, z: f32, shape: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let mut j = shape.len().wrapping_sub(1);
    for i in 0..shape.len() {
        let ([xi, zi], [xj, zj]) = (shape[i], shape[j]);
        if (zi > z) != (zj > z) && x < (xj - xi) * (z - zi) / (zj - zi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Czy postać stoi w strefie. Strefa bywa niższa niż postać, więc wystarczy, że postać o nią zahacza.
pub fn in_zone(zone: &Zone, me: At) -> bool {
    let y = me.y.unwrap_or(0.);
    !zone.shape.is_empty()
        && in_shape(me.x, me.z, &zone.shape)
        && zone.bottom.is_none_or(|b| y + 0.2 >= b)
        && zone.top.is_none_or(|t| y - EYES - 0.2 <= t)
}

pub fn in_box(x: f32, z: f32, [[x1, z1], [x2, z2]]: Rect) -> bool {
    x >= x1.min(x2) && x <= x1.max(x2) && z >= z1.min(z2) && z <= z1.max(z2)
}

/// Kolejność pięter: numer z nazwy, a gdy go nie ma, to wysokość. Poziom główny to 0, garaże i tunele są poniżej.
pub fn floor_level(chart: &Chart, floor: i32) -> f32 {
    let Some(f) = usize::try_from(floor).ok().and_then(|i| chart.floors.get(i)) else { return 0. };
    let (number, rest) = f.name.split_at(f.name.len().min(1));
    if let (Ok(n), "nd Floor" | "rd Floor" | "th Floor") = (number.parse::<f32>(), rest) {
        return n - 1.;
    }
    let low = f.extents.first().map_or(0., |e| e.height[0]);
    // Wysokość rzędu -1000 znaczy w danych „bez dolnej granicy”.
    (if low <= chart.base_height.unwrap_or(-500.).max(-500.) { -1. } else { 1. }) + low / 1000.
}

/// Numer piętra na liście `chart.floors` albo -1 dla poziomu głównego. Przy kilku pasujących wygrywa najwęższy zakres wysokości.
pub fn floor_at(chart: &Chart, at: At) -> i32 {
    let Some(y) = at.y else { return -1 };
    let (mut best, mut span) = (-1, f32::INFINITY);
    for (i, floor) in chart.floors.iter().enumerate() {
        for e in &floor.extents {
            let [lo, hi] = e.height;
            if y < lo || y >= hi || hi - lo >= span || e.bounds.as_ref().is_some_and(|b| !b.iter().any(|r| in_box(at.x, at.z, r.0))) {
                continue;
            }
            (best, span) = (i as i32, hi - lo);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::pack::{Extent, Floor, Zone};

    fn at(x: f32, y: f32, z: f32) -> At {
        At { x, y: Some(y), z }
    }
    fn close(a: [f32; 2], b: [f32; 2]) {
        assert!((a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3, "{a:?} {b:?}");
    }

    #[test]
    fn plan_and_back() {
        for rotation in [0., 90., 180., 270.] {
            let [u, v] = to_plan(12., -7., rotation);
            close(from_plan(u, v, rotation), [12., -7.]);
        }
        close(to_plan(10., 5., 180.), [-10., 5.]); // na mapie obróconej o 180 stopni x rośnie w lewo
        assert_eq!(plan_rect([[698., -307.], [-372., 237.]], 0.), [-372., -237., 698., 307.]);
    }

    #[test]
    fn turning_takes_the_short_way() {
        let me = at(0., 0., 0.);
        assert!((turn_to(me, 0., at(0., 0., 10.))).abs() < 1e-3);
        assert!((turn_to(me, 0., at(10., 0., 0.)) - 90.).abs() < 1e-3);
        assert!((turn_to(me, 350., at(1.7633, 0., 10.)) - 20.).abs() < 0.1);
        assert!((screen_angle(0., 180.).abs() - 180.).abs() < 1e-3);
    }

    #[test]
    fn standing_in_a_zone_counts_height() {
        let zone = Zone { shape: vec![[0., 0.], [10., 0.], [10., 10.], [0., 10.]], bottom: Some(0.), top: Some(2.) };
        assert!(in_zone(&zone, at(5., 1.5, 5.)));
        assert!(!in_zone(&zone, at(5., 6., 5.)), "piętro wyżej");
        assert!(!in_zone(&zone, at(15., 1.5, 5.)));
        assert!(!in_zone(&Zone::default(), at(5., 1.5, 5.)));
    }

    #[test]
    fn floors_by_height_and_name() {
        let floor = |name: &str, lo, hi| Floor { name: name.into(), group: None, tiles: None, extents: vec![Extent { height: [lo, hi], bounds: None }] };
        let chart = Chart { floors: vec![floor("2nd Floor", 3., 6.), floor("Garage", -1000., -2.), floor("Loft", 4., 5.)], ..Default::default() };
        assert_eq!([0., 3.5, 4.5, -5.].map(|y| floor_at(&chart, at(0., y, 0.))), [-1, 0, 2, 1]);
        assert_eq!(floor_level(&chart, -1), 0.);
        assert_eq!(floor_level(&chart, 0), 1.);
        assert!(floor_level(&chart, 1) < -1.);
    }
}
