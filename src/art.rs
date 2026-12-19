//! Every picture of the interface: icons and mascots made with the ChatGPT image generator (see THIRD_PARTY.md), as
//! small WebPs with a transparent background. They are decoded the first time they are drawn.
pub(crate) fn bytes(name: &str) -> &'static [u8] {
    macro_rules! pics { ($($n:literal),* $(,)?) => { match name { $($n => include_bytes!(concat!("../assets/art/", $n, ".webp")),)* _ => &[] } } }
    pics!(
        "analyse", "daily", "editor", "g-blind", "g-change", "g-check", "g-crash", "g-legal", "g-mates", "g-memory", "g-mines", "g-pairs", "g-queens",
        "g-trail", "games", "home", "image", "l-endgames", "l-mates", "l-openings", "l-tactics", "learn", "online", "play", "puzzles", "s-board",
        "s-engines", "s-hints", "s-language", "s-opponent", "s-sound", "s-updates", "settings", "trophy", "mark", "icon", "m-normal", "m-feliz", "m-feliz-fx",
        "m-pensa", "m-pensa-fx", "m-ideia", "m-ideia-fx", "m-computador", "m-festa", "m-festa-fx", "m-surpresa", "m-surpresa-fx", "m-tonto",
        "m-tonto-fx", "m-calmo", "p-normal", "p-feliz", "p-feliz-fx", "p-pensa", "p-pensa-fx", "p-ideia", "p-ideia-fx", "p-serio", "p-explica",
        "p-surpresa", "p-surpresa-fx", "p-truque", "p-truque-fx", "p-festa", "p-festa-fx",
    )
}
