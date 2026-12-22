// Czego wymagają wyjścia i przejścia. Tarkov.dev podaje tylko zapłatę (V-Ex, tajne wyjścia), reszta to fakty z wiki gry,
// spisane własnymi słowami w grudniu 2026. Klucz to mapa i wewnętrzna nazwa wyjścia z danych tarkov.dev.

#[derive(Default)]
pub struct Rule {
    /// Przedmioty: z każdej listy wystarczy jeden.
    pub need: &'static [&'static [&'static str]],
    /// Co zrobić, po kolei.
    pub steps: &'static [&'static str],
    /// O czym pamiętać.
    pub note: &'static str,
}

const GREEN_FLARE: &[&str] = &["6217726288ed9f0845317459", "62389aaba63f32501b1b444f"];
const RED_REBEL: &[&str] = &["5c0126f40db834002a125382"];
const PARACORD: &[&str] = &["5c12688486f77426843c7d32"];
const FACTORY_KEY: &[&str] = &["5448ba0b4bdc2d02308b456c"];
const LABS_CARD: &[&str] = &["5c94bbff86f7747ee735c08f"];
const REPAIR_KIT: &[&str] = &["6a8c4c7999baf8bd5802f7fe"];

pub fn exit_rule(map: &str, name: &str) -> Rule {
    let note = |note| Rule { note, ..Default::default() };
    let steps = |steps| Rule { steps, ..Default::default() };
    let flare = Rule { need: &[GREEN_FLARE], note: "Stand in the extract zone and fire the flare high into the sky. One is enough for a group.", steps: &[] };
    let climb = Rule { need: &[RED_REBEL, PARACORD], note: "You can't wear body armor.", steps: &[] };
    let coop = note("A PMC and a Scav have to extract together.");
    let lit = note("Open only while green flares burn here.");
    let no_bag = note("You can't wear a backpack.");
    let car4 = note("Every player pays. It fits up to 4 players, and the price depends on your Scav karma.");
    match (map, name) {
        ("customs", "ex_customs_pmc_flare") => flare,
        ("customs", "ex_customs_coop_boiler") => coop,
        ("customs", "ex_customs_pmc_auto") => car4,
        ("customs", "ex_customs_pmc_gasstation") => note("Open only while green flares burn here. The extract is in the basement."),
        ("customs", "ex_customs_pmc_zb1013") => Rule {
            need: &[&["6aa2f6565d82e97ee9076820"]],
            steps: &["Pull the lever in warehouse 4, next to the cranes.", "Unlock the extract door with the key."],
            note: "",
        },
        ("factory", "Cellars" | "Gate m") => Rule { need: &[FACTORY_KEY], ..Default::default() },
        ("ground-zero", "Sniper_exit") => Rule {
            need: &[GREEN_FLARE],
            note: "Stand in the extract zone and fire the flare high into the sky. One is enough for a group. One always lies next to the dead Scav by the yellow bus.",
            steps: &[],
        },
        ("ground-zero", "Scav_coop_exit" | "Exit_E10_coop") => coop,
        ("ground-zero", "Sandbox_VExit") => car4,
        ("icebreaker", "Heli") => flare,
        ("interchange", "ex_interchange_pmc_sniper") => flare,
        ("interchange", "ex_interchange_coop_basement") => coop,
        ("interchange", "ex_interchange_pmc_auto") => car4,
        ("interchange", "ex_interchange_pmc_saferoom") => Rule {
            need: &[&["5e42c81886f7742a01529f57"]],
            steps: &[
                "Turn on the power at the Power Station.",
                "Flush the urinal in the Burger Spot restaurant.",
                "Swipe the keycard in the reader that opens up.",
                "Close the door from the inside with the button next to it.",
            ],
            note: "Works once per raid.",
        },
        ("lighthouse", "EXFIL_Train") => note("The train arrives with 20 to 15 minutes left in the raid and stays for 7 minutes."),
        ("lighthouse", "Alpinist_light") => climb,
        ("lighthouse", "tunnel_shared") => note("A PMC and a Scav have to extract together. The extract is in the room on the left, right after the tunnel entrance."),
        ("reserve", "EXFIL_Train") => note("The train arrives with 16 to 12 minutes left in the raid and stays for 7 minutes."),
        ("reserve", "Alpinist") => climb,
        ("reserve", "EXFIL_vent") => no_bag,
        ("reserve", "EXFIL_ScavCooperation") => coop,
        ("reserve", "EXFIL_Bunker") => steps(&["Pull the lever in the shed west of the White Pawn barracks.", "Leave within 4 minutes, then the door closes."]),
        ("reserve", "EXFIL_Bunker_D2") => steps(&["Turn on the power with the lever in the underground bunker.", "Press the button on the wall next to the sliding door."]),
        ("shoreline", "RedRebel_alp") => climb,
        ("shoreline", "Smugglers_Trail_coop") => coop,
        ("shoreline", "Pier Boat") => lit,
        ("shoreline", "Shorl_V-Ex") => note("Every player pays. It fits up to 5 players, and the price depends on your Scav karma."),
        ("streets-of-tarkov", "E9_sniper") => flare,
        ("streets-of-tarkov", "E8_yard") => lit,
        ("streets-of-tarkov", "E7_car") => car4,
        ("streets-of-tarkov", "Exit_E10_coop") => coop,
        ("the-lab", "lab_Vent") => no_bag,
        ("the-lab", "lab_Elevator_Cargo") => steps(&["Turn on the power in the basement, in room G1.", "Call the elevator."]),
        ("the-lab", "lab_Elevator_Main") => steps(&["Turn on the power in the basement, opposite room R4.", "Call the elevator."]),
        ("the-lab", "lab_Elevator_Med") => steps(&["Turn on the power in the basement, in room G6.", "Call the elevator."]),
        ("the-lab", "lab_Hangar_Gate") => note("Open the gate from booth B24, on the upper floor of the hangar."),
        ("the-lab", "lab_Parking_Gate") => note("Open the gate from room Y21 on the upper floor, next to R22."),
        ("the-lab", "lab_Under_Storage_Collector") => note("Drain the water first with the switch in room B1 in the basement. It takes about 80 seconds."),
        ("the-labyrinth", "labir_exit") => note("Opens 15 minutes after the raid starts."),
        ("woods", "wood_sniper_exit") => flare,
        ("woods", "Factory Gate") => coop,
        ("woods", "ZB-014") => Rule { need: &[&["591afe0186f77431bd616a11"]], ..lit },
        ("woods", "ZB-016" | "RUAF Gate") => lit,
        ("woods", "South V-Ex") => car4,
        _ => Rule::default(),
    }
}

pub fn transit_rule(map: &str, name: &str) -> Rule {
    let labs = Rule { need: &[LABS_CARD], note: "Opens one minute after the raid starts. Every player needs their own keycard.", steps: &[] };
    let boreas = Rule {
        need: &[REPAIR_KIT],
        note: "Opens one minute after the raid starts. Up to 3 players, each with their own kit. The Boreas story chapter unlocks it.",
        steps: &[],
    };
    match (map, name) {
        ("factory", "FAC_TRANSIT_14_DESC") | ("streets-of-tarkov", "STR_TRANSIT_5_DESC") => labs,
        ("lighthouse", "tr_lighthouse_icebreaker_DESC") | ("shoreline", "SHO_TRANSIT_51_DESC") => boreas,
        ("shoreline", "SHO_TRANSIT_43_DESC") => Rule {
            need: &[&["679b9819a2f2dd4da9023512"], &["679b9716597ba2ed120c3d3f"]],
            note: "Opens one minute after the raid starts. Every player needs their own keycard. The key opens the way through the basement of the resort's west wing.",
            steps: &[],
        },
        ("shoreline", "SHO_TRANSIT_25_DESC") => Rule {
            need: &[&["67c04dac9320f644db06f45c", "68f213f8ea61d1803707cf7a"]],
            note: "Opens one minute after the raid starts. Only between 21:00 and 6:00. The modified keycard from the story works too.",
            steps: &[],
        },
        _ => Rule { note: "Opens one minute after the raid starts.", ..Default::default() },
    }
}
