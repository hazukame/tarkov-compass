// Wygląd: kolory, krój pisma i małe elementy, z których składa się okno.
use crate::{app::sight::{FEW, Sight, Tip}, data::pack::{Need, Side}, map::art::{Art, Pic}, prices::rules::thousands};
use gpui_kit::{base::{Button, Checkbox, CheckboxState, Scrollbar, ScrollbarAxis, ScrollbarMode}, prelude::*, *};
use std::sync::OnceLock;

pub const GROUND: u32 = 0x181817;
pub const PANEL: u32 = 0x232321;
pub const BAR: u32 = 0x2a2a27;
pub const RAISED: u32 = 0x34332f;
pub const HOVER: u32 = 0x403f39;
pub const LINE: u32 = 0x3b3a35;
/// Pod zdjęciami przedmiotów, bo wiele z nich jest prawie czarnych.
const TILE: u32 = 0x56554d;
pub const TEXT: u32 = 0xebe7dd;
pub const MUTED: u32 = 0xaaa598;
/// Khaki pokazuje, co jest wybrane. Żółty znaczy tylko jedno: dokąd idziesz.
pub const ACCENT: u32 = 0xcdb97f;
const ACCENT_HOVER: u32 = 0xdbc991;
pub const ON_ACCENT: u32 = 0x1d1a10;
pub const GO: u32 = 0xffc83d;
pub const BAD: u32 = 0xffa477;

pub const RADIUS: Pixels = px(6.);
pub const SMALL: Pixels = px(13.);

pub fn color(hex: u32) -> Hsla {
    rgb(hex).into()
}
pub fn side_color(side: Option<Side>) -> u32 {
    match side {
        Some(Side::Pmc) => 0x4fe08f,
        Some(Side::Scav) => 0xffa552,
        Some(Side::Shared) => 0x5fdcec,
        Some(Side::Transit) => 0xff8f70,
        None => TEXT,
    }
}

static FONT: OnceLock<&str> = OnceLock::new();
/// Na Windows 11 jest nowszy krój, na Windows 10 zwykły Segoe UI.
pub fn pick_font(cx: &App) {
    let new = "Segoe UI Variable Text";
    let _ = FONT.set(if cx.text_system().all_font_names().iter().any(|n| n == new) { new } else { "Segoe UI" });
}
pub fn family() -> &'static str {
    FONT.get().copied().unwrap_or("Segoe UI")
}

// Ikony: Phosphor Icons, phosphoricons.com, licencja MIT.
pub const LIST: &str = "M224,128a8,8,0,0,1-8,8H40a8,8,0,0,1,0-16H216A8,8,0,0,1,224,128ZM40,72H216a8,8,0,0,0,0-16H40a8,8,0,0,0,0,16ZM216,184H40a8,8,0,0,0,0,16H216a8,8,0,0,0,0-16Z";
pub const MINIMAP: &str = "M216,48H40A16,16,0,0,0,24,64V192a16,16,0,0,0,16,16H216a16,16,0,0,0,16-16V64A16,16,0,0,0,216,48ZM40,64H216v56H136a8,8,0,0,0-8,8v64H40ZM216,192H144V136h72v56Z";
pub const DOTS: &str = "M140,128a12,12,0,1,1-12-12A12,12,0,0,1,140,128Zm56-12a12,12,0,1,0,12,12A12,12,0,0,0,196,116ZM60,116a12,12,0,1,0,12,12A12,12,0,0,0,60,116Z";
pub const CARET_DOWN: &str = "M213.66,101.66l-80,80a8,8,0,0,1-11.32,0l-80-80A8,8,0,0,1,53.66,90.34L128,164.69l74.34-74.35a8,8,0,0,1,11.32,11.32Z";
pub const CARET_RIGHT: &str = "M181.66,133.66l-80,80a8,8,0,0,1-11.32-11.32L164.69,128,90.34,53.66a8,8,0,0,1,11.32-11.32l80,80A8,8,0,0,1,181.66,133.66Z";
pub const PLUS: &str = "M224,128a8,8,0,0,1-8,8H136v80a8,8,0,0,1-16,0V136H40a8,8,0,0,1,0-16h80V40a8,8,0,0,1,16,0v80h80A8,8,0,0,1,224,128Z";
pub const CROSS: &str = "M205.66,194.34a8,8,0,0,1-11.32,11.32L128,139.31,61.66,205.66a8,8,0,0,1-11.32-11.32L116.69,128,50.34,61.66A8,8,0,0,1,61.66,50.34L128,116.69l66.34-66.35a8,8,0,0,1,11.32,11.32L139.31,128Z";
pub const CHECK: &str = "M229.66,77.66l-128,128a8,8,0,0,1-11.32,0l-56-56a8,8,0,0,1,11.32-11.32L96,188.69,218.34,66.34a8,8,0,0,1,11.32,11.32Z";
const CHECK_BOLD: &str = "M232.49,80.49l-128,128a12,12,0,0,1-17,0l-56-56a12,12,0,1,1,17-17L96,183,215.51,63.51a12,12,0,0,1,17,17Z";
const MINUS_BOLD: &str = "M228,128a12,12,0,0,1-12,12H40a12,12,0,0,1,0-24H216A12,12,0,0,1,228,128Z";

pub fn icon(path: &str, side: f32, tint: u32) -> Svg {
    svg().data(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256"><path d="{path}"/></svg>"#).as_bytes()).size(px(side)).flex_none().text_color(color(tint))
}

/// Obrys elementu wybranego klawiaturą. Do środka, bo zewnętrzny cień widać też pod przyciskiem bez tła.
pub fn ring(s: StyleRefinement) -> StyleRefinement {
    s.shadow(vec![BoxShadow { color: color(ACCENT), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(2.), inset: true }])
}
/// Cień tego, co leży na mapie.
pub fn lift() -> Vec<BoxShadow> {
    let dark = |alpha, y, blur_radius, spread_radius| BoxShadow { color: black().opacity(alpha), offset: point(px(0.), px(y)), blur_radius, spread_radius, inset: false };
    vec![dark(0.25, 0., px(0.), px(1.)), dark(0.3, 4., px(14.), px(0.))]
}

// --- przyciski ---

/// Przycisk bez tła, które pojawia się dopiero pod myszą.
pub fn quiet(id: impl Into<ElementId>) -> Button {
    Button::new(id).rounded(RADIUS).cursor_pointer().line_height(relative(1.45)).hover(|s| s.bg(color(RAISED))).focus_visible(ring)
}
pub fn button(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Button {
    let text = text.into();
    quiet(id).accessibility_label(text.clone()).bg(color(RAISED)).min_h(px(34.)).px(px(14.)).hover(|s| s.bg(color(HOVER))).styles(|s| s.disabled(|s| s.opacity(0.45))).child(text)
}
/// Najważniejszy przycisk w danym miejscu.
pub fn main_button(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Button {
    button(id, text).bg(color(ACCENT)).text_color(color(ON_ACCENT)).font_weight(FontWeight::SEMIBOLD).hover(|s| s.bg(color(ACCENT_HOVER)))
}
pub fn link(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Button {
    let text = text.into();
    Button::new(id).accessibility_label(text.clone()).rounded(px(2.)).cursor_pointer().line_height(relative(1.45)).text_color(color(MUTED)).underline().text_decoration_color(color(0x5c5a52))
        .hover(|s| s.text_color(color(TEXT))).focus_visible(ring).child(text)
}

/// Pole do zaznaczania. Klika się cały wiersz, więc podpis dodaje się jako dziecko.
pub fn tick(id: impl Into<ElementId>, state: CheckboxState) -> Checkbox {
    let on = state != CheckboxState::Unchecked;
    let mark = match state {
        CheckboxState::Checked => Some(CHECK_BOLD),
        CheckboxState::Indeterminate => Some(MINUS_BOLD),
        CheckboxState::Unchecked => None,
    };
    Checkbox::new(id).state(state).flex().items_start().gap(px(10.)).px(px(4.)).mx(px(-4.)).rounded(px(4.)).cursor_pointer().focus_visible(ring).child(
        div().flex().flex_none().items_center().justify_center().size(px(16.)).m(px(2.)).rounded(px(4.)).border_1().border_color(color(if on { ACCENT } else { 0x858177 }))
            .when(on, |d| d.bg(color(ACCENT))).children(mark.map(|m| icon(m, 12., ON_ACCENT))),
    )
}
pub fn state(on: bool) -> CheckboxState {
    if on { CheckboxState::Checked } else { CheckboxState::Unchecked }
}

pub fn small(text: impl Into<SharedString>) -> Div {
    div().text_size(SMALL).child(text.into())
}
/// Cichy tekst pod czymś ważniejszym.
pub fn note(text: impl Into<SharedString>) -> Div {
    small(text).text_color(color(MUTED))
}
pub fn heading(text: impl Into<SharedString>) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(text.into())
}
/// Nagłówek części strony, większy niż nazwy, które pod nim stoją.
pub fn title(text: impl Into<SharedString>) -> Div {
    heading(text).text_size(px(16.))
}
/// Część strony z nagłówkiem.
pub fn part(name: &'static str) -> Div {
    div().flex().flex_col().child(title(name).mb(px(8.)))
}
pub fn shape(text: &SharedString, size: f32, weight: FontWeight, tint: u32, window: &Window) -> ShapedLine {
    let run = TextRun { len: text.len(), font: Font { weight, ..font(family()) }, color: color(tint), ..Default::default() };
    window.text_system().shape_line(text.clone(), px(size), &[run], None)
}
/// Numer questa, taki sam jak na mapie.
pub fn number(n: usize, side: f32) -> impl IntoElement {
    canvas(|_, _, _| (), move |b, _, window, cx| paint_number(Some(n), b.center(), side, 0., 1., window, cx)).size(px(side)).flex_none()
}
/// Kółko z numerem questa. Cyfrę ustawia jej kształt, a nie wiersz tekstu, w którym wypada za nisko i z boku:
/// ma pełną liczbę pikseli wysokości i tyle samo miejsca nad sobą co pod sobą.
pub fn paint_number(n: Option<usize>, centre: Point<Pixels>, side: f32, edge: f32, alpha: f32, window: &mut Window, cx: &mut App) {
    let scale = window.scale_factor();
    let across = (side * scale).round();
    let [left, top] = [centre.x, centre.y].map(|v| (f32::from(v) * scale - across / 2.).round());
    let bounds = Bounds::new(point(px(left / scale), px(top / scale)), size(px(across / scale), px(across / scale)));
    window.paint_quad(quad(bounds, px(across / scale / 2.), color(TEXT).opacity(alpha), px(edge), color(GROUND).opacity(alpha), BorderStyle::Solid));
    let Some(n) = n else { return };
    let (text, fonts) = (SharedString::from(n.to_string()), window.text_system().clone());
    let bold = fonts.resolve_font(&Font { weight: FontWeight::BOLD, ..font(family()) });
    let ink = |digit: char| fonts.typographic_bounds(bold, px(1.), digit).unwrap_or_default().map(f32::from);
    let room = (side - 2. * edge) * scale * if n < 10 { 0.46 } else { 0.4 };
    let tall = across - 2. * ((across - room) / 2.).round();
    let em = tall / scale / ink('1').size.height.max(0.1);
    let line = shape(&text, em, FontWeight::BOLD, GROUND, window);
    let last = line.runs.last().and_then(|run| run.glyphs.last()).map_or(0., |glyph| f32::from(glyph.position.x));
    let (a, z) = (ink(text.chars().next().unwrap_or('1')), ink(text.chars().last().unwrap_or('1')));
    let middle = (a.origin.x * em + last + (z.origin.x + z.size.width) * em) / 2.;
    let origin = point(px((left + across / 2.) / scale - middle), px((top + (across + tall) / 2.) / scale) - line.ascent);
    let _ = line.paint(origin, line.ascent + line.descent, TextAlign::Left, None, window, cx);
}
/// Dymek z opisem przycisku, który ma samą ikonę, albo z tym, co się nie zmieściło.
pub fn hint(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Hint(text.clone())).into()
}
struct Hint(SharedString);
impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().font_family(family()).text_size(SMALL).text_color(color(TEXT)).px(px(10.)).py(px(5.)).rounded(RADIUS).bg(color(PANEL)).shadow(lift()).child(self.0.clone())
    }
}

/// Przewijana kolumna z cienkim paskiem.
pub fn scrolled(id: &'static str, handle: &ScrollHandle, content: impl IntoElement) -> Div {
    // Klawisz Tab ma przewijać do elementu, na który przeszedł.
    Scrollbar::bind_scroll_parent(div().relative().flex().flex_col().flex_1().min_h_0(), std::rc::Rc::new(handle.clone()), ScrollbarAxis::Vertical)
        .child(div().id(id).flex_1().min_h_0().overflow_y_scroll().track_scroll(handle).child(content))
        .child(div().absolute().inset_0().child(Scrollbar::vertical(handle).mode(ScrollbarMode::Scrolling).styles(|s| s.thumb(|t| t.bg(color(0x5c5a52)).width(px(6.)).radius(px(3.)).inset(px(3.))).thumb_hover(|t| t.bg(color(0x78756b)).width(px(8.)).radius(px(4.)).inset(px(2.))))))
}

// --- przedmioty z obrazkami ---

/// Obrazki do elementów okna. `missing` mówi, że trzeba narysować je znowu, gdy dojdą.
pub struct Pictures<'a> {
    pub art: &'a mut Art,
    pub dpr: f32,
    pub missing: bool,
}
impl Pictures<'_> {
    pub fn get(&mut self, name: &str, side: f32) -> Option<Img> {
        let image = self.art.get(&Pic::Icon { name: name.into(), px: (side * self.dpr).round() as u16, outline: false, alpha: 100 });
        self.missing |= image.is_none();
        image.map(|i| img(ImageSource::Render(i)).size(px(side)).flex_none())
    }
    pub fn item(&mut self, id: &str) -> Div {
        let picture = self.get(&format!("item/{id}"), 28.);
        div().flex().flex_none().items_center().justify_center().size(px(32.)).rounded(px(4.)).bg(color(TILE)).children(picture)
    }
    fn row(&mut self, sight: &Sight, item: u16, before: &str, after: &str) -> Div {
        let (id, name) = (&sight.pack().items[item as usize].id, &sight.pack().items[item as usize].name);
        let text = format!("{before}{name}{after}");
        let gray = |range| (range, HighlightStyle { color: Some(color(MUTED)), ..Default::default() });
        let marks = [gray(0..before.len()), gray(before.len() + name.len()..text.len())];
        div().flex().gap(px(8.)).line_height(relative(1.3)).child(self.item(id)).child(div().flex_1().min_w_0().min_h(px(32.)).flex().items_center()
            .child(div().flex_1().min_w_0().text_color(color(TEXT)).child(StyledText::new(text).with_highlights(marks.into_iter().filter(|(r, _)| !r.is_empty())))))
    }
    /// Przedmioty jeden pod drugim. Z każdej pozycji wystarczy jeden, więc między nimi stoi „or”.
    pub fn needs(&mut self, sight: &Sight, needs: &[Need]) -> Div {
        let mut list = div().flex().flex_col().gap(px(4.)).text_size(SMALL).text_color(color(MUTED));
        for Need { any, count } in needs {
            let shown = if any.len() > FEW { FEW - 1 } else { any.len() };
            let count = match count {
                0 => String::new(),
                1..1000 => format!(" x{count}"),
                _ => format!(" {}", thousands(*count)), // tysiące to zawsze pieniądze
            };
            for (i, item) in any[..shown].iter().enumerate() {
                list = list.child(self.row(sight, *item, if i > 0 { "or " } else { "" }, &count));
            }
            if any.len() > shown {
                list = list.child(div().pl(px(40.)).child(format!("or {} others", any.len() - shown)));
            }
        }
        list
    }
    /// Dymek przy znaczniku.
    pub fn tip(&mut self, sight: &Sight, tip: &Tip) -> Div {
        const MANY: usize = 24;
        let gray = |text: &String| div().text_color(color(MUTED)).child(text.clone());
        let mut out = div().max_w(px(300.)).flex().flex_col().px(px(12.)).py(px(10.)).rounded(RADIUS).bg(color(PANEL)).shadow(lift()).text_size(SMALL).line_height(relative(1.4)).text_color(color(TEXT))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(tip.title.clone())).children(tip.lines.iter().map(gray));
        if !tip.need.is_empty() {
            out = out.child(note("Requires:").mt(px(6.)).mb(px(4.))).child(self.needs(sight, &tip.need));
        }
        if let Some(find) = &tip.find {
            out = out.child(note("Looking for:").mt(px(6.)).mb(px(4.))).child(self.needs(sight, std::slice::from_ref(find)));
        }
        if !tip.steps.is_empty() {
            let steps = tip.steps.iter().enumerate().map(|(i, s)| div().flex().gap(px(8.)).child(div().w(px(14.)).flex_none().text_color(color(MUTED)).child(format!("{}.", i + 1))).child(div().flex_1().min_w_0().child(s.clone())));
            out = out.child(div().mt(px(8.)).flex().flex_col().children(steps));
        }
        if !tip.note.is_empty() {
            out = out.child(div().mt(px(8.)).children(tip.note.iter().map(gray)));
        }
        if !tip.loot.is_empty() && tip.loot.len() * 2 <= FEW * 3 {
            let rows: Vec<Div> = tip.loot.iter().map(|i| self.row(sight, *i, "", "")).collect();
            out = out.child(div().mt(px(6.)).flex().flex_col().gap(px(4.)).children(rows));
        } else if !tip.loot.is_empty() {
            let pictures: Vec<Div> = tip.loot.iter().take(MANY).map(|i| self.item(&sight.pack().items[*i as usize].id)).collect();
            let rest = tip.loot.len().saturating_sub(MANY);
            out = out.child(div().mt(px(8.)).flex().flex_wrap().items_center().gap(px(4.)).children(pictures).when(rest > 0, |d| d.child(note(format!("and {rest} more")))));
        }
        out.children(tip.floor.as_ref().map(|f| div().text_color(color(MUTED)).when(!tip.loot.is_empty() || !tip.need.is_empty() || !tip.note.is_empty(), |d| d.mt(px(8.))).child(format!("Floor: {f}"))))
    }
}
