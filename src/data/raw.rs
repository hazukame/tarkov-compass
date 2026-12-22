// Surowe dane tarkov.dev, tylko pola, których używa aplikacja. Element w nieznanym kształcie odpada, a reszta zostaje.
use crate::map::geo::Rect;
use serde::{Deserialize, Deserializer, de::{DeserializeOwned, IgnoredAny, MapAccess, SeqAccess, Visitor}};
use serde_json::value::RawValue;
use std::{collections::HashMap, fmt, marker::PhantomData, ops::Deref};

/// Lista, którą tarkov.dev podaje raz jako tablicę, a raz jako obiekt z kluczami.
pub struct Many<T>(Vec<T>);

impl<T> Default for Many<T> {
    fn default() -> Self {
        Many(Vec::new())
    }
}
impl<T> Deref for Many<T> {
    type Target = Vec<T>;
    fn deref(&self) -> &Vec<T> {
        &self.0
    }
}
impl<'de, T: DeserializeOwned> Deserialize<'de> for Many<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Each<T>(PhantomData<T>);
        impl<'de, T: DeserializeOwned> Visitor<'de> for Each<T> {
            type Value = Many<T>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a list or an object")
            }
            fn visit_unit<E>(self) -> Result<Many<T>, E> {
                Ok(Many::default())
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Many<T>, A::Error> {
                let mut out = Vec::new();
                while let Some(raw) = list.next_element::<&RawValue>()? {
                    out.extend(serde_json::from_str::<T>(raw.get()));
                }
                Ok(Many(out))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Many<T>, A::Error> {
                let mut out = Vec::new();
                while let Some((_, raw)) = map.next_entry::<IgnoredAny, &RawValue>()? {
                    out.extend(serde_json::from_str::<T>(raw.get()));
                }
                Ok(Many(out))
            }
        }
        d.deserialize_any(Each(PhantomData))
    }
}

/// Teksty: klucz i napis po angielsku.
#[derive(Default, Deserialize)]
pub struct Texts(HashMap<String, Option<String>>);

impl Texts {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key)?.as_deref()
    }
    pub fn say(&self, key: &Option<String>) -> String {
        key.as_deref().and_then(|k| self.get(k)).unwrap_or_default().to_owned()
    }
}

type Text = Option<String>;

#[derive(Clone, Copy, Deserialize)]
pub struct Spot {
    pub x: f32,
    pub y: Option<f32>,
    pub z: f32,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Maps {
    pub maps: Many<Map>,
    pub mobs: HashMap<String, Mob>,
    pub loot_containers: Many<Named>,
    pub stationary_weapons: Many<Named>,
}

/// Boss, jego straż albo inny przeciwnik i to, co może mieć przy sobie.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Mob {
    pub name: Text,
    pub normalized_name: String,
    pub equipment: Many<Held>,
    pub items: Many<Held>,
}
/// W kieszeniach numer rzeczy jest pod `id`, a w ekwipunku pod `item`.
#[derive(Deserialize)]
pub struct Held {
    #[serde(alias = "id")]
    pub item: String,
    #[serde(default)]
    pub contains: Many<Held>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Named {
    pub id: Text,
    pub name: Text,
    pub normalized_name: String,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Map {
    pub id: String,
    pub name: Text,
    pub normalized_name: String,
    pub name_id: Text,
    pub scene_path: Text,
    pub bosses: Many<Boss>,
    pub spawns: Many<Spawn>,
    pub extracts: Many<Exit>,
    pub transits: Many<Exit>,
    pub locks: Many<Lock>,
    pub hazards: Many<Area>,
    pub artillery: Option<Artillery>,
    pub loot_containers: Many<Container>,
    pub loot_loose: Many<Loose>,
    pub switches: Many<Switch>,
    pub stationary_weapons: Many<Gun>,
    pub btr_stops: Many<Stop>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Boss {
    pub mob: String,
    pub spawn_chance: f32,
    pub spawn_locations: Many<BossSpot>,
    pub escorts: Many<Escort>,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BossSpot {
    pub spawn_key: String,
    pub chance: f32,
    pub positions: Many<Spot>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Escort {
    pub mob: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spawn {
    pub position: Spot,
    #[serde(default)]
    pub sides: Vec<String>,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub zone_name: Text,
}
/// Wyjście ma nazwę i stronę, a przejście na inną mapę sam opis.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exit {
    pub position: Spot,
    #[serde(default)]
    pub name: Text,
    #[serde(default)]
    pub description: Text,
    #[serde(default)]
    pub faction: Text,
    #[serde(default)]
    pub transfer_item: Option<Pay>,
}
#[derive(Deserialize)]
pub struct Pay {
    pub item: String,
    #[serde(default)]
    pub count: f64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lock {
    pub position: Spot,
    #[serde(default)]
    pub key: Text,
    #[serde(default)]
    pub lock_type: String,
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Artillery {
    pub zones: Many<Area>,
}
/// Pole minowe, strefa questa i każde inne miejsce z obrysem.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Area {
    pub position: Spot,
    #[serde(default)]
    pub map: Text,
    #[serde(default)]
    pub hazard_type: String,
    #[serde(default)]
    pub outline: Many<Spot2>,
    #[serde(default)]
    pub top: Option<f32>,
    #[serde(default)]
    pub bottom: Option<f32>,
    /// Literówka z danych tarkov.dev.
    #[serde(default)]
    pub botom: Option<f32>,
}
#[derive(Deserialize)]
pub struct Spot2 {
    pub x: f32,
    pub z: f32,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Container {
    pub position: Spot,
    pub loot_container: String,
}
#[derive(Deserialize)]
pub struct Loose {
    pub position: Spot,
    pub items: Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Switch {
    pub id: String,
    pub position: Spot,
    #[serde(default)]
    pub name: Text,
    /// `false`, gdy nic nie trzeba włączyć wcześniej.
    #[serde(default)]
    pub activated_by: serde_json::Value,
    #[serde(default)]
    pub activates: Many<Turn>,
}
#[derive(Deserialize)]
pub struct Turn {
    pub switch: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gun {
    pub position: Spot,
    pub stationary_weapon: String,
}
#[derive(Deserialize)]
pub struct Stop {
    pub name: Text,
    #[serde(flatten)]
    pub at: Spot,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Tasks {
    pub tasks: Many<Task>,
    pub quest_items: Many<Item>,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub name: Text,
    pub trader: Text,
    pub faction_name: Text,
    pub wiki_link: Text,
    pub min_player_level: Option<u8>,
    pub task_requirements: Many<Requirement>,
    pub objectives: Many<Objective>,
}
#[derive(Deserialize)]
pub struct Requirement {
    pub task: String,
    #[serde(default)]
    pub status: Vec<String>,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Objective {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub description: Text,
    pub optional: bool,
    pub count: Option<f64>,
    pub maps: Option<Vec<String>>,
    pub zones: Many<Area>,
    pub possible_locations: Many<Location>,
    pub required_keys: Many<Vec<String>>,
    pub items: Option<Vec<String>>,
    pub quest_item: Text,
    pub marker_item: Text,
    pub use_any: Option<Vec<String>>,
    pub found_in_raid: Option<bool>,
    pub target_names: Option<Vec<String>>,
    pub exit_name: Text,
}
#[derive(Deserialize)]
pub struct Location {
    pub map: String,
    #[serde(default)]
    pub positions: Many<Spot>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Items {
    pub items: Many<Item>,
    pub handbook_categories: Many<Category>,
    pub flea_market: Flea,
    pub player_levels: Many<PlayerLevel>,
}
#[derive(Deserialize)]
pub struct PlayerLevel {
    /// Doświadczenie potrzebne, żeby wejść na ten poziom z poprzedniego.
    pub exp: u32,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Flea {
    pub enabled: bool,
    pub min_player_level: u8,
    pub sell_offer_fee_rate: f64,
    pub sell_requirement_fee_rate: f64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    #[serde(default)]
    pub width: Option<u8>,
    #[serde(default)]
    pub height: Option<u8>,
    #[serde(default)]
    pub handbook_categories: Option<Vec<String>>,
    #[serde(default)]
    pub types: Vec<String>,
    #[serde(default)]
    pub base_price: Option<f64>,
    #[serde(default)]
    pub avg24h_price: Option<f64>,
    #[serde(default)]
    pub last_low_price: Option<f64>,
    #[serde(default)]
    pub min_level_for_flea: Option<u8>,
    #[serde(default)]
    pub stack_max_size: Option<u32>,
    #[serde(default)]
    pub sell_to_trader: Many<Offer>,
    #[serde(default)]
    pub contains_items: Many<Inside>,
    #[serde(default)]
    pub properties: Option<Properties>,
}
/// Co jest w środku, na przykład naboje w paczce.
#[derive(Deserialize)]
pub struct Inside {
    pub item: String,
    pub count: u32,
}
#[derive(Deserialize)]
pub struct Offer {
    pub trader: String,
    #[serde(rename = "priceRUB")]
    pub price: f64,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Properties {
    /// Zwykły zestaw części broni.
    pub default_preset: Option<String>,
    /// Broń albo pancerz, z którego powstał ten zestaw.
    pub base_item: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub name: String,
    pub normalized_name: String,
    #[serde(default)]
    pub parent: Text,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Trader {
    pub id: String,
    pub levels: Many<Loyalty>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Loyalty {
    pub level: u8,
    pub pay_rate: f64,
}

/// Profil gracza zapisany przez tarkov.dev.
#[derive(Deserialize)]
pub struct Player {
    pub info: PlayerInfo,
    pub updated: i64,
}
#[derive(Deserialize)]
pub struct PlayerInfo {
    pub nickname: String,
    pub side: String,
    pub experience: u32,
}

// --- opis map z repozytorium tarkov-dev ---

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Group {
    pub normalized_name: String,
    pub maps: Many<Drawn>,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Drawn {
    pub projection: String,
    pub coordinate_rotation: Option<f32>,
    pub bounds: Option<Rect>,
    pub svg_bounds: Option<Rect>,
    pub svg_path: Text,
    pub svg_layer: Text,
    pub layer_label: Text,
    pub height_range: Option<Vec<f32>>,
    pub tile_path: Text,
    pub tile_size: Option<f32>,
    pub transform: Option<[f32; 4]>,
    pub min_zoom: Option<u8>,
    pub max_zoom: Option<u8>,
    pub layers: Many<Level>,
    pub labels: Many<Sign>,
    pub author: Text,
    pub alt_maps: Option<Vec<String>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Level {
    pub name: String,
    #[serde(default)]
    pub svg_layer: Text,
    #[serde(default)]
    pub tile_path: Text,
    #[serde(default)]
    pub extents: Many<crate::data::pack::Extent>,
}
#[derive(Deserialize)]
pub struct Sign {
    pub position: [f32; 2],
    pub text: String,
    #[serde(default)]
    pub size: Option<f32>,
}
