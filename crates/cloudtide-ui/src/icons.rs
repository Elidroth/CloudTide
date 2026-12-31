//! Stroke icons on a 24x24 grid, drawn white and tinted where they are used.
pub struct Icon(pub &'static str, pub &'static [u8]);

macro_rules! icons {
    ($($name:ident $svg:literal)*) => {
        $(pub const $name: Icon = Icon(
            concat!("bytes://", stringify!($name), ".svg"),
            concat!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">"##, $svg, "</svg>").as_bytes(),
        );)*
    };
}

icons! {
    ACTIVITY r#"<path d="M3 12h4l3-8 4 16 3-8h4"/>"#
    GEAR r#"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>"#
    PLUS r#"<path d="M12 5v14M5 12h14"/>"#
    FILE r#"<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v4h4"/>"#
    FILE_ON r#"<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v4h4"/><path d="M9 14l2 2 4-4"/>"#
    FOLDER r#"<path d="M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2h8.5A1.5 1.5 0 0 1 21 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z"/>"#
    CHEV_R r#"<path d="M9 6l6 6-6 6"/>"#
    FOLDER_ON r#"<path d="M3 6.5A1.5 1.5 0 0 1 4.5 5H9l2 2h8.5A1.5 1.5 0 0 1 21 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z"/><path d="M9 13l2 2 4-4"/>"#
    CLOUD r#"<path d="M7 18h10a4 4 0 0 0 .6-7.95A6 6 0 0 0 6.1 9.2 4.5 4.5 0 0 0 7 18z"/>"#
    USER r#"<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>"#
    SYNC r#"<path d="M20 11a8 8 0 0 0-14.3-4.9L4 8"/><path d="M4 4v4h4"/><path d="M4 13a8 8 0 0 0 14.3 4.9L20 16"/><path d="M20 20v-4h-4"/>"#
    PAUSE r#"<path d="M9 5v14M15 5v14"/>"#
    TRASH r#"<path d="M4 7h16"/><path d="M9 7V4h6v3"/><path d="M6 7l1 13h10l1-13"/>"#
    MONITOR r#"<rect x="3" y="4" width="18" height="12" rx="1.5"/><path d="M8 20h8M12 16v4"/>"#
    OFF r#"<circle cx="12" cy="12" r="8"/><path d="M6.5 6.5l11 11"/>"#
    DOWNLOAD r#"<path d="M12 4v11"/><path d="M7 10l5 5 5-5"/><path d="M5 20h14"/>"#
    PLAY r#"<path d="M7 5l12 7-12 7z"/>"#
    OPEN r#"<path d="M14 4h6v6"/><path d="M20 4l-9 9"/><path d="M19 14v5H5V5h5"/>"#
    LOGOUT r#"<path d="M15 4h4v16h-4"/><path d="M10 8l-4 4 4 4"/><path d="M6 12h10"/>"#
    SPEED r#"<path d="M4 18a8 8 0 1 1 16 0"/><path d="M12 18l4-6"/>"#
    CLOCK r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>"#
    PALETTE r#"<circle cx="12" cy="12" r="9"/><circle cx="8" cy="10" r="1.2"/><circle cx="12" cy="7.5" r="1.2"/><circle cx="16" cy="10" r="1.2"/>"#
    BRIEFCASE r#"<rect x="3" y="7" width="18" height="13" rx="2"/><path d="M8 7V5a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/><path d="M3 13h18"/>"#
    MINIMIZE r#"<path d="M6 12h12"/>"#
    MAXIMIZE r#"<rect x="5" y="5" width="14" height="14" rx="1.5"/>"#
    RESTORE r#"<rect x="5" y="8" width="11" height="11" rx="1.5"/><path d="M8 8V5h11v11h-3"/>"#
    CLOSE r#"<path d="M6 6l12 12M18 6L6 18"/>"#
    STAR r#"<path d="M12 3l2.7 5.6 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.9 1-6.1-4.4-4.3 6.1-.9z"/>"#
    BUG r#"<rect x="8" y="8" width="8" height="12" rx="4"/><path d="M9 8a3 3 0 0 1 6 0M4 12h4M16 12h4M5 7l3 2M19 7l-3 2M5 18l3-2M19 18l-3-2M12 12v8"/>"#
    BULB r#"<path d="M9 18h6M10 21h4"/><path d="M12 3a6 6 0 0 0-3.5 10.9c.6.5 1 1.2 1 2.1h5c0-.9.4-1.6 1-2.1A6 6 0 0 0 12 3z"/>"#
    QUESTION r#"<circle cx="12" cy="12" r="9"/><path d="M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .9-1 1.6V14M12 17.5v.01"/>"#
    COFFEE r#"<path d="M4 9h12v5a5 5 0 0 1-5 5H9a5 5 0 0 1-5-5z"/><path d="M16 10h1.5a2.5 2.5 0 0 1 0 5H16"/><path d="M8 3c-.6 1 .6 2 0 3M12 3c-.6 1 .6 2 0 3"/><path d="M3 21h14"/>"#
    APPLE r#"<path d="M16 3c-1.5.2-3 1.4-3 3 1.5 0 3-1.2 3-3z"/><path d="M12.5 8c-1-.5-2.5-1-4-.5C6 8.3 5 11 5.5 14c.5 3 2.5 6 4 6 1 0 1.5-.5 2.5-.5s1.5.5 2.5.5c1.5 0 3.5-3 4-6-2-.8-2.5-4-.5-5.5-1-1.2-2.5-1.5-3.5-1z"/>"#
    CHEV_L r#"<path d="M15 6l-6 6 6 6"/>"#
    CHEV_D r#"<path d="M6 9l6 6 6-6"/>"#
    SHRINK r#"<path d="M10 20v-6H4"/><path d="M4 20l7-7"/><path d="M14 4v6h6"/><path d="M20 4l-7 7"/>"#
    DONE r#"<path d="M5 13l4.500 4.500L19 7"/>"#
}
