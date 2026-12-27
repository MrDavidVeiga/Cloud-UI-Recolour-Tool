// Colour presets, replacement maps and Colour_Selections.txt handling.
// Ported from gui.py (default_colours, colour_extractor) and utils.py
// (parse_colour_selections, infer_preset, recolour_files, invert_hex,
// hex_to_rgb_string).

use std::borrow::Cow;
use std::collections::BTreeMap;

pub const PRESETS: [&str; 3] = ["Light", "Colourful", "Dark"];

pub const COLOUR_KEYS: [&str; 13] = [
    "Main Font",
    "Darkest Accent",
    "Dark Accent",
    "Main Accent",
    "Light Accent",
    "Background Light",
    "Background Dark",
    "HUD Background 1",
    "HUD Background 2",
    "HUD Accent Light",
    "HUD Accent Dark",
    "Loading Bar",
    "Needs Bar Background",
];

pub fn default_colours() -> BTreeMap<&'static str, BTreeMap<&'static str, &'static str>> {
    let mut map = BTreeMap::new();
    let mut add =
        |key: &'static str, light: &'static str, colourful: &'static str, dark: &'static str| {
            let mut presets = BTreeMap::new();
            presets.insert("Light", light);
            presets.insert("Colourful", colourful);
            presets.insert("Dark", dark);
            map.insert(key, presets);
        };
    // The base preset replicated in three modes: Dark is the
    // PrismUI Green Dark palette exactly (green accents), and
    // Light/Colourful are that same structure with the original
    // Cloud UI Light/Colourful colours in place of the green ones
    // (lilac accents). These static values are exact; no shade
    // generation overwrites them when a mode is applied. Main Font
    // is #545354 in Light/Colourful (no #141414 inverse) and
    // #ebebeb in Dark (whose inverse is #141414). The original
    // MISC values (#cccccc Light, #c398ff Colourful, #111111 Dark)
    // have no control; former-MISC sources follow HUD Background 1.
    add("Main Font", "#545354", "#545354", "#ebebeb");
    add("Darkest Accent", "#b179ff", "#b179ff", "#435c17");
    add("Dark Accent", "#c398ff", "#c398ff", "#618422");
    add("Main Accent", "#dbb6ff", "#d4b6ff", "#7fad2d");
    add("Light Accent", "#e7d6ff", "#e7d6ff", "#9acd3f");
    add("Background Light", "#e7d6ff", "#e7d6ff", "#333333");
    add("Background Dark", "#d4b6ff", "#d4b6ff", "#333333");
    add("HUD Background 1", "#f2f2f2", "#c398ff", "#111111");
    add("HUD Background 2", "#f9f9f9", "#e7d6ff", "#222222");
    add("HUD Accent Light", "#ffffff", "#f7f0ff", "#171717");
    add("HUD Accent Dark", "#b3b3b3", "#c398ff", "#444444");
    // Loading Bar defaults to the Main Accent of each mode.
    add("Loading Bar", "#dbb6ff", "#d4b6ff", "#7fad2d");
    // Needs Bar Background is white in every mode until the user
    // picks another colour; older palettes without the key mean
    // white too (see the replacement maps below).
    add("Needs Bar Background", "#ffffff", "#ffffff", "#ffffff");
    add("Opacity", "0.75", "0.80", "1");
    map
}

pub fn hex_to_rgb_string(hex_color: &str) -> String {
    let h = hex_color.trim_start_matches('#');
    let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0);
    let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0);
    let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(0);
    format!("rgb({r},{g},{b})")
}

pub fn invert_hex(hex_color: &str) -> String {
    let h = hex_color.trim_start_matches('#');
    let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(0);
    let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(0);
    let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(0);
    format!("#{:02x}{:02x}{:02x}", 255 - r, 255 - g, 255 - b)
}

/// Stronger (darker) shade of a colour, used for the Light/Colourful
/// analogue of Green Dark's brightened glyph/text states: in Dark a
/// regular #ebebeb glyph brightens to #ffffff on hover and darkens
/// to #141414 when pressed on the Light Accent fill. On a light
/// palette white would vanish on that fill, so both states instead
/// strengthen Main Font toward black, keeping the state distinction
/// and the contrast.
fn darken_hex(hex_color: &str, factor: f64) -> String {
    let h = hex_color.trim_start_matches('#');
    if h.len() != 6 {
        return hex_color.to_string();
    }
    let channel = |i: usize| {
        let v = u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0) as f64;
        (v * factor).round().clamp(0.0, 255.0) as u8
    };
    format!("#{:02x}{:02x}{:02x}", channel(0), channel(2), channel(4))
}

/// Relative luminance of a hex colour. Gallery palettes such as
/// Ocean and Forest sit on the Colourful base but carry a near-white
/// Main Font on dark surfaces; their glyph/text states must follow
/// the Dark logic (hover white, pressed inverse) or the strengthened
/// near-white font vanishes on the Light Accent fill. The deciding
/// factor is the font colour itself, not only the mode.
fn is_light_colour(hex_color: &str) -> bool {
    let h = hex_color.trim_start_matches('#');
    if h.len() != 6 {
        return false;
    }
    let channel = |i: usize| {
        let v = u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0) as f64 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4) > 0.35
}


/// Relative luminance of a hex colour (WCAG), mirroring
/// relativeLuminance in colours.js.
fn relative_luminance(hex_color: &str) -> f64 {
    let h = hex_color.trim_start_matches('#');
    if h.len() != 6 {
        return 0.0;
    }
    let channel = |i: usize| {
        let v = u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0) as f64 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4)
}

/// WCAG contrast ratio between two hex colours, mirroring
/// contrastRatio in colours.js.
pub fn contrast_ratio(foreground: &str, background: &str) -> f64 {
    let a = relative_luminance(foreground);
    let b = relative_luminance(background);
    let (lighter, darker) = if a >= b { (a, b) } else { (b, a) };
    (lighter + 0.05) / (darker + 0.05)
}

/// The career panel title is Dark Accent, and the Runtime Palette
/// copies its colour to the shift-days weekday letters. When Dark
/// Accent nearly matches HUD Background 1 (Colourful: both
/// #c398ff) title and days vanish on the panel, so generation
/// writes those two title elements in Main Font instead; the
/// runtime then copies the legible title colour to the days with
/// no DLL change. Only a near-identical collision triggers this:
/// merely low-contrast but legible palettes (a Rose custom at
/// 1.34:1) keep their Dark Accent title. If Main Font collides
/// too, black or white wins by contrast. Mirrors colours.js.
pub const CAREER_TITLE_MIN_CONTRAST: f64 = 1.25;

pub fn career_title_colour(colours: &BTreeMap<String, String>) -> String {
    let get = |key: &str| colours.get(key).cloned().unwrap_or_default();
    let dark_accent = get("Dark Accent");
    let background = get("HUD Background 1");
    let main_font = get("Main Font");
    if contrast_ratio(&dark_accent, &background) >= CAREER_TITLE_MIN_CONTRAST {
        return dark_accent;
    }
    if contrast_ratio(&main_font, &background) >= CAREER_TITLE_MIN_CONTRAST {
        return main_font;
    }
    if contrast_ratio("#000000", &background) >= contrast_ratio("#ffffff", &background) {
        "#000000".to_string()
    } else {
        "#ffffff".to_string()
    }
}

/// ControlIDs of the two career title Text elements in
/// HUDCareerPanel%%+LAYO.layout: ActiveCareerPanel (mTitleText)
/// and CareerPanel (mCurrentJobText), the elements the Runtime
/// Palette reads for the weekday letter colour.
const CAREER_TITLE_CONTROL_IDS: [&str; 2] = ["0x06525f03", "0x09190b14"];

/// Rewrite only the two career title TextColor values in a
/// recoloured HUDCareerPanel layout to `colour` (alpha byte kept).
/// Every other Dark Accent element keeps the generic mapping.
pub fn apply_career_title_colour(text: &str, colour: &str) -> String {
    let rgb = colour.trim_start_matches('#').to_ascii_lowercase();
    if rgb.len() != 6 {
        return text.to_string();
    }
    let lower = text.to_ascii_lowercase();
    let mut out = text.to_string();
    // Rewrite from the last title backwards so earlier offsets in
    // `lower` stay valid while `out` changes length-neutrally.
    let mut starts: Vec<usize> = CAREER_TITLE_CONTROL_IDS
        .iter()
        .filter_map(|id| lower.find(&format!("value=\"{id}\"")))
        .collect();
    starts.sort_unstable_by(|a, b| b.cmp(a));
    for start in starts {
        let Some(prop_rel) = lower[start..].find("name=\"textcolor\"") else {
            continue;
        };
        let prop = start + prop_rel;
        let Some(value_rel) = lower[prop..].find("value=\"0x") else {
            continue;
        };
        let value_start = prop + value_rel + "value=\"0x".len();
        // value is 0xAARRGGBB: keep the alpha byte, replace RGB.
        if value_start + 8 <= out.len() {
            out.replace_range(value_start + 2..value_start + 8, &rgb);
        }
    }
    out
}

/// One replacement: (source pattern, replacement, require non-digit after match).
pub type Replacement = (String, String, bool);

fn rep(pattern: &str, value: &str) -> Replacement {
    (pattern.to_string(), value.to_string(), false)
}

/// SVG replacements. Source colours are the ones used in the current
/// Base UI: a dark interface with a green accent scale. The greys are
/// standardised across roles (e.g. #444444 is the static button colour),
/// so they intentionally change in block. Background Light elements were
/// recoded to #353535 in the Base UI so they can be told apart from
/// Background Dark (#333333). The former MISC elements were restored
/// to their original #111111, so they share the HUD Background 1
/// source colour; residual former-MISC sources (#5c5c5c, #cccccc,
/// #e6e6e6) in original or Patches files follow HUD Background 1 too.
/// #ebebeb is the Main Font colour in the SVGs, so it
/// converts to the chosen Main Font (#545354 in Light/Colourful).
pub fn replacements_svg(preset: &str, colours: &BTreeMap<String, String>) -> Vec<Replacement> {
    let get = |key: &str| colours.get(key).cloned().unwrap_or_default();
    // Palettes saved before this control existed have no Needs Bar
    // Background entry; they mean the white default, never an
    // empty replacement.
    let needs_bar_background = colours
        .get("Needs Bar Background")
        .filter(|value| is_valid_hex(value))
        .cloned()
        .unwrap_or_else(|| "#ffffff".to_string());
    let opacity = get("Opacity");
    // Pie-menu highlighted text (#141414, inverse of the Dark Main
    // Font) follows the layout logic in the atlases too.
    let pie = if preset == "Dark" || is_light_colour(&get("Main Font")) {
        invert_hex(&get("Main Font"))
    } else {
        get("Main Font")
    };
    vec![
        rep("#435c17", &get("Darkest Accent")),
        rep("#ff5599", &get("Darkest Accent")), // residual original accent
        rep("#618422", &get("Dark Accent")),
        rep("#ff80b2", &get("Dark Accent")), // residual flood colour
        rep("#ff6699", &get("Dark Accent")), // residual Edit Town pink
        rep("rgb(255,102,153)", &hex_to_rgb_string(&get("Dark Accent"))),
        rep("rgb(255,128,178)", &hex_to_rgb_string(&get("Dark Accent"))),
        rep("#7fad2d", &get("Main Accent")),
        rep("rgb(127,173,45)", &hex_to_rgb_string(&get("Main Accent"))),
        rep("#ffaacc", &get("Main Accent")), // residual original accent
        rep("rgb(255,170,204)", &hex_to_rgb_string(&get("Main Accent"))),
        rep("#9acd3f", &get("Light Accent")),
        rep("rgb(154,205,63)", &hex_to_rgb_string(&get("Light Accent"))),
        rep("#ffd5e5", &get("Light Accent")), // residual original accent
        rep("#353535", &get("Background Light")),
        rep("#333333", &get("Background Dark")),
        rep("rgb(51,51,51)", &hex_to_rgb_string(&get("Background Dark"))),
        rep("#111111", &get("HUD Background 1")),
        rep("#222222", &get("HUD Background 2")),
        rep(
            "rgb(34,34,34)",
            &hex_to_rgb_string(&get("HUD Background 2")),
        ),
        rep("#171717", &get("HUD Accent Light")),
        rep(
            "rgb(23,23,23)",
            &hex_to_rgb_string(&get("HUD Accent Light")),
        ),
        // Near-identical variants in a few atlases (e.g. the dotted
        // grip in HUDRelationshipsPanel) follow the same control.
        rep("#181818", &get("HUD Accent Light")),
        rep(
            "rgb(24,24,24)",
            &hex_to_rgb_string(&get("HUD Accent Light")),
        ),
        rep("#191919", &get("HUD Accent Light")),
        rep(
            "rgb(25,25,25)",
            &hex_to_rgb_string(&get("HUD Accent Light")),
        ),
        rep("#444444", &get("HUD Accent Dark")), // static buttons
        rep("rgb(68,68,68)", &hex_to_rgb_string(&get("HUD Accent Dark"))),
        // Near-colours of the Green Dark roles found in the full
        // SVG/LAYO audit: they carry the same role as the exact
        // source colour beside them, so they follow the same control
        // instead of staying Green Dark grey/near-white in Light and
        // Colourful.
        rep("#404040", &get("HUD Accent Dark")),
        rep("rgb(64,64,64)", &hex_to_rgb_string(&get("HUD Accent Dark"))),
        rep("#cac9c9", &get("HUD Accent Dark")), // disabled-state grey
        // Full Base UI colour sweep: near-role sources that carried
        // a palette role but were not identified, so they stayed
        // Green Dark grey/near-white in Light, Colourful and Rose.
        // #fcfcfc is the tick/cross glyph white (labelled progress-
        // meter artwork is protected below and stays near-white);
        // #b3b3b3/#f9f9f9/#999999/#808080/#ececec are the original
        // HUD Accent Dark / HUD Background 2 sources, now mapped in
        // every file instead of only original-detected ones (white
        // itself stays original-only: it is artwork/no-tint in
        // David's files). #7fae2d is a Main Accent typo beside
        // #7fad2d strokes. The grey flood colours are shadow/glow
        // greys beside the #444444 static-button role.
        rep("#fcfcfc", &get("Main Font")),
        rep("rgb(252,252,252)", &hex_to_rgb_string(&get("Main Font"))),
        rep("#b3b3b3", &get("HUD Accent Dark")),
        rep(
            "rgb(179,179,179)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep("#f9f9f9", &get("HUD Background 2")),
        rep("#999999", &get("HUD Accent Dark")),
        rep("#808080", &get("HUD Accent Dark")),
        rep("#ececec", &get("HUD Accent Dark")),
        rep("#7fae2d", &get("Main Accent")),
        rep("#121212", &get("HUD Background 1")),
        rep("#101010", &get("HUD Background 1")),
        rep("#151515", &get("HUD Accent Light")),
        rep("#919191", &get("HUD Accent Dark")), // deselected duochrome grey
        rep("#585858", &get("Main Accent")),     // pie-menu hover fill
        rep("#595959", &get("Main Accent")),
        rep(
            "rgb(151,151,151)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep(
            "rgb(191,191,191)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep(
            "rgb(201,201,201)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep("rgb(62,62,62)", &hex_to_rgb_string(&get("HUD Accent Dark"))),
        // #666666 is an icon/border grey beside #444444 in every
        // SVG context (Options icon dot, notification border), never
        // text, so it follows HUD Accent Dark instead of brightening
        // to the Main Font in Dark.
        rep("#666666", &get("HUD Accent Dark")),
        rep(
            "rgb(102,102,102)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        // Second heavy sweep: remaining role greys beside the
        // #444444 static-button colour and grey flood/shadow colours
        // that stayed Green Dark grey in Light/Colourful/Rose.
        rep("#4d4d4d", &get("HUD Accent Dark")),
        rep("#575757", &get("HUD Accent Dark")),
        rep("#3d3d3d", &get("HUD Accent Dark")),
        rep("#414141", &get("HUD Accent Dark")),
        rep("#9b9b9b", &get("HUD Accent Dark")),
        rep("#e8e8e8", &get("Main Font")), // progress-meter near-white
        rep("rgb(89,87,87)", &hex_to_rgb_string(&get("HUD Accent Dark"))),
        rep(
            "rgb(101,101,101)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep(
            "rgb(104,102,102)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep(
            "rgb(122,122,122)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep(
            "rgb(121,118,118)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep(
            "rgb(163,163,163)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        // Semantic audit: exact rgb() forms of the disabled grey
        // #cac9c9 and the equivalent duochrome secondary greys were
        // not identified (only the hex form was), so those floods
        // stayed grey in every palette. Near-accent typos and stray
        // plumbob facets beside their exact role colours follow the
        // same accent role.
        rep(
            "rgb(202,201,201)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep("#c9c9c9", &get("HUD Accent Dark")), // hex form of rgb(201,201,201)
        rep(
            "rgb(197,197,197)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep(
            "rgb(164,164,164)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep(
            "rgb(169,167,167)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep(
            "rgb(132,132,132)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep("#97c93d", &get("Light Accent")), // pressed Sell stroke typo
        rep("#80aa2b", &get("Main Accent")),  // InGameWall panel stroke typo
        rep("#3c4f1a", &get("Darkest Accent")), // stray plumbob facet
        rep("#536e22", &get("Dark Accent")),  // stray plumbob facet
        rep("#5b7c20", &get("Dark Accent")),  // stray plumbob facet
        rep("#fffdfd", &get("HUD Accent Light")),
        rep("#fffcff", &get("HUD Accent Light")),
        rep("#faffff", &get("HUD Accent Light")),
        rep("#e5ffff", &get("Main Accent")), // hover tint near-white
        rep("#d2eaff", &get("Main Accent")), // hover tint near-white
        rep("#d8e9fc", &get("Main Font")),   // hover caption near-white
        rep("#5c5c5c", &get("HUD Background 1")), // former MISC source
        rep("#cccccc", &get("HUD Background 1")), // residual former MISC
        rep(
            "rgb(204,204,204)",
            &hex_to_rgb_string(&get("HUD Background 1")),
        ),
        rep("#ebebeb", &get("Main Font")),
        rep("rgb(235,235,235)", &hex_to_rgb_string(&get("Main Font"))),
        rep("rgb(67,92,23)", &hex_to_rgb_string(&get("Darkest Accent"))),
        rep("rgb(97,132,34)", &hex_to_rgb_string(&get("Dark Accent"))),
        rep("rgb(255,213,229)", &hex_to_rgb_string(&get("Light Accent"))),
        // Residual rgb()-form floods with no hex equivalent in the
        // map: #545354 duochrome flood is the Main Font (layout and
        // preview already treat it so; it stayed #545354 in Dark and
        // Rose), #ff74ac is a residual pink beside Dark Accent
        // #ff80b2, and #a9a8a8 is a duochrome secondary grey beside
        // the mapped #a9a7a7. rgb() form only, so embedded raster
        // pixels of the same colours are untouched.
        rep("rgb(84,83,84)", &hex_to_rgb_string(&get("Main Font"))),
        rep("rgb(255,116,172)", &hex_to_rgb_string(&get("Dark Accent"))),
        rep(
            "rgb(169,168,168)",
            &hex_to_rgb_string(&get("HUD Accent Dark")),
        ),
        rep(
            "rgb(53,53,53)",
            &hex_to_rgb_string(&get("Background Light")),
        ),
        rep("#fafafa", &get("Background Light")), // residual original
        rep("#fde7f0", &get("Background Light")), // residual original
        rep("#ebc7d0", &get("Background Dark")),  // residual original
        rep("#ffdbe9", &get("Background Dark")),  // residual original
        rep(
            "rgb(17,17,17)",
            &hex_to_rgb_string(&get("HUD Background 1")),
        ),
        rep("#f2f2f2", &get("HUD Background 1")), // residual original
        rep(
            "rgb(92,92,92)",
            &hex_to_rgb_string(&get("HUD Background 1")),
        ),
        rep("#e6e6e6", &get("HUD Background 1")), // residual original
        rep("#141414", &pie),
        rep("rgb(20,20,20)", &hex_to_rgb_string(&pie)),
        // Loading-bar placeholder (preview; harmless in atlases).
        rep("#00e5ff", &get("Loading Bar")),
        rep("rgb(0,229,255)", &hex_to_rgb_string(&get("Loading Bar"))),
        // Needs-bar background placeholder in the Base UI artwork.
        rep("#e500ff", &needs_bar_background),
        rep("rgb(229,0,255)", &hex_to_rgb_string(&needs_bar_background)),
        // Longest first with a digit boundary, otherwise 0.801 is
        // matched as 0.80/0.8 and ends up as e.g. opacity:0.8551
        (
            "opacity:0.801".to_string(),
            format!("opacity:{opacity}"),
            true,
        ),
        (
            "opacity:0.80".to_string(),
            format!("opacity:{opacity}"),
            true,
        ),
        (
            "opacity:0.75".to_string(),
            format!("opacity:{opacity}"),
            true,
        ),
        (
            "opacity:0.8".to_string(),
            format!("opacity:{opacity}"),
            true,
        ),
    ]
}

/// Preview replacements: SVG map plus #545354 -> Main Font
/// (kept preview-only, as in the Python tool).
pub fn replacements_svg_preview(
    preset: &str,
    colours: &BTreeMap<String, String>,
) -> Vec<Replacement> {
    let mut replacements = replacements_svg(preset, colours);
    let font_main = colours.get("Main Font").cloned().unwrap_or_default();
    replacements.push(rep("#545354", &font_main));
    replacements
}

pub fn replacements_layout(preset: &str, colours: &BTreeMap<String, String>) -> Vec<Replacement> {
    let get = |key: &str| colours.get(key).cloned().unwrap_or_default();
    let layout_value = |key: &str| get(key).replace('#', "0x??");
    // Missing from older palettes: white, as in replacements_svg.
    let needs_bar_background = colours
        .get("Needs Bar Background")
        .filter(|value| is_valid_hex(value))
        .map(|value| value.replace('#', "0x??"))
        .unwrap_or_else(|| "0x??ffffff".to_string());
    let font_main = get("Main Font");
    // Pie menu highlighted text: Main Font in Light/Colourful,
    // inverse of Main Font in Dark.
    let dark_logic = preset == "Dark" || is_light_colour(&font_main);
    let pie = if dark_logic {
        invert_hex(&font_main).replace('#', "0x??")
    } else {
        font_main.replace('#', "0x??")
    };
    // Bright/dark glyph-text state roles (see darken_hex). The
    // placeholder sources never occur in the Base UI; the layout
    // role sentinels restore through them. Dark keeps Green Dark
    // exactly: hover #ffffff, pressed #141414 (the pie inverse).
    let font_bright = if dark_logic {
        "0x??ffffff".to_string()
    } else {
        darken_hex(&font_main, 0.75).replace('#', "0x??")
    };
    let font_dark = if dark_logic {
        pie.clone()
    } else {
        darken_hex(&font_main, 0.75).replace('#', "0x??")
    };
    // A pressed/selected state that is itself #ebebeb (not #141414)
    // stays the Main Font in Dark, so Green Dark is exact; in
    // Light/Colourful it strengthens like the other pressed states.
    let font_dark_eb = if dark_logic {
        font_main.replace('#', "0x??")
    } else {
        darken_hex(&font_main, 0.75).replace('#', "0x??")
    };
    vec![
        rep("0x??ff5599", &layout_value("Darkest Accent")),
        rep("0x??435c17", &layout_value("Darkest Accent")),
        rep("0x??ff80b2", &layout_value("Dark Accent")),
        rep("0x??ff6699", &layout_value("Dark Accent")), // residual Edit Town pink
        rep("0x??618422", &layout_value("Dark Accent")),
        rep("0x??ffaacc", &layout_value("Main Accent")),
        rep("0x??7fad2d", &layout_value("Main Accent")),
        rep("0x??ffd5e5", &layout_value("Light Accent")),
        rep("0x??9acd3f", &layout_value("Light Accent")),
        rep("0x??545354", &layout_value("Main Font")), // text colour
        rep("0x??ebebeb", &layout_value("Main Font")),
        rep("0x??353535", &layout_value("Background Light")),
        rep("0x??333333", &layout_value("Background Dark")),
        rep("0x??faf7f9", &layout_value("HUD Background 1")), // divider colours
        rep("0x??111111", &layout_value("HUD Background 1")),
        rep("0x??222222", &layout_value("HUD Background 2")),
        rep("0x??171717", &layout_value("HUD Accent Light")),
        rep("0x??181818", &layout_value("HUD Accent Light")),
        rep("0x??191919", &layout_value("HUD Accent Light")),
        // Button caption state colour at 15% alpha (Options/Set Hours
        // radio labels, e.g. Set Lunar Phase): preserving the alpha
        // made the hover label nearly invisible on light palettes
        // such as Rose, so this state follows Main Font at full alpha.
        rep("0x26444444", &font_main.replace('#', "0xff")),
        rep("0x260a244d", &font_main.replace('#', "0xff")),
        rep("0x??444444", &layout_value("HUD Accent Dark")),
        rep("0x??cccccc", &layout_value("HUD Background 1")), // table alternate row
        rep("0x??5c5c5c", &layout_value("HUD Background 1")), // former MISC source
        rep("0x??545355", &pie),
        rep("0x??141414", &pie),
        rep("0x??404040", &layout_value("HUD Accent Dark")),
        rep("0x??cac9c9", &layout_value("HUD Accent Dark")),
        // Full layout colour sweep: grey FillColor/BackgroundFillColor
        // defaults and disabled/text greys that carried the static
        // button role but were not identified.
        rep("0x??7f7f7f", &layout_value("HUD Accent Dark")),
        rep("0x??807f7f", &layout_value("HUD Accent Dark")),
        rep("0x??909090", &layout_value("HUD Accent Dark")),
        rep("0x??878787", &layout_value("HUD Accent Dark")),
        rep("0x??676767", &layout_value("HUD Accent Dark")),
        rep("0x??7a7a7a", &layout_value("HUD Accent Dark")),
        rep("0x??585858", &layout_value("HUD Accent Dark")),
        rep("0x??b3b3b3", &layout_value("HUD Accent Dark")),
        rep("0x??fcfcfc", &layout_value("Main Font")),
        rep("0x??666666", &layout_value("Main Font")),
        rep("0x??fffdfd", &layout_value("HUD Accent Light")),
        rep("0x??fffcff", &layout_value("HUD Accent Light")),
        rep("0x??faffff", &layout_value("HUD Accent Light")),
        rep("0x??e5ffff", &layout_value("Main Accent")),
        rep("0x??d2eaff", &layout_value("Main Accent")),
        rep("0x??d8e9fc", &layout_value("Main Font")),
        // Second heavy sweep (layout): role greys and the original
        // blue glow colour beside the Dark Accent glow, which stayed
        // blue/grey in every palette.
        rep("0x??4d4d4d", &layout_value("HUD Accent Dark")),
        rep("0x??575757", &layout_value("HUD Accent Dark")),
        rep("0x??3d3d3d", &layout_value("HUD Accent Dark")),
        rep("0x??414141", &layout_value("HUD Accent Dark")),
        rep("0x??9b9b9b", &layout_value("HUD Accent Dark")),
        rep("0x??e8e8e8", &layout_value("Main Font")),
        rep("0x??7999d3", &layout_value("Dark Accent")), // original glow blue
        rep("0x??fffefe", &layout_value("HUD Accent Light")),
        rep("0x??bdbdbd", &layout_value("HUD Accent Dark")), // alternate row
        rep("0x??2f2b2b", &layout_value("HUD Background 1")), // alternate row
        rep("0x??aca899", &layout_value("HUD Accent Dark")),
        // Semantic audit: pale fill/background outliers beside the
        // near-white HUD Accent Light fills, and the grey fill
        // beside the other HUD Accent Dark fill greys.
        rep("0x??b0b0b0", &layout_value("HUD Accent Dark")),
        rep("0x??d9ebed", &layout_value("HUD Accent Light")),
        rep("0x??b9dbfc", &layout_value("HUD Accent Light")),
        rep("0x??d2ebf7", &layout_value("HUD Accent Light")),
        // Loading progress bars (AppLoading, launcher, Game/NewGame/
        // Travel) were recoded to this placeholder in the Base UI
        // layouts so they can be coloured independently of Main Accent.
        rep("0x??00e5ff", &layout_value("Loading Bar")),
        // Needs-bar background placeholder (0x??e500ff) in the
        // Base UI layouts, coloured independently of the bar fill.
        rep("0x??e500ff", &needs_bar_background),
        rep("0x??f0f0f1", &font_bright),
        rep("0x??f0f0f2", &font_dark),
        rep("0x??f0f0f3", &font_dark_eb),
    ]
}

/// Some SVGs carry their colour in an feColorMatrix filter instead of
/// a fill: a constant-colour matrix
/// (0 0 0 0 R / 0 0 0 0 G / 0 0 0 0 B / 0 0 0 1 0, channels as
/// decimals) overrides whatever fill the element has, so the plain
/// hex replacement never reaches it and the element keeps the Base UI
/// colour. Rewrite those matrices when their colour matches a hex
/// source colour in the replacement list.
fn rewrite_colour_matrices<'a>(text: &'a str, replacements: &[Replacement]) -> Cow<'a, str> {
    // Source hex (#rrggbb) -> chosen hex, from the replacement list.
    let mut map: Vec<([u8; 3], [u8; 3])> = Vec::new();
    for (pattern, value, _) in replacements {
        let parse = |hex: &str| -> Option<[u8; 3]> {
            let h = hex.strip_prefix('#')?;
            if h.len() != 6 {
                return None;
            }
            Some([
                u8::from_str_radix(&h[0..2], 16).ok()?,
                u8::from_str_radix(&h[2..4], 16).ok()?,
                u8::from_str_radix(&h[4..6], 16).ok()?,
            ])
        };
        if let (Some(source), Some(chosen)) = (parse(pattern), parse(value)) {
            map.push((source, chosen));
        }
    }
    if map.is_empty() || !text.contains("feColorMatrix") {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(idx) = rest.find("values=\"") {
        let start = idx + "values=\"".len();
        let Some(end_rel) = rest[start..].find('"') else {
            break;
        };
        let values = &rest[start..start + end_rel];
        // Inkscape also writes matrix rows separated by XML entities
        // (&#10; / &#xA;) with no whitespace, which glued two numbers
        // into one token and left those matrices unrecoloured.
        let values_owned = values
            .replace("&#10;", " ")
            .replace("&#xA;", " ")
            .replace("&#xa;", " ");
        let numbers: Vec<&str> = values_owned.split_whitespace().collect();
        let mut rewritten: Option<String> = None;
        if numbers.len() == 20 {
            let parsed: Option<Vec<f64>> = numbers.iter().map(|n| n.parse::<f64>().ok()).collect();
            if let Some(nums) = parsed {
                let constant = nums[0..4].iter().all(|n| *n == 0.0)
                    && nums[5..9].iter().all(|n| *n == 0.0)
                    && nums[10..14].iter().all(|n| *n == 0.0);
                if constant {
                    let source = [
                        (nums[4] * 255.0).round() as u8,
                        (nums[9] * 255.0).round() as u8,
                        (nums[14] * 255.0).round() as u8,
                    ];
                    if let Some((_, chosen)) = map.iter().find(|(src, _)| *src == source) {
                        let mut parts: Vec<String> =
                            numbers.iter().map(|n| n.to_string()).collect();
                        for (slot, channel) in
                            [(4usize, chosen[0]), (9, chosen[1]), (14, chosen[2])]
                        {
                            parts[slot] = format!("{:.9}", channel as f64 / 255.0);
                        }
                        rewritten = Some(parts.join(" "));
                    }
                }
            }
        }
        match rewritten {
            Some(new_values) => {
                out.push_str(&rest[..start]);
                out.push_str(&new_values);
                rest = &rest[start + end_rel..];
            }
            None => {
                out.push_str(&rest[..start + end_rel]);
                rest = &rest[start + end_rel..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut table = [255u8; 256];
    for (i, c) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        .iter()
        .enumerate()
    {
        table[*c as usize] = i as u8;
    }
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits = 0;
    for byte in input.bytes() {
        if byte == b'=' || byte.is_ascii_whitespace() {
            continue;
        }
        let value = table[byte as usize];
        if value == 255 {
            return None;
        }
        acc = (acc << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let n = chunk.len();
        let mut value: u32 = 0;
        for i in 0..3 {
            value = (value << 8) | *chunk.get(i).unwrap_or(&0) as u32;
        }
        for i in 0..4 {
            if i <= n {
                out.push(ALPHABET[((value >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The exact PrismUI Green Dark palette colours. Embedded raster
/// pixels may only be recoloured when they are one of these
/// authored palette colours; near-role anti-aliasing greys, vanilla
/// colours and the original pink sources are artwork and stay.
const GREEN_DARK_RASTER_SOURCES: [&str; 11] = [
    "#ebebeb", // Main Font
    "#141414", // inverse
    "#435c17", // Darkest Accent
    "#618422", // Dark Accent
    "#7fad2d", // Main Accent
    "#9acd3f", // Light Accent
    "#333333", // Background Light/Dark
    "#111111", // HUD Background 1
    "#222222", // HUD Background 2
    "#171717", // HUD Accent Light
    "#444444", // HUD Accent Dark
];

/// Byte spans of the base64 payloads of embedded PNGs whose
/// `<image>` element, or an ancestor group, carries a filter.
/// Unfiltered embedded rasters are retained artwork and are never
/// recoloured.
fn filtered_embedded_png_spans(text: &str) -> Vec<(usize, usize)> {
    const VOID: [&str; 16] = [
        "path", "rect", "circle", "ellipse", "line", "polyline", "polygon",
        "use", "stop", "image", "feColorMatrix", "feFlood", "feComposite",
        "feBlend", "feGaussianBlur", "feOffset",
    ];
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut stack: Vec<(&str, bool)> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        // Tag end, respecting quoted attribute values (the base64
        // payload itself contains no quote or '>').
        let mut j = i + 1;
        let mut quote = 0u8;
        while j < bytes.len() {
            let c = bytes[j];
            if quote != 0 {
                if c == quote {
                    quote = 0;
                }
            } else if c == b'"' || c == b'\'' {
                quote = c;
            } else if c == b'>' {
                break;
            }
            j += 1;
        }
        if j >= bytes.len() {
            break;
        }
        let tag = &text[i + 1..j];
        let closing = tag.starts_with('/');
        let body = tag.trim_start_matches('/');
        let name_end = body
            .find(|c: char| c.is_whitespace() || c == '/')
            .unwrap_or(body.len());
        let name = &body[..name_end];
        if closing {
            if let Some(pos) = stack.iter().rposition(|(n, _)| *n == name) {
                stack.truncate(pos);
            }
        } else if !name.starts_with('!') && !name.starts_with('?') {
            // Filter detection outside the payload itself.
            let attrs = match body.find("data:image/png;base64,") {
                Some(at) => {
                    let tail = &body[at + "data:image/png;base64,".len()..];
                    let end = tail
                        .find(|c: char| {
                            !(c.is_ascii_alphanumeric()
                                || matches!(c, '+' | '/' | '=')
                                || c.is_whitespace())
                        })
                        .unwrap_or(tail.len());
                    // XML-entity line breaks belong to the payload.
                    let mut e = end;
                    loop {
                        let rest = &tail[e..];
                        if rest.starts_with("&#10;")
                            || rest.starts_with("&#xA;")
                            || rest.starts_with("&#xa;")
                        {
                            let after = &rest[5..];
                            let n = after
                                .find(|c: char| {
                                    !(c.is_ascii_alphanumeric()
                                        || matches!(c, '+' | '/' | '=')
                                        || c.is_whitespace())
                                })
                                .unwrap_or(after.len());
                            e += 5 + n;
                        } else {
                            break;
                        }
                    }
                    if name == "image"
                        && (body[..at].contains("filter:url(")
                            || body[..at].contains("filter=\"url(")
                            || body[..at].contains("filter='url(")
                            || tail[e..].contains("filter:url(")
                            || tail[e..].contains("filter=\"url(")
                            || tail[e..].contains("filter='url(")
                            || stack.iter().any(|(_, filtered)| *filtered))
                    {
                        let start = i + 1 + (body.as_ptr() as usize - tag.as_ptr() as usize)
                            + at + "data:image/png;base64,".len();
                        spans.push((start, start + e));
                    }
                    &body[..at]
                }
                None => body,
            };
            let filtered = attrs.contains("filter:url(")
                || attrs.contains("filter=\"url(")
                || attrs.contains("filter='url(");
            if !tag.trim_end().ends_with('/') && !VOID.contains(&name) {
                stack.push((name, filtered));
            }
        }
        i = j + 1;
    }
    spans
}

/// A few SVGs embed a raster image whose pixels are baked in a
/// PrismUI Green Dark palette colour; no text replacement can reach
/// those. Recolour exact palette-colour pixels, but only inside
/// embedded PNGs that carry a filter (see
/// `filtered_embedded_png_spans` and `GREEN_DARK_RASTER_SOURCES`):
/// unfiltered rasters and non-palette pixels are retained artwork,
/// and recolouring them left coloured speckle on anti-aliased
/// edges, for example pink dotted outlines in Rose.
fn recolour_embedded_pngs<'a>(text: &'a str, replacements: &[Replacement]) -> Cow<'a, str> {
    if !text.contains("data:image/png;base64,") {
        return Cow::Borrowed(text);
    }
    let parse = |hex: &str| -> Option<[u8; 3]> {
        let h = hex.strip_prefix('#')?;
        if h.len() != 6 {
            return None;
        }
        Some([
            u8::from_str_radix(&h[0..2], 16).ok()?,
            u8::from_str_radix(&h[2..4], 16).ok()?,
            u8::from_str_radix(&h[4..6], 16).ok()?,
        ])
    };
    let mut map: Vec<([u8; 3], [u8; 3])> = Vec::new();
    for (pattern, value, _) in replacements {
        if !GREEN_DARK_RASTER_SOURCES
            .iter()
            .any(|source| pattern.eq_ignore_ascii_case(source))
        {
            continue;
        }
        if let (Some(source), Some(chosen)) = (parse(pattern), parse(value)) {
            if source != chosen && !map.iter().any(|(src, _)| *src == source) {
                map.push((source, chosen));
            }
        }
    }
    if map.is_empty() {
        return Cow::Borrowed(text);
    }
    let spans = filtered_embedded_png_spans(text);
    if spans.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for (start, end) in spans {
        let encoded_owned = text[start..end]
            .replace("&#10;", "")
            .replace("&#xA;", "")
            .replace("&#xa;", "");
        let recoloured = base64_decode(&encoded_owned)
            .and_then(|png_bytes| recolour_png_bytes(&png_bytes, &map))
            .map(|bytes| base64_encode(&bytes));
        match recoloured {
            Some(new_encoded) => {
                out.push_str(&text[copied..start]);
                out.push_str(&new_encoded);
                copied = end;
            }
            None => {}
        }
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

fn recolour_png_bytes(png_bytes: &[u8], map: &[([u8; 3], [u8; 3])]) -> Option<Vec<u8>> {
    let decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.width as u64 * info.height as u64 > 4_000_000 {
        return None;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf).ok()?;
    let (width, height) = (frame.width, frame.height);
    let mut rgba: Vec<u8> = Vec::with_capacity((width * height * 4) as usize);
    match frame.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(&buf[..frame.buffer_size()]),
        png::ColorType::Rgb => {
            for px in buf[..frame.buffer_size()].chunks_exact(3) {
                rgba.extend_from_slice(px);
                rgba.push(255);
            }
        }
        _ => return None,
    }
    if frame.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let mut changed = false;
    for px in rgba.chunks_exact_mut(4) {
        if px[3] == 0 {
            continue;
        }
        if let Some((_, chosen)) = map.iter().find(|(src, _)| *src == [px[0], px[1], px[2]]) {
            px[0] = chosen[0];
            px[1] = chosen[1];
            px[2] = chosen[2];
            changed = true;
        }
    }
    if !changed {
        return None;
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&rgba).ok()?;
    }
    Some(out)
}

/// Replace in a single pass, so a chosen colour that happens to equal
/// another source colour is not replaced again by a later pattern.
/// Matching is case-insensitive, like the Python re.IGNORECASE version.
pub fn apply_replacements(text: &str, replacements: &[Replacement]) -> String {
    apply_replacements_raster(text, replacements, replacements)
}

/// Like `apply_replacements`, but embedded PNG pixels follow
/// `raster_replacements` (further restricted to filtered images
/// and exact PrismUI Green Dark palette pixels inside
/// `recolour_embedded_pngs`). Original-file white is a vector
/// surface role; retained raster white is artwork and must stay
/// white, as it does in the equivalent David atlas.
fn apply_replacements_raster(
    text: &str,
    replacements: &[Replacement],
    raster_replacements: &[Replacement],
) -> String {
    let matrices = rewrite_colour_matrices(text, replacements);
    let text = recolour_embedded_pngs(&matrices, raster_replacements);
    let bytes = text.as_bytes();
    // Patterns prepared once per file (wildcard position resolved up
    // front) and grouped by first byte, so a position only checks the
    // patterns that can start there. Unchanged spans are copied in
    // bulk; no lowercased copy of the whole file.
    struct Prepared<'a> {
        pattern: &'a [u8],
        value: &'a str,
        digit_boundary: bool,
        wildcard: Option<usize>,
    }
    let prepared: Vec<Prepared> = replacements
        .iter()
        .map(|(pattern, value, digit_boundary)| Prepared {
            pattern: pattern.as_bytes(),
            value,
            digit_boundary: *digit_boundary,
            wildcard: pattern.find("??"),
        })
        .collect();
    let mut by_first: Vec<Vec<usize>> = vec![Vec::new(); 256];
    for (index, item) in prepared.iter().enumerate() {
        if let Some(first) = item.pattern.first() {
            by_first[first.to_ascii_lowercase() as usize].push(index);
            let upper = first.to_ascii_uppercase() as usize;
            if upper != first.to_ascii_lowercase() as usize {
                by_first[upper].push(index);
            }
        }
    }
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut copy_from = 0;
    while i < bytes.len() {
        let mut matched: Option<(&[u8], Cow<str>)> = None;
        for &index in &by_first[bytes[i] as usize] {
            let item = &prepared[index];
            let pattern_bytes = item.pattern;
            // "??" in a pattern matches any two hex digits (the alpha
            // byte of a layout colour) and is carried over into the
            // replacement, preserving the alpha.
            let matches = i + pattern_bytes.len() <= bytes.len()
                && pattern_bytes.iter().enumerate().all(|(j, &pb)| {
                    if pb == b'?' {
                        bytes[i + j].is_ascii_hexdigit()
                    } else {
                        bytes[i + j].eq_ignore_ascii_case(&pb)
                    }
                });
            if matches {
                if item.digit_boundary {
                    if let Some(next) = bytes.get(i + pattern_bytes.len()) {
                        if next.is_ascii_digit() {
                            continue;
                        }
                    }
                }
                let resolved = match item.wildcard {
                    Some(pos) => {
                        Cow::Owned(item.value.replacen("??", &text[i + pos..i + pos + 2], 1))
                    }
                    None => Cow::Borrowed(item.value),
                };
                matched = Some((pattern_bytes, resolved));
                break;
            }
        }
        if let Some((pattern, value)) = matched {
            out.extend_from_slice(&bytes[copy_from..i]);
            out.extend_from_slice(value.as_bytes());
            i += pattern.len();
            copy_from = i;
        } else {
            i += 1;
        }
    }
    out.extend_from_slice(&bytes[copy_from..]);
    String::from_utf8_lossy(&out).into_owned()
}

const MOOD_METER_BASE_WHITE: &str = "\u{E000}mood-meter-base-white\u{E001}";

/// The Mood Meter Base (`rect2` / `rect2-8`) must stay white and
/// never recolour, in David's Base UI and in the original copies
/// inside Patches alike. Protect its group from the replacement
/// pass (its former sources were #ebebeb in David's file and
/// #ffaacc in the patches, and #ffffff itself recolours in
/// original-detected files), then restore it as #ffffff.
fn protect_mood_meter_base(text: &str) -> String {
    let Some(label) = text.find("inkscape:label=\"Mood Meter Base\"") else {
        return text.to_string();
    };
    let Some(start) = text[..label].rfind("<g") else {
        return text.to_string();
    };
    let Some(end) = text[label..].find("</g>").map(|i| label + i + 4) else {
        return text.to_string();
    };
    let mut segment = text[start..end].to_string();
    for source in [
        "#ffaacc",
        "#ebebeb",
        "#ffffff",
        "rgb(255,170,204)",
        "rgb(235,235,235)",
        "rgb(255,255,255)",
    ] {
        // Case-insensitive literal replacement within the group.
        let lower = segment.to_ascii_lowercase();
        let mut out = String::with_capacity(segment.len());
        let mut from = 0;
        while let Some(i) = lower[from..].find(source) {
            let i = from + i;
            out.push_str(&segment[from..i]);
            out.push_str(MOOD_METER_BASE_WHITE);
            from = i + source.len();
        }
        out.push_str(&segment[from..]);
        segment = out;
    }
    format!("{}{}{}", &text[..start], segment, &text[end..])
}

const PROGRESS_METER_PROTECTED: &str = "\u{E020}";

/// Labelled progress-meter elements (`Coloured progress meter` and
/// `Progress meter background`) are tint artwork: the layout
/// ShadeColor/MainColor multiplies the near-white meter rect, and
/// the background rect sits under the fixed #555555 track shade.
/// Recolouring the artwork itself (the colour sweeps mapped
/// #fcfcfc/#e8e8e8 to the Main Font and #e6e6e6/#666666 to HUD
/// roles) darkened the loading fill to a burgundy tip and turned
/// the track pale mauve in Rose, because the tint then multiplied
/// an already-coloured rect. Protect every colour inside a
/// labelled meter element so it stays exactly as authored in every
/// preset; the bar colour comes from the layout tint alone
/// (Loading Bar placeholder, relationship green, and so on).
fn protect_progress_meters(text: &str) -> String {
    if !text.to_ascii_lowercase().contains("progress meter") {
        return text.to_string();
    }
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut rest_lower = lower.as_str();
    loop {
        let Some(label_rel) = rest_lower.find("inkscape:label=\"") else {
            out.push_str(rest);
            break;
        };
        let label_start = label_rel + "inkscape:label=\"".len();
        let Some(label_end_rel) = rest_lower[label_start..].find('"') else {
            out.push_str(rest);
            break;
        };
        let label = &rest_lower[label_start..label_start + label_end_rel];
        if !label.contains("progress meter") {
            let advance = label_start + label_end_rel;
            out.push_str(&rest[..advance]);
            rest = &rest[advance..];
            rest_lower = &rest_lower[advance..];
            continue;
        }
        // The whole element tag carrying the label.
        let Some(tag_start) = rest[..label_rel].rfind('<') else {
            out.push_str(rest);
            break;
        };
        let Some(tag_end_rel) = rest[label_rel..].find('>') else {
            out.push_str(rest);
            break;
        };
        let tag_end = label_rel + tag_end_rel + 1;
        out.push_str(&rest[..tag_start]);
        let tag = &rest[tag_start..tag_end];
        out.push_str(
            &tag.replace('#', PROGRESS_METER_PROTECTED)
                .replace("rgb(", &format!("rgb{PROGRESS_METER_PROTECTED}(")),
        );
        rest = &rest[tag_end..];
        rest_lower = &rest_lower[tag_end..];
    }
    out
}

/// Tick/Cross glyphs are #fcfcfc (Main Font) in David's atlases,
/// but a few original/patch copies author them #ffffff, which is
/// artwork/no-tint elsewhere and stayed white on the Light Accent
/// pressed fill in Light, Colourful and Rose. Recode white inside
/// an element labelled exactly Tick or Cross to the #fcfcfc glyph
/// source so it follows the Main Font like every equivalent.
fn recode_tick_cross_white(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if !lower.contains("inkscape:label=\"tick\"") && !lower.contains("inkscape:label=\"cross\"") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut rest_lower = lower.as_str();
    loop {
        let next = ["inkscape:label=\"tick\"", "inkscape:label=\"cross\""]
            .iter()
            .filter_map(|needle| rest_lower.find(needle))
            .min();
        let Some(label_rel) = next else {
            out.push_str(rest);
            break;
        };
        let Some(tag_start) = rest[..label_rel].rfind('<') else {
            out.push_str(rest);
            break;
        };
        let Some(tag_end_rel) = rest[label_rel..].find('>') else {
            out.push_str(rest);
            break;
        };
        let tag_end = label_rel + tag_end_rel + 1;
        out.push_str(&rest[..tag_start]);
        let tag = &rest[tag_start..tag_end];
        // Case-insensitive white -> glyph source within this tag.
        let tag_lower = tag.to_ascii_lowercase();
        let mut fixed = String::with_capacity(tag.len());
        let mut from = 0;
        while let Some(i) = tag_lower[from..].find("#ffffff") {
            let i = from + i;
            fixed.push_str(&tag[from..i]);
            fixed.push_str("#fcfcfc");
            from = i + "#ffffff".len();
        }
        fixed.push_str(&tag[from..]);
        out.push_str(&fixed.replace("rgb(255,255,255)", "rgb(252,252,252)"));
        rest = &rest[tag_end..];
        rest_lower = &rest_lower[tag_end..];
    }
    out
}

/// Neutral drop-shadow floods are shading, not palette surfaces:
/// the equivalent Drop Shadow filters use black (fixed), #111111,
/// #444444 and grey floods interchangeably, so mapping the latter
/// to HUD Background 1 / HUD Accent Dark turned the shadow into a
/// pale or palette-coloured halo in Light, Colourful and Rose
/// while the black equivalent stayed a shadow. Protect the neutral
/// flood colours inside filters labelled "Drop Shadow" so every
/// shadow keeps its authored tone in every preset. Accent-coloured
/// floods in the same filters (green glow/outline) are not neutral
/// and still follow their accent role, as do duochrome/colorize
/// floods, which carry real surface/glyph roles.
fn protect_drop_shadow_floods(text: &str) -> String {
    if !text.to_ascii_lowercase().contains("drop shadow") {
        return text.to_string();
    }
    const NEUTRAL: [&str; 18] = [
        "#ffffff",
        "#111111",
        "#222222",
        "#333333",
        "#444444",
        "rgb(17,17,17)",
        "rgb(23,23,23)",
        "rgb(34,34,34)",
        "rgb(51,51,51)",
        "rgb(62,62,62)",
        "rgb(68,68,68)",
        "rgb(106,106,106)",
        "rgb(151,151,151)",
        "rgb(163,163,163)",
        "rgb(191,191,191)",
        "rgb(201,201,201)",
        "rgb(202,201,201)",
        "rgb(255,255,255)",
    ];
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut rest_lower = lower.as_str();
    loop {
        let Some(label_rel) = rest_lower.find("inkscape:label=\"drop shadow\"") else {
            out.push_str(rest);
            break;
        };
        let Some(filter_start) = rest[..label_rel].rfind("<filter") else {
            out.push_str(rest);
            break;
        };
        let Some(filter_end_rel) = rest[label_rel..].find("</filter>") else {
            out.push_str(rest);
            break;
        };
        let filter_end = label_rel + filter_end_rel + "</filter>".len();
        out.push_str(&rest[..filter_start]);
        let mut segment = rest[filter_start..filter_end].to_string();
        for source in NEUTRAL {
            // Case-insensitive literal replacement within the filter.
            let seg_lower = segment.to_ascii_lowercase();
            let mut protected = String::with_capacity(segment.len());
            let mut from = 0;
            while let Some(i) = seg_lower[from..].find(source) {
                let i = from + i;
                protected.push_str(&segment[from..i]);
                if source.starts_with('#') {
                    protected.push_str(PROGRESS_METER_PROTECTED);
                    protected.push_str(&source[1..]);
                } else {
                    // Break the rgb( pattern itself, or the generic
                    // pass would still match it after the sentinel.
                    protected.push_str("rgb");
                    protected.push_str(PROGRESS_METER_PROTECTED);
                    protected.push_str(&source[3..]);
                }
                from = i + source.len();
            }
            protected.push_str(&segment[from..]);
            segment = protected;
        }
        // Neutral constant-colour matrices in a Drop Shadow filter
        // are the same shading as its neutral floods: matrix
        // rewriting otherwise turned a #444444/#171717 shadow into
        // a pale/palette halo. Break the values attribute of grey
        // constant matrices so rewriting skips them; accent-colour
        // matrices (unequal channels) still recolour as glow.
        {
            let mut fixed = String::with_capacity(segment.len());
            let mut scan = segment.as_str();
            while let Some(i) = scan.find("values=\"") {
                let start = i + "values=\"".len();
                let Some(end_rel) = scan[start..].find('"') else {
                    break;
                };
                let values = &scan[start..start + end_rel];
                let numbers: Vec<f64> = values
                    .replace("&#10;", " ")
                    .replace("&#xA;", " ")
                    .split_whitespace()
                    .filter_map(|n| n.parse().ok())
                    .collect();
                let neutral_matrix = numbers.len() == 20
                    && numbers[0..4].iter().all(|n| *n == 0.0)
                    && numbers[5..9].iter().all(|n| *n == 0.0)
                    && numbers[10..14].iter().all(|n| *n == 0.0)
                    && (numbers[4] - numbers[9]).abs() < 0.01
                    && (numbers[9] - numbers[14]).abs() < 0.01;
                fixed.push_str(&scan[..i + "values".len()]);
                if neutral_matrix {
                    fixed.push_str(MATRIX_PROTECTED);
                }
                fixed.push_str(&scan[i + "values".len()..start + end_rel]);
                scan = &scan[start + end_rel..];
            }
            fixed.push_str(scan);
            segment = fixed;
        }
        out.push_str(&segment);
        rest = &rest[filter_end..];
        rest_lower = &rest_lower[filter_end..];
    }
    out
}

const FLOOD_WHITE_PROTECTED: &str = "\u{E027}flood-white\u{E028}";
const MATRIX_PROTECTED: &str = "\u{E029}";

/// White is the bright end of Duochrome/Colorize icon filters and
/// stays white in David's files; in original-detected files the
/// extended white surface map turned that flood into HUD Accent
/// Light (#171717 in Dark), so equivalent icons lost their white
/// end only there. Protect white floods inside those filters.
/// The rgb(204,204,204) duochrome secondary flood is the same
/// secondary-grey role as rgb(201,201,201) (HUD Accent Dark), not
/// the former-MISC surface role its global mapping carries, so it
/// is recoded to that source inside Duochrome filters only.
fn protect_duochrome_floods(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if !lower.contains("duochrome") && !lower.contains("colorize") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut rest_lower = lower.as_str();
    loop {
        let next = [
            "inkscape:label=\"duochrome\"",
            "inkscape:label=\"colorize\"",
        ]
        .iter()
        .filter_map(|needle| rest_lower.find(needle))
        .min();
        let Some(label_rel) = next else {
            out.push_str(rest);
            break;
        };
        let Some(filter_start) = rest[..label_rel].rfind("<filter") else {
            out.push_str(rest);
            break;
        };
        let Some(filter_end_rel) = rest[label_rel..].find("</filter>") else {
            out.push_str(rest);
            break;
        };
        let filter_end = label_rel + filter_end_rel + "</filter>".len();
        out.push_str(&rest[..filter_start]);
        let segment = &rest[filter_start..filter_end];
        out.push_str(
            &segment
                .replace(
                    "flood-color=\"rgb(255,255,255)\"",
                    &format!("flood-color=\"{FLOOD_WHITE_PROTECTED}\""),
                )
                .replace(
                    "flood-color=\"#ffffff\"",
                    &format!("flood-color=\"{FLOOD_WHITE_PROTECTED}\""),
                )
                .replace(
                    "flood-color=\"rgb(204,204,204)\"",
                    "flood-color=\"rgb(201,201,201)\"",
                ),
        );
        rest = &rest[filter_end..];
        rest_lower = &rest_lower[filter_end..];
    }
    out
}

/// A few Base UI files are still the original Cowplant versions
/// (pink accent, light greys) instead of David's recoloured ones:
/// the two large atlases that could not be pushed yet
/// (ATLAS_CASCompositor_00, ATLAS_GameEntryMainMenu_00) and the
/// original copies inside Patches. Their HUD colours are the light
/// sources #ffffff / #f9f9f9 / #b3b3b3, which the main map leaves
/// alone because white and light grey are intentional art colours
/// in David's files. Only in an original file (pink accent or the
/// cloud-ui-original-patch marker present, David's green absent)
/// are those light sources recoloured too,
/// to the same chosen colours as #171717 / #222222 / #444444.
const LAYOUT_ROLE_MAIN_ACCENT: &str = "\u{E002}layout-role-main-accent\u{E003}";
const LAYOUT_ROLE_LIGHT_ACCENT: &str = "\u{E004}layout-role-light-accent\u{E005}";
const LAYOUT_ROLE_PIE: &str = "\u{E006}layout-role-pie\u{E007}";
const LAYOUT_ROLE_MAIN_FONT: &str = "\u{E008}layout-role-main-font\u{E009}";
const LAYOUT_ROLE_HUD_DARK: &str = "\u{E00A}layout-role-hud-dark\u{E00B}";
const LAYOUT_ROLE_HUD_LIGHT: &str = "\u{E00C}layout-role-hud-light\u{E00D}";
const LAYOUT_ROLE_HUD_BG2: &str = "\u{E00E}layout-role-hud-bg2\u{E00F}";
const LAYOUT_ROLE_HUD_BG1: &str = "\u{E010}layout-role-hud-bg1\u{E011}";
const LAYOUT_ROLE_DARK_ACCENT: &str = "\u{E012}layout-role-dark-accent\u{E013}";
const LAYOUT_ROLE_FONT_BRIGHT: &str = "\u{E014}layout-role-font-bright\u{E015}";
const LAYOUT_ROLE_FONT_DARK: &str = "\u{E016}layout-role-font-dark\u{E017}";
const LAYOUT_ROLE_FONT_DARK_EB: &str = "\u{E01E}layout-role-font-dark-eb\u{E01F}";
const LAYOUT_ROLE_IDENTITY_EB: &str = "\u{E018}layout-role-identity-eb\u{E019}";
const LAYOUT_ROLE_IDENTITY_WHITE: &str = "\u{E01A}layout-role-identity-white\u{E01B}";
const LAYOUT_ROLE_IDENTITY_444: &str = "\u{E01C}layout-role-identity-444\u{E01D}";
const LAYOUT_ROLE_IDENTITY_FAFFFF: &str = "\u{E021}layout-role-identity-faffff\u{E022}";
const LAYOUT_ROLE_IDENTITY_CDFFFA: &str = "\u{E023}layout-role-identity-cdfffa\u{E024}";
const LAYOUT_ROLE_IDENTITY_E9FFF7: &str = "\u{E025}layout-role-identity-e9fff7\u{E026}";

/// White in a layout is often "no tint" over an already-coloured
/// drawable (ShadeColor, GlowColor, and all-white StateColors such
/// as the trait icon button), so it has no generic colour role and
/// is left alone there: mapping it to an accent lays a coloured
/// film over the artwork. Explicit state roles are decided from the
/// whole array, because the same white means different things in
/// different patterns:
///
/// - Glyph/text pattern (regular #ebebeb, Green Dark's Main Font):
///   hover #ffffff and pressed #141414 are the bright/dark contrast
///   states of that glyph. Dark keeps them exactly; Light and
///   Colourful strengthen Main Font instead (see darken_hex), so a
///   pressed check stays visible on the Light Accent fill instead
///   of becoming Light Accent or white on Light Accent. Pressed/
///   selected white in this pattern is the same bright state, in
///   CaptionColors as in StateColors: the Shop tab captions
///   (regular #ebebeb, selected #ffffff) strengthen the Main Font
///   in Light/Colourful instead of staying white on the selected
///   tab fill, and stay white in Dark. Every #ebebeb/#141414 text
///   value in Light/Colourful ends as the Main Font (or its
///   strengthened hover/pressed/selected shade), never as itself.
///   Accent values in the array keep their accent roles.
/// - Accent glyph pattern (hover #7fad2d, pressed/selected
///   #9acd3f): unchanged accent mapping.
/// - All-white StateColors: no tint in every state, preserved.
/// - CaptionColors with a black regular value are the caption
///   shadow and are preserved; white hover there keeps the
///   pie/Main Font rule.
/// - Colors / Text Colors: hover/selected text follows the
///   pie/Main Font rule, white backgrounds follow accent roles.
/// - Scalar HighlightColor/SelectionColor/OutlineColor/
///   ColumnGridColor/MainColor white are fills/selection and keep
///   their accent roles (no white hover fills return); white
///   FillColor/BackgroundColor follows HUD Accent Light and white
///   TextColor/TitleTextColor follows Main Font. White GlowColor
///   and Color2 are identity modulation and stay white; an explicit
///   #618422 glow still follows Dark Accent generically.
///
/// Matching values are rewritten to sentinels (alpha byte kept) and
/// restored after the generic pass, so a chosen colour that equals
/// another source colour is not recoloured again.
fn layout_role_sentinel(
    prop: &str,
    index: usize,
    rgb: &str,
    values: &[String],
    neutral_glyph: bool,
) -> Option<&'static str> {
    let rgb = rgb.to_ascii_lowercase();
    let rgb = rgb.as_str();
    let regular = values
        .first()
        .map(|v| v.to_ascii_lowercase())
        .unwrap_or_default();
    // A monochrome glyph palette carries accent or #141414 states;
    // a neutral eb/white/grey tuple is coloured artwork with a
    // dim/brighten/no-tint multiplier and stays exact.
    let foreground_palette = values.iter().any(|v| {
        matches!(
            v.as_str(),
            "7fad2d" | "9acd3f" | "618422" | "435c17" | "141414" | "ffaacc"
                | "ff80b2" | "ffd5e5" | "ff6699"
                // A disabled blue-grey is itself proof of a glyph
                // palette: the neutral-artwork guard must not leave
                // it (and the white states beside it) unmapped.
                | "7a89a2" | "bfdaff" | "808fa9" | "6b798f" | "718aad"
                | "80beff" | "4c69c4" | "3c4355"
        )
    });
    // Grey caption regulars (#666666/#676767/#878787) are the same
    // text role as #ebebeb/#545354 captions (layout #666666 text
    // already follows Main Font); their hover/pressed states follow
    // the same strengthened-font logic instead of splitting between
    // Main Font and HUD Accent Dark.
    let glyph_text = matches!(
        regular.as_str(),
        "ebebeb" | "545354" | "666666" | "676767" | "878787"
    ) && (prop == "CaptionColors" || foreground_palette);
    let near_white = matches!(
        rgb,
        "ffffff" | "e5ffff" | "d2eaff" | "cee5ff" | "d8e9fc" | "fffdfd" | "faffff" | "f7fcff"
    );
    match prop {
        "StateColors" => {
            // All-white (trait icons and similar coloured artwork):
            // no tint in any state.
            let no_tint = regular == "ffffff"
                && [2usize, 3, 4, 6, 7].iter().all(|i| {
                    values
                        .get(*i)
                        .map(|v| v.eq_ignore_ascii_case("ffffff"))
                        .unwrap_or(true)
                });
            if no_tint && rgb == "ffffff" {
                // Identity sentinel, not None: in an original file
                // the extended white map would otherwise turn the
                // no-tint multiplier into HUD Accent Light.
                return Some(LAYOUT_ROLE_IDENTITY_WHITE);
            }
            if rgb == "111111" {
                // Take All button dark glyph on a light fill: the
                // generic map sent it to HUD Background 1 (near-white
                // text in Light/Rose). FONT_DARK is the strengthened
                // Main Font in Light/Colourful/Rose and #141414 in
                // Dark, beside the authored #111111.
                return Some(LAYOUT_ROLE_FONT_DARK);
            }
            if !foreground_palette {
                // Neutral eb/#545354 tuples on monochrome glyph
                // buttons (Jelly arrows, Accept/Cancel, Shop sort,
                // CAS category icons...) are the glyph colour itself,
                // not artwork modulation: regular eb stayed near-white
                // on light button fills and disabled #444444 was
                // darker than regular. The caller classifies by the
                // object's Comment, excluding coloured-art tuples
                // (trait slots, badges, body parts, Like/Dislike),
                // which stay exact below. Dark is exact either way:
                // eb/white/#444444 are its Main Font/bright/HUD
                // Accent Dark values.
                if neutral_glyph && matches!(regular.as_str(), "ebebeb" | "545354") {
                    return match (index, rgb) {
                        (1 | 5, "444444" | "cac9c9" | "808080") => Some(LAYOUT_ROLE_HUD_DARK),
                        (2 | 3 | 4 | 6 | 7, "ffffff") => Some(LAYOUT_ROLE_FONT_BRIGHT),
                        (3 | 7, "ebebeb" | "545354") => Some(LAYOUT_ROLE_FONT_DARK_EB),
                        _ => None,
                    };
                }
                return match rgb {
                    "ebebeb" => Some(LAYOUT_ROLE_IDENTITY_EB),
                    "ffffff" => Some(LAYOUT_ROLE_IDENTITY_WHITE),
                    "444444" | "cac9c9" | "808080" if matches!(index, 1 | 5) => {
                        Some(LAYOUT_ROLE_IDENTITY_444)
                    }
                    _ => None,
                };
            }
            // Accent/white-regular glyph palettes: the white regular
            // and white pressed/selected states are the same bright
            // glyph state as in the #ebebeb pattern. Leaving them
            // white made them invisible on light surfaces and on the
            // Light Accent pressed fill in Light/Colourful/Rose,
            // while Dark/Ocean/Forest keep white (FONT_BRIGHT is
            // white there). The accent/disabled-blue state in the
            // tuple is what separates these glyphs from all-white
            // and neutral no-tint artwork, which stays exact above.
            if index == 0 && rgb == "ffffff" {
                return Some(LAYOUT_ROLE_MAIN_FONT);
            }
            if matches!(index, 3 | 4 | 7)
                && rgb == "ffffff"
                && matches!(
                    regular.as_str(),
                    "ffffff"
                        | "7fad2d"
                        | "9acd3f"
                        | "618422"
                        | "435c17"
                        | "ffaacc"
                        | "ff80b2"
                        | "ffd5e5"
                        | "ff6699"
                        | "a4d4ff"
                        | "111111"
                        | "002d74"
                        | "000000"
                )
            {
                return Some(LAYOUT_ROLE_FONT_BRIGHT);
            }
            match index {
                1 | 5
                    if matches!(
                        rgb,
                        "ffffff"
                            | "cac9c9"
                            | "545354"
                            | "808fa9"
                            | "6b798f"
                            | "7a89a2"
                            | "bfdaff"
                            | "808080"
                            | "718aad"
                            | "80beff"
                            | "3c4355"
                    ) =>
                {
                    Some(LAYOUT_ROLE_HUD_DARK)
                }
                2 | 6 if glyph_text && near_white => Some(LAYOUT_ROLE_FONT_BRIGHT),
                2 | 6 if glyph_text && rgb == "141414" => Some(LAYOUT_ROLE_FONT_DARK),
                2 | 6 if glyph_text && matches!(rgb, "ebebeb" | "545354") => None,
                3 | 4 | 7 if glyph_text && rgb == "ffffff" => Some(LAYOUT_ROLE_FONT_BRIGHT),
                3 | 4 | 7 if rgb == "141414" => Some(LAYOUT_ROLE_FONT_DARK),
                3 | 7 if matches!(rgb, "ebebeb" | "545354") => Some(LAYOUT_ROLE_FONT_DARK_EB),
                4 if matches!(rgb, "ebebeb" | "545354") => None,
                2 | 6
                    if matches!(
                        rgb,
                        "ffffff"
                            | "e5ffff"
                            | "d2eaff"
                            | "cee5ff"
                            | "ffd5e5"
                            | "ff80b2"
                            | "ffaacc"
                            | "444444"
                            | "cac9c9"
                            | "e6e6e6"
                            | "4c69c4"
                    ) =>
                {
                    Some(LAYOUT_ROLE_MAIN_ACCENT)
                }
                3 | 4 | 7 if matches!(rgb, "ff80b2" | "ffaacc" | "ffd5e5") => {
                    Some(LAYOUT_ROLE_LIGHT_ACCENT)
                }
                _ => None,
            }
        }
        "CaptionColors" => match index {
            _ if rgb == "111111" => Some(LAYOUT_ROLE_FONT_DARK),
            0 | 4 if matches!(rgb, "666666" | "676767" | "878787") => Some(LAYOUT_ROLE_MAIN_FONT),
            1 | 5 if matches!(rgb, "ffffff" | "545354" | "808fa9" | "4c69c4") => {
                Some(LAYOUT_ROLE_HUD_DARK)
            }
            2 | 6 if glyph_text && near_white => Some(LAYOUT_ROLE_FONT_BRIGHT),
            2 | 6 if glyph_text && rgb == "141414" => Some(LAYOUT_ROLE_FONT_DARK),
            2 | 6 if glyph_text => None,
            // Selected (4) white is the same bright glyph state as
            // pressed (3/7): the Shop tabs carry exactly this
            // pattern (regular #ebebeb, selected #ffffff), and
            // leaving it white made the selected tab caption nearly
            // invisible on the light selected fill in Light,
            // Colourful and Rose. Dark keeps white, as FONT_BRIGHT
            // is white there.
            3 | 4 | 7 if glyph_text && rgb == "ffffff" => Some(LAYOUT_ROLE_FONT_BRIGHT),
            3 | 4 | 7 if glyph_text && rgb == "141414" => Some(LAYOUT_ROLE_FONT_DARK),
            3 | 7
                if glyph_text
                    && matches!(rgb, "ebebeb" | "545354" | "666666" | "676767" | "878787") =>
            {
                Some(LAYOUT_ROLE_FONT_DARK_EB)
            }
            3 | 4 | 7 if glyph_text => None,
            2 | 6 if matches!(rgb, "ffffff" | "ebebeb" | "545354" | "d8e9fc") => {
                Some(LAYOUT_ROLE_PIE)
            }
            3 if matches!(rgb, "ffffff" | "ebebeb" | "545354") => Some(LAYOUT_ROLE_PIE),
            0 | 4 | 7 if rgb == "ffffff" => Some(LAYOUT_ROLE_MAIN_FONT),
            _ => None,
        },
        // CellFormat struct Colors (8 values) are text/background
        // pairs per state, not the 6-value ComboBox layout: white/eb
        // backgrounds are the authored light cell fill under black
        // text (identity, or Dark would put black on #171717), and
        // hover text #c0c0c0 follows HUD Accent Dark instead of
        // staying silver on the hover fill.
        "Colors" if values.len() == 8 => match (index, rgb) {
            (2, "c0c0c0") => Some(LAYOUT_ROLE_HUD_DARK),
            (1 | 3 | 5 | 7, "ffffff") => Some(LAYOUT_ROLE_IDENTITY_WHITE),
            (1 | 3 | 5 | 7, "ebebeb") => Some(LAYOUT_ROLE_IDENTITY_EB),
            (2 | 4 | 6, "141414") => Some(LAYOUT_ROLE_FONT_DARK),
            _ => None,
        },
        "Colors" => match index {
            2 | 4 if rgb == "141414" => Some(LAYOUT_ROLE_FONT_DARK),
            2 | 4 if matches!(rgb, "ffffff" | "ebebeb" | "545354") => Some(LAYOUT_ROLE_PIE),
            1 if rgb == "ffffff" => Some(LAYOUT_ROLE_HUD_LIGHT),
            3 if rgb == "ffffff" => Some(LAYOUT_ROLE_MAIN_ACCENT),
            5 | 7 if rgb == "ffffff" => Some(LAYOUT_ROLE_LIGHT_ACCENT),
            _ => None,
        },
        "Text Colors" => match index {
            0 if rgb == "ffffff" => Some(LAYOUT_ROLE_MAIN_FONT),
            1 | 3 if rgb == "ffffff" => Some(LAYOUT_ROLE_HUD_DARK),
            2 if matches!(rgb, "808080" | "aac9ed") => Some(LAYOUT_ROLE_HUD_DARK),
            4 if rgb == "141414" => Some(LAYOUT_ROLE_FONT_DARK),
            4 if matches!(rgb, "ffffff" | "545354") => Some(LAYOUT_ROLE_PIE),
            _ => None,
        },
        // White/eb glow and shade are usually identity modulation
        // over the drawable, not hover fills; only grey glows follow
        // HUD Accent Dark and accent shades follow their accent role.
        // The HUDSimologyPanel age-stage icons are the exception:
        // their ShadeColor #ebebeb is Green Dark's Main Font tinting
        // a monochrome age glyph, so protect_layout_roles gives
        // those three commented icons the Main Font role instead of
        // leaving them near-white on light palettes.
        "GlowColor" => match rgb {
            "ffffff" | "fffdff" | "f7fcff" => Some(LAYOUT_ROLE_IDENTITY_WHITE),
            // Near-white flare/options glows are identity modulation
            // like white glow; without this, faffff fell through to
            // HUD Accent Light and became dark in Ocean/Forest/Mono.
            "faffff" => Some(LAYOUT_ROLE_IDENTITY_FAFFFF),
            "cdfffa" => Some(LAYOUT_ROLE_IDENTITY_CDFFFA),
            "e9fff7" => Some(LAYOUT_ROLE_IDENTITY_E9FFF7),
            "404040" | "585858" | "7a7a7a" => Some(LAYOUT_ROLE_HUD_DARK),
            "ebebeb" => Some(LAYOUT_ROLE_IDENTITY_EB),
            _ => None,
        },
        "ShadeColor" => match rgb {
            "ebebeb" => Some(LAYOUT_ROLE_IDENTITY_EB),
            "ffffff" | "fffcff" | "fffdfd" | "faffff" => Some(LAYOUT_ROLE_IDENTITY_WHITE),
            _ => None,
        },
        "HighlightColor" if matches!(rgb, "ffffff" | "c0f8ff" | "f3fcff" | "ffd5e5" | "ffaacc") => {
            Some(LAYOUT_ROLE_MAIN_ACCENT)
        }
        "SelectionColor"
            if matches!(
                rgb,
                "ffffff"
                    | "d2f0f4"
                    | "ffaacc"
                    | "ff80b2"
                    | "ebebeb"
                    | "545354"
                    | "fcffe2"
                    | "ffffd9"
            ) =>
        {
            Some(LAYOUT_ROLE_LIGHT_ACCENT)
        }
        "DisabledColor" if matches!(rgb, "cac9c9" | "ffffff" | "718aad") => {
            Some(LAYOUT_ROLE_HUD_DARK)
        }
        "OutlineColor" | "ColumnGridColor" if rgb == "ffffff" => Some(LAYOUT_ROLE_MAIN_ACCENT),
        "FillColor" | "BackgroundColor" if rgb == "ffffff" => Some(LAYOUT_ROLE_HUD_LIGHT),
        "TextColor" if matches!(rgb, "ffffff" | "666666" | "474747" | "3f3f3f") => {
            Some(LAYOUT_ROLE_MAIN_FONT)
        }
        "TitleTextColor" if matches!(rgb, "ffffff" | "151515" | "324744") => {
            Some(LAYOUT_ROLE_MAIN_FONT)
        }
        "MainColor" if rgb == "ffffff" => Some(LAYOUT_ROLE_MAIN_ACCENT),
        "SecondaryColor" if rgb == "ffffff" => Some(LAYOUT_ROLE_HUD_BG2),
        // White modulation colour is identity, like white glow.
        "Color2" if rgb == "ffffff" => Some(LAYOUT_ROLE_IDENTITY_WHITE),
        "AlternateRowColor" if rgb == "ffffff" => Some(LAYOUT_ROLE_HUD_BG1),
        _ => None,
    }
}

const LAYOUT_ARRAY_PROPS: [&str; 4] = ["StateColors", "CaptionColors", "Colors", "Text Colors"];
const LAYOUT_SCALAR_PROPS: [&str; 16] = [
    "ShadeColor",
    "GlowColor",
    "HighlightColor",
    "SelectionColor",
    "DisabledColor",
    "OutlineColor",
    "ColumnGridColor",
    "FillColor",
    "TextColor",
    "TitleTextColor",
    "MainColor",
    "SecondaryColor",
    "Color2",
    "BackgroundColor",
    "AlternateRowColor",
    "BorderColor",
];

fn protect_layout_roles(text: &str) -> String {
    if !text.contains("Colors") && !text.contains("GlowColor") && !text.contains("ShadeColor") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        // Scan prop names once; formatting a needle per property per
        // iteration would be quadratic on multi-megabyte layouts.
        let mut found: Option<(usize, &'static str, bool)> = None;
        let mut search = rest;
        let mut offset = 0usize;
        while let Some(i) = search.find("name=\"") {
            let name_start = i + "name=\"".len();
            let Some(name_end) = search[name_start..].find('"') else {
                break;
            };
            let name = &search[name_start..name_start + name_end];
            if let Some(array) = LAYOUT_ARRAY_PROPS.iter().find(|n| **n == name) {
                found = Some((offset + i, array, true));
                break;
            }
            if let Some(scalar) = LAYOUT_SCALAR_PROPS.iter().find(|n| **n == name) {
                found = Some((offset + i, scalar, false));
                break;
            }
            offset += name_start + name_end;
            search = &search[name_start + name_end..];
        }
        let Some((idx, name, is_array)) = found else {
            out.push_str(rest);
            break;
        };
        if is_array {
            let Some(end_rel) = rest[idx..].find("</prop>") else {
                out.push_str(rest);
                break;
            };
            let block_end = idx + end_rel;
            out.push_str(&rest[..idx]);
            // Collect the whole array first: the role of a value
            // depends on the pattern (regular value included).
            let mut values: Vec<String> = Vec::new();
            {
                let mut scan = &rest[idx..block_end];
                while let Some(vstart) = scan.find("<value>") {
                    let value_start = vstart + "<value>".len();
                    let Some(vend_rel) = scan[value_start..].find("</value>") else {
                        break;
                    };
                    let value = &scan[value_start..value_start + vend_rel];
                    values.push(if value.len() == 10 {
                        value[4..].to_ascii_lowercase()
                    } else {
                        String::new()
                    });
                    scan = &scan[value_start + vend_rel..];
                }
            }
            // The object's Comment precedes its drawable: classify
            // neutral StateColors tuples as monochrome glyphs unless
            // the comment names coloured artwork (trait slots,
            // badges, tattoo body parts, Like/Dislike, social icons),
            // whose eb/white multiplier must stay exact.
            let neutral_glyph = name == "StateColors" && {
                let before = &text[..text.len() - rest.len() + idx];
                let tail = &before[before.len().saturating_sub(8000)..];
                let comment = tail
                    .rfind("name=\"Comment\"")
                    .and_then(|i| tail[i..].find("value=\"").map(|v| &tail[i + v + 7..]))
                    .and_then(|v| v.find('"').map(|e| &v[..e]))
                    .unwrap_or("");
                !comment.is_empty()
                    && !matches!(
                        comment,
                        "Like"
                            | "Dislike"
                            | "Magic Icon"
                            | "Drag Here Window"
                            | "CellWindow"
                            | "Twitter Settings Button"
                            | "Facebook Settings Button"
                            | "Platinum Badges"
                            | "Gold Badges"
                            | "Silver Badges"
                            | "Bronze Badges"
                            | "Neck"
                            | "Upper Back"
                            | "Full Back"
                            | "Lower Back"
                            | "Wrist"
                            | "Forearm"
                            | "Bicep"
                            | "Shoulder"
                            | "Belly Button"
                            | "Remove"
                            | "Install"
                    )
            };
            let mut block = &rest[idx..block_end];
            let mut index = 0usize;
            while let Some(vstart) = block.find("<value>") {
                let value_start = vstart + "<value>".len();
                let Some(vend_rel) = block[value_start..].find("</value>") else {
                    break;
                };
                let value = &block[value_start..value_start + vend_rel];
                out.push_str(&block[..value_start]);
                let sentinel = if value.len() == 10 && value[..2].eq_ignore_ascii_case("0x") {
                    layout_role_sentinel(name, index, &value[4..], &values, neutral_glyph)
                } else {
                    None
                };
                match sentinel {
                    Some(sentinel) => {
                        out.push_str(&value[..4]);
                        out.push_str(sentinel);
                    }
                    None => out.push_str(value),
                }
                block = &block[value_start + vend_rel..];
                index += 1;
            }
            out.push_str(block);
            rest = &rest[block_end..];
        } else {
            // Scalar: value="0xAARRGGBB" inside this prop tag.
            let tag_end = rest[idx..].find('>').map(|i| idx + i).unwrap_or(rest.len());
            let tag = &rest[idx..tag_end];
            let replaced = tag.find("value=\"0x").and_then(|v| {
                let start = v + "value=\"".len();
                let value = tag.get(start..start + 10)?;
                if !value[..2].eq_ignore_ascii_case("0x")
                    || !value[2..].chars().all(|c| c.is_ascii_hexdigit())
                {
                    return None;
                }
                // Age current/next (and Vacation Age current) in
                // HUDSimologyPanel: ShadeColor #ebebeb tints the
                // monochrome age-stage glyph and is the Main Font
                // role, not identity modulation. The Comment prop
                // follows ShadeColor in the same object.
                // Same role, wider class: Window dividers and
                // monochrome icons (CAS Fat/Thin/Large/Small, pitch
                // icons, sort arrows, pagoda/column icons...) tint
                // vanilla glyph art with ShadeColor #ebebeb, exactly
                // like the age icons; left as identity they vanished
                // on light surfaces. Panel/container shades (Small
                // Panel, Mode Change Buttons, Input Blocker) and
                // Text/button shades keep identity modulation.
                let age_icon = name == "ShadeColor"
                    && value[4..].eq_ignore_ascii_case("ebebeb")
                    && rest[tag_end..]
                        .get(..400.min(rest.len() - tag_end))
                        .is_some_and(|following| {
                            [
                                "Age current",
                                "Age next",
                                "Vacation Age current",
                                "Divider",
                                "Top Divider",
                                "Fat",
                                "Thin",
                                "Large",
                                "Small",
                                "Long",
                                "Short",
                                "Low Pitch Icon",
                                "High Pitch Icon",
                                "brush hard",
                                "no timeout",
                                "Sort Up",
                                "Sort Down",
                                "Pagoda Short",
                                "Pagoda Long",
                                "Short Column",
                                "Tall Column",
                                "Check Box - Incomplete",
                                "Degree Icon",
                                "ellipsis indicator",
                                "Click me to cheat",
                            ]
                            .iter()
                            .any(|comment| {
                                // Exact comment, except Age current /
                                // Sort prefixes; a prefix match would
                                // catch Small Panel / Long panels.
                                following.contains(&format!("value=\"{comment}\""))
                                    || following.contains(&format!("value=\"{comment} -"))
                                    || following.contains(&format!("value=\"{comment} ("))
                            })
                        });
                let sentinel = if age_icon {
                    LAYOUT_ROLE_MAIN_FONT
                } else {
                    layout_role_sentinel(name, 0, &value[4..], &[], false)?
                };
                Some(format!(
                    "{}{}{}{}",
                    &tag[..start],
                    &value[..4],
                    sentinel,
                    &tag[start + 10..]
                ))
            });
            match replaced {
                Some(new_tag) => {
                    out.push_str(&rest[..idx]);
                    out.push_str(&new_tag);
                }
                None => out.push_str(&rest[..tag_end]),
            }
            rest = &rest[tag_end..];
        }
    }
    out
}

pub fn apply_replacements_original_aware(
    text: &str,
    replacements: &[Replacement],
    is_layout: bool,
) -> String {
    // Case-insensitive marker search without lowercasing a copy of
    // the whole (often multi-megabyte) file.
    let protected = if is_layout {
        protect_layout_roles(text)
    } else {
        protect_duochrome_floods(&protect_drop_shadow_floods(&protect_progress_meters(
            &protect_mood_meter_base(&recode_tick_cross_white(text)),
        )))
    };
    let text = &protected;
    // Hover sentinels restore to the chosen Main Accent (drawable)
    // and pie/Main Font colour (caption), alpha byte already kept.
    let chosen_rgb = |source: &str| {
        replacements
            .iter()
            .find(|(pattern, _, _)| pattern.eq_ignore_ascii_case(source))
            .map(|(_, value, _)| value.trim_start_matches("0x??").to_string())
            .unwrap_or_default()
    };
    let restore = |out: String| {
        out.replace(MOOD_METER_BASE_WHITE, "#ffffff")
            .replace(FLOOD_WHITE_PROTECTED, "rgb(255,255,255)")
            .replace(MATRIX_PROTECTED, "")
            .replace(&format!("rgb{PROGRESS_METER_PROTECTED}("), "rgb(")
            .replace(PROGRESS_METER_PROTECTED, "#")
            .replace(LAYOUT_ROLE_MAIN_ACCENT, &chosen_rgb("0x??7fad2d"))
            .replace(LAYOUT_ROLE_DARK_ACCENT, &chosen_rgb("0x??618422"))
            .replace(LAYOUT_ROLE_LIGHT_ACCENT, &chosen_rgb("0x??9acd3f"))
            .replace(LAYOUT_ROLE_PIE, &chosen_rgb("0x??141414"))
            .replace(LAYOUT_ROLE_MAIN_FONT, &chosen_rgb("0x??ebebeb"))
            .replace(LAYOUT_ROLE_HUD_DARK, &chosen_rgb("0x??444444"))
            .replace(LAYOUT_ROLE_HUD_LIGHT, &chosen_rgb("0x??171717"))
            .replace(LAYOUT_ROLE_HUD_BG2, &chosen_rgb("0x??222222"))
            .replace(LAYOUT_ROLE_HUD_BG1, &chosen_rgb("0x??111111"))
            .replace(LAYOUT_ROLE_FONT_BRIGHT, &chosen_rgb("0x??f0f0f1"))
            .replace(LAYOUT_ROLE_FONT_DARK, &chosen_rgb("0x??f0f0f2"))
            .replace(LAYOUT_ROLE_FONT_DARK_EB, &chosen_rgb("0x??f0f0f3"))
            .replace(LAYOUT_ROLE_IDENTITY_EB, "ebebeb")
            .replace(LAYOUT_ROLE_IDENTITY_WHITE, "ffffff")
            .replace(LAYOUT_ROLE_IDENTITY_444, "444444")
            .replace(LAYOUT_ROLE_IDENTITY_FAFFFF, "faffff")
            .replace(LAYOUT_ROLE_IDENTITY_CDFFFA, "cdfffa")
            .replace(LAYOUT_ROLE_IDENTITY_E9FFF7, "e9fff7")
    };
    let contains_ci = |needle: &[u8]| {
        text.as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle))
    };
    // Original files carry the pink accent in hex or rgb() form
    // (cmar/PrettyPauseFrame patches use rgb floods), or, for
    // layouts, the original-light signature: #545354 text with no
    // #ebebeb and no David green (Arro/Butterbot/gamefreak patch
    // layouts). Sentinel-protected no-tint whites stay exact.
    let original = (contains_ci(b"ffaacc")
        || contains_ci(b"ff80b2")
        || contains_ci(b"rgb(255,170,204)")
        || contains_ci(b"rgb(255,128,178)")
        || contains_ci(b"rgb(255,213,229)")
        || contains_ci(b"cloud-ui-original-patch")
        || (is_layout && contains_ci(b"545354") && !contains_ci(b"ebebeb")))
        && !contains_ci(b"7fad2d");
    if !original {
        return restore(apply_replacements(text, replacements));
    }
    let chosen = |source: &str| {
        replacements
            .iter()
            .find(|(pattern, _, _)| pattern.eq_ignore_ascii_case(source))
            .map(|(_, value, _)| value.clone())
            .unwrap_or_default()
    };
    let mut extended: Vec<Replacement> = replacements.to_vec();
    if is_layout {
        extended.push(rep("0x??ffffff", &chosen("0x??171717")));
        extended.push(rep("0x??f9f9f9", &chosen("0x??222222")));
        extended.push(rep("0x??b3b3b3", &chosen("0x??444444")));
        extended.push(rep("0x??999999", &chosen("0x??444444")));
        extended.push(rep("0x??808080", &chosen("0x??444444")));
        extended.push(rep("0x??ececec", &chosen("0x??444444")));
    } else {
        extended.push(rep("#ffffff", &chosen("#171717")));
        extended.push(rep(
            "rgb(255,255,255)",
            &hex_to_rgb_string(&chosen("#171717")),
        ));
        extended.push(rep("#f9f9f9", &chosen("#222222")));
        extended.push(rep("#b3b3b3", &chosen("#444444")));
        extended.push(rep("#999999", &chosen("#444444")));
        extended.push(rep("#808080", &chosen("#444444")));
        extended.push(rep("#ececec", &chosen("#444444")));
    }
    restore(apply_replacements_raster(text, &extended, replacements))
}

/// Read Colour_Selections.txt choices back. Lines are "Key: value";
/// blank lines, comments and lines without a colon are skipped so
/// files from older/newer tool versions still load.
pub fn parse_colour_selections(text: &str) -> Vec<(String, String)> {
    let mut choices = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || !line.contains(':') {
            continue;
        }
        let (key, value) = line.split_once(':').unwrap();
        let key = key.trim();
        let value = value.trim();
        if !key.is_empty() && !value.is_empty() {
            choices.push((key.to_string(), value.to_string()));
        }
    }
    choices
}

#[derive(PartialEq)]
enum Normalised {
    Number(f64),
    Text(String),
}

fn normalise(value: &str) -> Normalised {
    let value = value.trim().to_lowercase();
    if !value.is_empty() && !value.starts_with('#') {
        if let Ok(number) = value.parse::<f64>() {
            return Normalised::Number(number);
        }
        return Normalised::Text(format!("#{value}"));
    }
    Normalised::Text(value)
}

/// Identify which preset a set of imported choices most likely came
/// from, for Colour_Selections.txt files without a Preset line.
/// Each imported value that exactly matches a preset default scores
/// for that preset (Main Font counts extra, as it separates Dark
/// from Light/Colourful). A preset is only returned when it is the
/// clear winner and at least one match actually discriminates
/// between presets; otherwise None is returned and the current
/// selection is kept.
pub fn infer_preset(choices: &BTreeMap<String, String>) -> Option<&'static str> {
    let defaults = default_colours();
    let mut scores: BTreeMap<&str, i32> = PRESETS.iter().map(|p| (*p, 0)).collect();
    let mut discriminating: BTreeMap<&str, i32> = PRESETS.iter().map(|p| (*p, 0)).collect();

    for (key, preset_defaults) in &defaults {
        // White in every preset, so it can never identify one;
        // ignore it instead of scoring every preset equally.
        if *key == "Needs Bar Background" {
            continue;
        }
        let Some(imported_raw) = choices.get(*key) else {
            continue;
        };
        let imported = normalise(imported_raw);
        let mut distinct: Vec<Normalised> = Vec::new();
        for value in preset_defaults.values() {
            let normalised = normalise(value);
            if !distinct.contains(&normalised) {
                distinct.push(normalised);
            }
        }
        for (preset, default) in preset_defaults {
            if imported == normalise(default) {
                *scores.get_mut(preset).unwrap() += if *key == "Main Font" { 3 } else { 1 };
                if distinct.len() > 1 {
                    *discriminating.get_mut(preset).unwrap() += 1;
                }
            }
        }
    }

    let mut ranked: Vec<&str> = PRESETS.to_vec();
    ranked.sort_by_key(|preset| -scores[preset]);
    let winner = ranked[0];
    let runner_up = scores[ranked[1]];
    if scores[winner] > runner_up && discriminating[winner] > 0 {
        Some(winner)
    } else {
        None
    }
}

pub fn is_valid_hex(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].chars().all(|c| c.is_ascii_hexdigit())
}

pub fn is_valid_opacity(value: &str) -> bool {
    if value.is_empty() {
        return true; // allow empty so the user can delete
    }
    match value.parse::<f64>() {
        Ok(val) => (0.0..=1.0).contains(&val),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colours_for(preset: &str) -> BTreeMap<String, String> {
        let defaults = default_colours();
        let mut colours = BTreeMap::new();
        for (key, presets) in defaults {
            colours.insert(key.to_string(), presets[preset].to_string());
        }
        colours
    }

    #[test]
    fn light_converts_ebebeb_to_545354() {
        let replacements = replacements_svg("Light", &colours_for("Light"));
        assert_eq!(
            apply_replacements("fill:#ebebeb;stroke:rgb(235,235,235)", &replacements),
            "fill:#545354;stroke:rgb(84,83,84)"
        );
    }

    #[test]
    fn colourful_converts_ebebeb_to_545354() {
        let replacements = replacements_svg("Colourful", &colours_for("Colourful"));
        assert_eq!(apply_replacements("#EBEBEB", &replacements), "#545354");
    }

    #[test]
    fn dark_keeps_ebebeb() {
        let replacements = replacements_svg("Dark", &colours_for("Dark"));
        assert_eq!(
            apply_replacements("fill:#ebebeb;stroke:rgb(235,235,235)", &replacements),
            "fill:#ebebeb;stroke:rgb(235,235,235)"
        );
    }

    #[test]
    fn presets_map_like_dark_except_main_font() {
        // Same chosen colours in every preset: role sources recolour
        // identically; only Main Font (#ebebeb source) and the pie
        // highlight (#141414) differ, and preset opacities are kept.
        let defaults = default_colours();
        assert_eq!(defaults["Opacity"]["Light"], "0.75");
        assert_eq!(defaults["Opacity"]["Colourful"], "0.80");
        assert_eq!(defaults["Opacity"]["Dark"], "1");
        assert_eq!(defaults["Main Font"]["Light"], "#545354");
        assert_eq!(defaults["Main Font"]["Colourful"], "#545354");
        assert_eq!(defaults["Main Font"]["Dark"], "#ebebeb");
        let colours = colours_for("Dark");
        let sample =
            "#435c17 #618422 #7fad2d #9acd3f #353535 #333333 #111111 #222222 #171717 #444444";
        let dark = apply_replacements(sample, &replacements_svg("Dark", &colours));
        for preset in ["Light", "Colourful"] {
            assert_eq!(
                apply_replacements(sample, &replacements_svg(preset, &colours)),
                dark
            );
            // With the Dark palette's near-white font the pie
            // highlight keeps its inverse in every mode; with the
            // Light/Colourful #545354 font it is the font itself.
            assert_eq!(
                apply_replacements("#ebebeb #141414", &replacements_svg(preset, &colours)),
                "#ebebeb #141414"
            );
            assert_eq!(
                apply_replacements(
                    "#ebebeb #141414",
                    &replacements_svg(preset, &colours_for(preset))
                ),
                "#545354 #545354"
            );
        }
        assert_eq!(
            apply_replacements("#ebebeb #141414", &replacements_svg("Dark", &colours)),
            "#ebebeb #141414"
        );
    }

    #[test]
    fn mode_defaults_replicate_dark_with_original_light_colourful() {
        // Dark is the PrismUI Green Dark palette exactly (green
        // only in Dark); Light/Colourful replicate that structure
        // with the original Cloud UI lilac values, exactly, with
        // Main Font #545354 and no #141414 inverse.
        let defaults = default_colours();
        let expected: [(&str, &str, &str, &str); 13] = [
            ("Main Font", "#545354", "#545354", "#ebebeb"),
            ("Darkest Accent", "#b179ff", "#b179ff", "#435c17"),
            ("Dark Accent", "#c398ff", "#c398ff", "#618422"),
            ("Main Accent", "#dbb6ff", "#d4b6ff", "#7fad2d"),
            ("Light Accent", "#e7d6ff", "#e7d6ff", "#9acd3f"),
            ("Background Light", "#e7d6ff", "#e7d6ff", "#333333"),
            ("Background Dark", "#d4b6ff", "#d4b6ff", "#333333"),
            ("HUD Background 1", "#f2f2f2", "#c398ff", "#111111"),
            ("HUD Background 2", "#f9f9f9", "#e7d6ff", "#222222"),
            ("HUD Accent Light", "#ffffff", "#f7f0ff", "#171717"),
            ("HUD Accent Dark", "#b3b3b3", "#c398ff", "#444444"),
            ("Loading Bar", "#dbb6ff", "#d4b6ff", "#7fad2d"),
            ("Opacity", "0.75", "0.80", "1"),
        ];
        for (key, light, colourful, dark) in expected {
            assert_eq!(defaults[key]["Light"], light, "{key} Light");
            assert_eq!(defaults[key]["Colourful"], colourful, "{key} Colourful");
            assert_eq!(defaults[key]["Dark"], dark, "{key} Dark");
        }
        // No green accent leaks into Light/Colourful.
        for preset in ["Light", "Colourful"] {
            for key in COLOUR_KEYS {
                assert!(
                    !["#435c17", "#618422", "#7fad2d", "#9acd3f"].contains(&defaults[key][preset]),
                    "{preset} {key} keeps green {}",
                    defaults[key][preset]
                );
            }
        }
    }

    #[test]
    fn opacity_0801_boundary() {
        let mut colours = colours_for("Light");
        colours.insert("Opacity".to_string(), "0.85".to_string());
        let replacements = replacements_svg("Light", &colours);
        assert_eq!(
            apply_replacements("opacity:0.801;opacity:0.8;opacity:0.75", &replacements),
            "opacity:0.85;opacity:0.85;opacity:0.85"
        );
    }

    #[test]
    fn layout_all_state_roles_light_colourful_and_rose() {
        // Every Green Dark state role maps in Light and Colourful
        // exactly as in Dark; only Main Text Color (and opacity,
        // which layouts do not carry) differs. White stays only
        // where it is no-tint identity (GlowColor, ShadeColor) or
        // the Light palette's own HUD Accent Light value; no white
        // hover fill returns.
        let layout = concat!(
            "<prop name=\"StateColors\" count=\"8\">",
            "<value>0xffebebeb</value><value>0xffcac9c9</value>",
            "<value>0xffebebeb</value><value>0xffebebeb</value>",
            "<value>0xff141414</value><value>0xffffffff</value>",
            "<value>0xffe5ffff</value><value>0xff545354</value></prop>",
            "<prop name=\"CaptionColors\" count=\"8\">",
            "<value>0xffffffff</value><value>0xff545354</value>",
            "<value>0xffd8e9fc</value><value>0xffffffff</value>",
            "<value>0xffffffff</value><value>0xffffffff</value>",
            "<value>0xff7fad2d</value><value>0xffffffff</value></prop>",
            "<prop name=\"Colors\" count=\"6\">",
            "<value>0xffebebeb</value><value>0xffffffff</value>",
            "<value>0xffffffff</value><value>0xffffffff</value>",
            "<value>0xff141414</value><value>0xffffffff</value></prop>",
            "<prop name=\"Text Colors\" count=\"8\">",
            "<value>0xffffffff</value><value>0xffffffff</value>",
            "<value>0xffebebeb</value><value>0xffffffff</value>",
            "<value>0xffffffff</value><value>0xff7fad2d</value>",
            "<value>0xff00ff00</value><value>0xff000000</value></prop>",
            "<prop name=\"GlowColor\" value=\"0x32ffffff\" />",
            "<prop name=\"HighlightColor\" value=\"0xffffffff\" />",
            "<prop name=\"SelectionColor\" value=\"0xffffffff\" />",
            "<prop name=\"DisabledColor\" value=\"0xffcac9c9\" />",
            "<prop name=\"FillColor\" value=\"0xffffffff\" />",
            "<prop name=\"TextColor\" value=\"0xffffffff\" />",
            "<prop name=\"MainColor\" value=\"0xffffffff\" />",
            "<prop name=\"SecondaryColor\" value=\"0xffffffff\" />",
            "<prop name=\"ShadeColor\" value=\"0xffffffff\" />"
        );
        for preset in ["Light", "Colourful"] {
            let colours = colours_for(preset);
            let replacements = replacements_layout(preset, &colours);
            let out = apply_replacements_original_aware(layout, &replacements, true);
            // Remaining full-alpha white is the ShadeColor no-tint
            // (the GlowColor no-tint carries 0x32 alpha), plus in
            // Light the HUD Accent Light role itself, whose Light
            // mode value is #ffffff by palette design (Colors
            // background and FillColor, neither is a hover colour).
            let expected_white = if preset == "Light" { 3 } else { 1 };
            assert_eq!(
                out.matches("0xffffffff").count(),
                expected_white,
                "{preset}: {out}"
            );
            let main = colours["Main Accent"].replace('#', "0xff");
            let light = colours["Light Accent"].replace('#', "0xff");
            assert!(out.contains(&main), "{preset}: {out}");
            assert!(out.contains(&light), "{preset}: {out}");
            assert!(out.contains("0xff545354"), "{preset}: {out}");
            assert!(out.contains("0x32"), "{preset}: {out}");
        }
        // Rose on the Colourful base: accent fills follow Rose
        // Main/Light Accent, glyph hover strengthens Rose Main Font
        // #5a3542 to #442832 instead of tinting with the accent.
        let mut rose = colours_for("Colourful");
        for (key, value) in [
            ("Main Font", "#5a3542"),
            ("Main Accent", "#f28bab"),
            ("Light Accent", "#ffc2d4"),
            ("HUD Accent Dark", "#ffa7c3"),
            ("HUD Accent Light", "#ffffff"),
            ("HUD Background 2", "#ffe0e9"),
        ] {
            rose.insert(key.to_string(), value.to_string());
        }
        let replacements = replacements_layout("Colourful", &rose);
        let out = apply_replacements_original_aware(layout, &replacements, true);
        assert!(out.contains("0xfff28bab"), "{out}");
        assert!(out.contains("0xffffc2d4"), "{out}");
        assert!(out.contains("0xff5a3542"), "{out}");
        assert!(out.contains("0xff442832"), "{out}");
        // ShadeColor no-tint plus Rose HUD Accent Light #ffffff
        // (Colors background and FillColor); the GlowColor no-tint
        // carries 0x32 alpha.
        assert_eq!(out.matches("0xffffffff").count(), 3, "{out}");
    }

    #[test]
    fn shop_tab_selected_caption_follows_main_font() {
        // Exact Shop tab CaptionColors (Shop, Shop by Recipes,
        // Sell, Saved Shopping List, In Shopping Cart): regular
        // #ebebeb, hover/selected #ffffff. The selected caption
        // must not stay white on the light selected tab fill in
        // Light/Colourful/Rose; Dark keeps Green Dark exactly.
        let layout = concat!(
            "<prop name=\"CaptionColors\" count=\"8\">",
            "<value>0xffebebeb</value><value>0xff444444</value>",
            "<value>0xffffffff</value><value>0xffebebeb</value>",
            "<value>0xffffffff</value><value>0xffebebeb</value>",
            "<value>0xffebebeb</value><value>0xffebebeb</value></prop>"
        );
        for preset in ["Light", "Colourful"] {
            let colours = colours_for(preset);
            let replacements = replacements_layout(preset, &colours);
            let out = apply_replacements_original_aware(layout, &replacements, true);
            assert!(!out.contains("ffffff"), "{preset}: {out}");
            assert!(!out.contains("ebebeb"), "{preset}: {out}");
            assert!(!out.contains("141414"), "{preset}: {out}");
            // Regular/disabled/pressed/selected-hover follow the
            // Main Font; hover and selected strengthen it.
            assert!(out.contains("0xff545354"), "{preset}: {out}");
            assert!(out.contains("0xff3f3e3f"), "{preset}: {out}");
        }
        // Rose on the Colourful base.
        let mut rose = colours_for("Colourful");
        rose.insert("Main Font".to_string(), "#5a3542".to_string());
        rose.insert("Main Accent".to_string(), "#f28bab".to_string());
        rose.insert("Light Accent".to_string(), "#ffc2d4".to_string());
        let replacements = replacements_layout("Colourful", &rose);
        let out = apply_replacements_original_aware(layout, &replacements, true);
        assert!(!out.contains("ffffff"), "{out}");
        assert!(out.contains("0xff5a3542"), "{out}");
        assert!(out.contains("0xff442832"), "{out}");
        // Dark is exact Green Dark: selected stays white.
        let replacements = replacements_layout("Dark", &colours_for("Dark"));
        let out = apply_replacements_original_aware(layout, &replacements, true);
        assert_eq!(out, layout);
    }

    #[test]
    fn single_pass_no_cascade() {
        // Main Accent chosen as #ebebeb must not be reconverted to Main Font.
        let mut colours = colours_for("Light");
        colours.insert("Main Accent".to_string(), "#ebebeb".to_string());
        let replacements = replacements_svg("Light", &colours);
        assert_eq!(apply_replacements("#7fad2d", &replacements), "#ebebeb");
    }

    #[test]
    fn preview_font_source() {
        let replacements = replacements_svg_preview("Dark", &colours_for("Dark"));
        assert_eq!(apply_replacements("#545354", &replacements), "#ebebeb");
    }

    #[test]
    fn layout_pie_menu_dark_inverts() {
        let replacements = replacements_layout("Dark", &colours_for("Dark"));
        assert_eq!(
            apply_replacements("0xff545355", &replacements),
            "0xff141414"
        );
        let replacements = replacements_layout("Light", &colours_for("Light"));
        assert_eq!(
            apply_replacements("0xff545355", &replacements),
            "0xff545354"
        );
    }

    #[test]
    fn layout_loading_bar_placeholder() {
        let mut colours = colours_for("Light");
        colours.insert("Loading Bar".to_string(), "#123456".to_string());
        let replacements = replacements_layout("Light", &colours);
        assert_eq!(
            apply_replacements("0xff00e5ff 0xff00E5FF", &replacements),
            "0xff123456 0xff123456"
        );
        // Default follows Main Accent.
        let defaults = default_colours();
        for preset in PRESETS {
            assert_eq!(
                defaults["Loading Bar"][preset],
                defaults["Main Accent"][preset]
            );
        }
    }

    #[test]
    fn parse_and_infer_dark() {
        let text = "Main Font: #ebebeb\nDarkest Accent: #435c17\nDark Accent: #618422\nMain Accent: #7fad2d\nLight Accent: #9acd3f\nBackground Light: #333333\nBackground Dark: #333333\nHUD Background 1: #111111\nHUD Background 2: #222222\nHUD Accent Light: #171717\nHUD Accent Dark: #444444\nMISC: #111111\nLoading Bar: #7fad2d\nOpacity: 1\n# comment\nunknown line\n";
        let parsed: BTreeMap<String, String> = parse_colour_selections(text).into_iter().collect();
        assert_eq!(parsed["Main Font"], "#ebebeb");
        assert_eq!(infer_preset(&parsed), Some("Dark"));
    }

    #[test]
    fn infer_light_defaults() {
        assert_eq!(infer_preset(&colours_for("Light")), Some("Light"));
        assert_eq!(infer_preset(&colours_for("Colourful")), Some("Colourful"));
        assert_eq!(infer_preset(&colours_for("Dark")), Some("Dark"));
    }

    #[test]
    fn infer_ambiguous_returns_none() {
        let mut choices = BTreeMap::new();
        choices.insert("Main Font".to_string(), "#545354".to_string());
        assert_eq!(infer_preset(&choices), None);
    }
    #[test]
    fn colour_matrix_recolours() {
        let mut colours = colours_for("Light");
        colours.insert("Dark Accent".to_string(), "#c398ff".to_string());
        let replacements = replacements_svg("Light", &colours);
        // #618422 as a constant-colour feColorMatrix (Dark Accent)
        let svg = "<feColorMatrix type=\"matrix\" values=\"0 0 0 0 0.380392157 0 0 0 0 0.517647059 0 0 0 0 0.133333333 0 0 0 1 0\"/>";
        let out = apply_replacements(svg, &replacements);
        assert!(!out.contains("0.380392157"), "{out}");
        assert!(
            out.contains(&format!("{:.9}", 0xc3 as f64 / 255.0)),
            "{out}"
        );
        // Non-constant matrices are left alone.
        let other = "<feColorMatrix values=\"1 0 0 0 0 0 1 0 0 0 0 0 1 0 0 0 0 0 1 0\"/>";
        assert_eq!(apply_replacements(other, &replacements), other);
    }

    #[test]
    fn layout_green_sources_recolour() {
        // Green Dark sources follow the chosen palette's roles: in
        // Light that is the original lilac family and HUD greys.
        let colours = colours_for("Light");
        let replacements = replacements_layout("Light", &colours);
        assert_eq!(
            apply_replacements("0xff7fad2d 0xff9acd3f 0xff444444", &replacements),
            "0xffdbb6ff 0xffe7d6ff 0xffb3b3b3"
        );
    }
    #[test]
    fn original_files_recolour_light_sources() {
        // Original Cowplant atlas (pink, no green): white/light greys
        // follow the Dark HUD colours instead of staying white.
        let replacements = replacements_svg("Dark", &colours_for("Dark"));
        let original = "fill:#ffaacc;fill:#ffffff;fill:#f9f9f9;fill:#b3b3b3;fill:#ececec";
        assert_eq!(
            apply_replacements_original_aware(original, &replacements, false),
            "fill:#7fad2d;fill:#171717;fill:#222222;fill:#444444;fill:#444444"
        );
        // David's file (green present): intentional white stays white.
        let davids = "fill:#7fad2d;fill:#ffffff;fill:#171717";
        assert_eq!(
            apply_replacements_original_aware(davids, &replacements, false),
            "fill:#7fad2d;fill:#ffffff;fill:#171717"
        );
        // Original layout likewise, alpha preserved.
        let layout = replacements_layout("Dark", &colours_for("Dark"));
        assert_eq!(
            apply_replacements_original_aware("0xffffaacc 0xb3ffffff 0xfff9f9f9", &layout, true),
            "0xff7fad2d 0xb3171717 0xff222222"
        );
    }

    #[test]
    fn mood_meter_base_stays_white_everywhere() {
        let replacements = replacements_svg("Dark", &colours_for("Dark"));
        // Patch copy: marker keeps original detection (other whites
        // recolour) while the Mood Meter Base stays #ffffff.
        let patch = "<!-- cloud-ui-original-patch --><g inkscape:label=\"Mood Meter Base\" style=\"fill:#ffffff\"><rect id=\"rect2\" style=\"fill:#ffffff\"/><rect id=\"rect2-8\" style=\"fill:#ffffff\"/></g><rect style=\"fill:#ffffff\"/>";
        let out = apply_replacements_original_aware(patch, &replacements, false);
        assert_eq!(out.matches("#ffffff").count(), 3, "{out}");
        assert!(out.contains("fill:#171717"), "{out}");
        // Former pink source in the group also ends white, not accent.
        let pink = patch.replace("#ffffff", "#ffaacc");
        let out = apply_replacements_original_aware(&pink, &replacements, false);
        assert_eq!(out.matches("#ffffff").count(), 3, "{out}");
        // David's file: white base untouched, green still recolours.
        let davids = "<g inkscape:label=\"Mood Meter Base\" style=\"fill:#ffffff\"><rect id=\"rect2\" style=\"fill:#ffffff\"/></g><rect style=\"fill:#7fad2d\"/>";
        let out = apply_replacements_original_aware(davids, &replacements, false);
        assert_eq!(out.matches("#ffffff").count(), 2, "{out}");
    }

    #[test]
    fn layout_alpha_preserved_and_svg_pie() {
        let colours = colours_for("Light");
        let replacements = replacements_layout("Light", &colours);
        assert_eq!(
            apply_replacements("0xb3618422 0x00618422 0xff7fad2d", &replacements),
            "0xb3c398ff 0x00c398ff 0xffdbb6ff"
        );
        let svg = replacements_svg("Dark", &colours_for("Dark"));
        assert_eq!(
            apply_replacements("#141414 #00e5ff", &svg),
            "#141414 #7fad2d"
        );
        let svg = replacements_svg("Light", &colours);
        assert_eq!(apply_replacements("#141414", &svg), "#545354");
    }
    #[test]
    fn layout_hover_white_follows_dark_roles() {
        // Colourful: all-white StateColors is no-tint over coloured
        // artwork (trait icons) and stays white in every state;
        // CaptionColors hover white on a black shadow regular
        // becomes Main Font.
        let replacements = replacements_layout("Colourful", &colours_for("Colourful"));
        let layout = concat!(
            "<prop name=\"StateColors\" count=\"8\">",
            "<value>0xffffffff</value><value>0xff444444</value>",
            "<value>0xffffffff</value><value>0xffffffff</value>",
            "<value>0xffffffff</value><value>0xff444444</value>",
            "<value>0xffffffff</value><value>0xffffffff</value></prop>",
            "<prop name=\"CaptionColors\" count=\"8\">",
            "<value>0xff000000</value><value>0xff444444</value>",
            "<value>0xffffffff</value><value>0xffffffff</value>",
            "<value>0xff000000</value><value>0xff444444</value>",
            "<value>0xffffffff</value><value>0xff000000</value></prop>",
            "<prop name=\"ShadeColor\" value=\"0xffffffff\" />"
        );
        let out = apply_replacements_original_aware(layout, &replacements, true);
        assert_eq!(out.matches("0xff545354").count(), 3, "{out}");
        // Remaining whites: the six white StateColors values
        // (no-tint over the drawable) and ShadeColor no-tint.
        assert_eq!(out.matches("0xffffffff").count(), 7, "{out}");
        // Dark: trait-style all-white stays exact, caption hover
        // white becomes the pie inverse, and the 15%-alpha caption
        // state follows Main Font at full alpha.
        let replacements = replacements_layout("Dark", &colours_for("Dark"));
        let out = apply_replacements_original_aware(layout, &replacements, true);
        assert_eq!(out.matches("0xff141414").count(), 3, "{out}");
        assert_eq!(
            apply_replacements("0x26444444 0x260a244d 0xb3444444", &replacements),
            "0xffebebeb 0xffebebeb 0xb3444444"
        );
    }

    #[test]
    fn glyph_ebebeb_white_141414_states() {
        // Options Okay/Cancel IconDrawable pattern and Restore
        // Defaults caption/drawable patterns from Green Dark.
        let layout = concat!(
            "<prop name=\"StateColors\" count=\"8\">",
            "<value>0xffebebeb</value><value>0xff444444</value>",
            "<value>0xffffffff</value><value>0xff141414</value>",
            "<value>0xffffffff</value><value>0xff444444</value>",
            "<value>0xffffffff</value><value>0xff141414</value></prop>",
            "<prop name=\"CaptionColors\" count=\"8\">",
            "<value>0xffebebeb</value><value>0xff444444</value>",
            "<value>0xff141414</value><value>0xffffffff</value>",
            "<value>0xff141414</value><value>0xff444444</value>",
            "<value>0xffebebeb</value><value>0xffebebeb</value></prop>",
            "<prop name=\"StateColors\" count=\"8\">",
            "<value>0xffebebeb</value><value>0xff444444</value>",
            "<value>0xffebebeb</value><value>0xffffffff</value>",
            "<value>0xffebebeb</value><value>0xff444444</value>",
            "<value>0xff7fad2d</value><value>0xffffffff</value></prop>",
            "<prop name=\"GlowColor\" value=\"0xffffffff\" />",
            "<prop name=\"ShadeColor\" value=\"0xffffffff\" />"
        );
        // Dark preserves Green Dark exactly.
        let out = apply_replacements_original_aware(
            layout,
            &replacements_layout("Dark", &colours_for("Dark")),
            true,
        );
        assert_eq!(out, layout);
        // Light: regular Main Font #545354, hover/pressed/selected
        // strengthened #3f3e3f, never white or Light Accent.
        let out = apply_replacements_original_aware(
            layout,
            &replacements_layout("Light", &colours_for("Light")),
            true,
        );
        assert!(out.contains("0xff3f3e3f"), "{out}");
        assert!(!out.contains("0xffe7d6ff"), "{out}");
        // Rose: check glyph #442832 on the pressed Light Accent
        // fill, Restore text strengthens the same way, accent
        // selected-hover stays Rose Main Accent, glow/shade white.
        let mut rose = colours_for("Colourful");
        for (key, value) in [
            ("Main Font", "#5a3542"),
            ("Main Accent", "#f28bab"),
            ("Light Accent", "#ffc2d4"),
            ("HUD Accent Dark", "#ffa7c3"),
        ] {
            rose.insert(key.to_string(), value.to_string());
        }
        let out = apply_replacements_original_aware(
            layout,
            &replacements_layout("Colourful", &rose),
            true,
        );
        assert_eq!(out.matches("0xff442832").count(), 11, "{out}");
        assert!(out.contains("0xfff28bab"), "{out}");
        assert!(!out.contains("0xffffc2d4"), "{out}");
        assert_eq!(out.matches("0xffffffff").count(), 2, "{out}");
    }

    #[test]
    fn trait_all_white_no_tint() {
        // Trait icon button: all-white StateColors plus white glow
        // and shade over coloured artwork stay white in Rose.
        let layout = concat!(
            "<prop name=\"StateColors\" count=\"8\">",
            "<value>0xffffffff</value><value>0xffffffff</value>",
            "<value>0xffffffff</value><value>0xffffffff</value>",
            "<value>0xffffffff</value><value>0xffffffff</value>",
            "<value>0xffffffff</value><value>0xffffffff</value></prop>",
            "<prop name=\"GlowColor\" value=\"0xffffffff\" />",
            "<prop name=\"ShadeColor\" value=\"0xffffffff\" />"
        );
        let mut rose = colours_for("Colourful");
        rose.insert("Main Accent".to_string(), "#f28bab".to_string());
        rose.insert("Dark Accent".to_string(), "#d95d82".to_string());
        let out = apply_replacements_original_aware(
            layout,
            &replacements_layout("Colourful", &rose),
            true,
        );
        assert_eq!(out, layout);
    }

    #[test]
    fn neutral_artwork_tuple_stays_exact() {
        // Neutral eb/white/grey StateColors is a tint over coloured
        // artwork, not a glyph palette: exact in Rose, and eb
        // ShadeColor does not become a dark multiply.
        let layout = concat!(
            "<prop name=\"StateColors\" count=\"8\">",
            "<value>0xffebebeb</value><value>0xff444444</value>",
            "<value>0xffffffff</value><value>0xffffffff</value>",
            "<value>0xffffffff</value><value>0xff444444</value>",
            "<value>0xffffffff</value><value>0xffffffff</value></prop>",
            "<prop name=\"ShadeColor\" value=\"0xffebebeb\" />"
        );
        let mut rose = colours_for("Colourful");
        rose.insert("Main Font".to_string(), "#5a3542".to_string());
        rose.insert("Main Accent".to_string(), "#f28bab".to_string());
        let out = apply_replacements_original_aware(
            layout,
            &replacements_layout("Colourful", &rose),
            true,
        );
        assert_eq!(out, layout);
    }

    #[test]
    fn misc_control_removed() {
        assert!(!COLOUR_KEYS.contains(&"MISC"));
        assert!(!default_colours().contains_key("MISC"));
        // Former MISC sources follow HUD Background 1.
        let colours = colours_for("Dark");
        let svg = replacements_svg("Dark", &colours);
        assert_eq!(
            apply_replacements("#5c5c5c #cccccc #e6e6e6", &svg),
            "#111111 #111111 #111111"
        );
        let layout = replacements_layout("Dark", &colours);
        assert_eq!(
            apply_replacements("0xffcccccc 0xff5c5c5c", &layout),
            "0xff111111 0xff111111"
        );
    }

    #[test]
    fn embedded_png_recolours_only_filtered_palette_pixels() {
        // Embedded raster pixels recolour only when the image
        // carries a filter and the pixel is an exact PrismUI Green
        // Dark palette colour. Unfiltered rasters, anti-aliasing
        // greys and original pink pixels stay untouched.
        let colours = colours_for("Colourful");
        let svg = replacements_svg("Colourful", &colours);
        // 4x1 PNG: #7fad2d and #444444 palette pixels, then
        // #919191 anti-aliasing grey and #ffaacc original pink.
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAABCAYAAAD5PA/NAAAAGklEQVR4nGOoX6v738XF5f/EiRP//1915j8ATLkKSrFDKokAAAAASUVORK5CYII=";
        let unfiltered = format!("<image href=\"data:image/png;base64,{png}\"/>");
        assert_eq!(
            apply_replacements_original_aware(&unfiltered, &svg, false),
            unfiltered
        );
        let filtered = format!(
            "<image filter=\"url(#prismui_recolour_7fad2d)\" href=\"data:image/png;base64,{png}\"/>"
        );
        let out = apply_replacements_original_aware(&filtered, &svg, false);
        assert!(!out.contains(png), "{out}");
        // A filtered image with only non-palette pixels is untouched.
        let artwork = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAAEklEQVR4nGOYOHHi//+rzvwHABl6BidurqquAAAAAElFTkSuQmCC";
        let filtered_artwork = format!(
            "<g filter=\"url(#filter1)\"><image href=\"data:image/png;base64,{artwork}\"/></g>"
        );
        assert_eq!(
            apply_replacements_original_aware(&filtered_artwork, &svg, false),
            filtered_artwork
        );
    }

    #[test]
    fn colour_sweep_near_role_sources() {
        // Rose in Colourful: every near-role source identified by
        // the full Base UI sweep follows its palette role, including
        // the Grid outer rect once recoded to the Main Accent source
        // in Build/Buy, alpha-hex suffixes, and feColorMatrix rows
        // separated by XML entities.
        let mut rose = colours_for("Colourful");
        for (key, value) in [
            ("Main Font", "#5a3542"),
            ("Main Accent", "#f28bab"),
            ("Light Accent", "#ffc2d4"),
            ("HUD Background 1", "#fff5f7"),
            ("HUD Background 2", "#ffe0e9"),
            ("HUD Accent Light", "#ffffff"),
            ("HUD Accent Dark", "#ffa7c3"),
        ] {
            rose.insert(key.to_string(), value.to_string());
        }
        let svg = replacements_svg("Colourful", &rose);
        assert_eq!(
            apply_replacements(
                "#fcfcfc #b3b3b3 #f9f9f9 #7fae2d #121212 #151515 #919191ff #585858 rgb(151,151,151)",
                &svg
            ),
            "#5a3542 #ffa7c3 #ffe0e9 #f28bab #fff5f7 #ffffff #ffa7c3ff #f28bab rgb(255,167,195)"
        );
        let matrix = "values=\"0 0 0 0 0.26666666666666666&#10;0 0 0 0 0.26666666666666666&#10;0 0 0 0 0.26666666666666666&#10;0 0 0 1 0\" feColorMatrix";
        let out = apply_replacements(matrix, &svg);
        assert!(out.contains("0.654901961"), "{out}");
        let layout = replacements_layout("Colourful", &rose);
        assert_eq!(
            apply_replacements("0xff7f7f7f 0xff909090 0xfffcfcfc", &layout),
            "0xffffa7c3 0xffffa7c3 0xff5a3542"
        );
    }
    #[test]
    fn second_heavy_sweep_greys_and_light_font_logic() {
        // Remaining role greys follow HUD Accent Dark; #666666 is an
        // icon/border grey, not text, so it no longer brightens to
        // the Main Font in Dark. The original blue glow follows Dark
        // Accent in layouts.
        let mut rose = colours_for("Colourful");
        for (key, value) in [
            ("Main Font", "#5a3542"),
            ("Dark Accent", "#d95d82"),
            ("HUD Background 1", "#fff5f7"),
            ("HUD Accent Light", "#ffffff"),
            ("HUD Accent Dark", "#ffa7c3"),
        ] {
            rose.insert(key.to_string(), value.to_string());
        }
        let svg = replacements_svg("Colourful", &rose);
        assert_eq!(
            apply_replacements(
                "#666666 #4d4d4d #575757 #3d3d3d #414141 #9b9b9b #e8e8e8 rgb(89,87,87) rgb(163,163,163)",
                &svg
            ),
            "#ffa7c3 #ffa7c3 #ffa7c3 #ffa7c3 #ffa7c3 #ffa7c3 #5a3542 rgb(255,167,195) rgb(255,167,195)"
        );
        let layout = replacements_layout("Colourful", &rose);
        assert_eq!(
            apply_replacements("0x947999d3 0x66fffefe 0xffbdbdbd 0xff2f2b2b", &layout),
            "0x94d95d82 0x66ffffff 0xffffa7c3 0xfffff5f7"
        );
        // Ocean sits on Colourful with a near-white Main Font: glyph
        // states follow Dark logic (hover white, pressed inverse),
        // not the strengthened near-white that vanished on the Light
        // Accent fill.
        let mut ocean = colours_for("Colourful");
        for (key, value) in [
            ("Main Font", "#eaf4ff"),
            ("Main Accent", "#1f8ac0"),
            ("Light Accent", "#5db9e8"),
        ] {
            ocean.insert(key.to_string(), value.to_string());
        }
        let shop = "<prop name=\"CaptionColors\" count=\"8\">\
            <value>0xffebebeb</value><value>0xff444444</value>\
            <value>0xffffffff</value><value>0xff141414</value>\
            <value>0xffffffff</value><value>0xff444444</value>\
            <value>0xffffffff</value><value>0xff141414</value></prop>";
        let out = apply_replacements_original_aware(
            shop,
            &replacements_layout("Colourful", &ocean),
            true,
        );
        assert!(out.contains("0xffeaf4ff"), "{out}");
        assert!(out.contains("0xffffffff"), "{out}");
        assert!(out.contains("0xff150b00"), "{out}");
        assert!(!out.contains("0xffb0b7bf"), "{out}");
        // Pie highlight in SVG follows the same light-font logic.
        let pie = apply_replacements("#141414", &replacements_svg("Colourful", &ocean));
        assert_eq!(pie, "#150b00");
    }

    #[test]
    fn progress_meter_artwork_and_fixed_bar_colours() {
        // Rose exactly as exported: the labelled meter artwork must
        // stay near-white/grey so the layout tint alone colours the
        // bar (Loading Bar #f28bab fill, fixed #555555 track shade),
        // instead of the sweep mapping it to the Main Font/HUD roles
        // and darkening the fill to a burgundy tip on a mauve track.
        let mut rose = colours_for("Colourful");
        for (key, value) in [
            ("Main Font", "#5a3542"),
            ("Darkest Accent", "#e72f68"),
            ("Dark Accent", "#ec5d89"),
            ("Main Accent", "#f28bab"),
            ("Light Accent", "#f7b8cc"),
            ("Background Light", "#ffe5ec"),
            ("Background Dark", "#ffd0dd"),
            ("HUD Background 1", "#fff5f7"),
            ("HUD Background 2", "#ffe0e9"),
            ("HUD Accent Light", "#ffffff"),
            ("HUD Accent Dark", "#ffa7c3"),
            ("Loading Bar", "#f28bab"),
        ] {
            rose.insert(key.to_string(), value.to_string());
        }
        let atlas = "<rect style=\"fill:#fcfcfc\" inkscape:label=\"Coloured progress meter\" />\
            <rect style=\"opacity:0.5;fill:#e6e6e6\" inkscape:label=\"Progress meter background\" />\
            <rect style=\"fill:#e8e8e8\" inkscape:label=\"Coloured progress meter\" />\
            <path style=\"fill:#fcfcfc\" />";
        let out =
            apply_replacements_original_aware(atlas, &replacements_svg("Colourful", &rose), false);
        assert!(
            out.contains("fill:#fcfcfc\" inkscape:label=\"Coloured"),
            "{out}"
        );
        assert!(out.contains("fill:#e6e6e6"), "{out}");
        assert!(out.contains("fill:#e8e8e8"), "{out}");
        // The unlabelled tick/cross glyph still follows Main Font.
        assert!(out.contains("<path style=\"fill:#5a3542\" />"), "{out}");
        // Loading layout: placeholder follows Loading Bar, the track
        // shade stays fixed #555555, in Rose and every mode default.
        for (preset, colours, loading) in [
            ("Colourful", rose.clone(), "0xfff28bab"),
            ("Light", colours_for("Light"), "0xffdbb6ff"),
            ("Colourful", colours_for("Colourful"), "0xffd4b6ff"),
            ("Dark", colours_for("Dark"), "0xff7fad2d"),
        ] {
            let layout = "<prop name=\"ShadeColor\" value=\"0xff00e5ff\" />\
                <prop name=\"MainColor\" value=\"0xff00e5ff\" />\
                <prop name=\"ShadeColor\" value=\"0xff555555\" />";
            let out = apply_replacements_original_aware(
                layout,
                &replacements_layout(preset, &colours),
                true,
            );
            assert_eq!(out.matches(loading).count(), 2, "{preset}: {out}");
            assert!(out.contains("0xff555555"), "{preset}: {out}");
        }
        // Needs, interaction progress and age bars are recoded in the
        // Base UI to the relationship bar green #8cff5c, which no
        // palette role remaps, so it is identical in every preset.
        for (preset, colours) in [
            ("Colourful", rose),
            ("Light", colours_for("Light")),
            ("Colourful", colours_for("Colourful")),
            ("Dark", colours_for("Dark")),
        ] {
            let out = apply_replacements_original_aware(
                "<prop name=\"ShadeColor\" value=\"0xff8cff5c\" />\
                 <prop name=\"MainColor\" value=\"0xff8cff5c\" />",
                &replacements_layout(preset, &colours),
                true,
            );
            assert_eq!(out.matches("0xff8cff5c").count(), 2, "{preset}: {out}");
        }
    }
    #[test]
    fn semantic_audit_roles() {
        // Full semantic role audit of the PrismUI Green Dark sources
        // against Light/Colourful/Dark/Rose/gallery outputs.
        let mut rose = colours_for("Colourful");
        for (key, value) in [
            ("Main Font", "#5a3542"),
            ("Darkest Accent", "#b23a5e"),
            ("Dark Accent", "#d95d82"),
            ("Main Accent", "#f28bab"),
            ("Light Accent", "#ffc2d4"),
            ("HUD Background 1", "#fff5f7"),
            ("HUD Background 2", "#ffe0e9"),
            ("HUD Accent Light", "#ffffff"),
            ("HUD Accent Dark", "#ffa7c3"),
        ] {
            rose.insert(key.to_string(), value.to_string());
        }
        // Household funds: Simoleons box #171717 follows HUD Accent
        // Light and the funds text #ebebeb follows Main Font, in
        // every mode (Rose white box, dark-rose text).
        let svg = replacements_svg("Colourful", &rose);
        assert_eq!(apply_replacements("#171717", &svg), "#ffffff");
        assert_eq!(
            apply_replacements("#171717", &replacements_svg("Light", &colours_for("Light"))),
            "#ffffff"
        );
        assert_eq!(
            apply_replacements(
                "#171717",
                &replacements_svg("Colourful", &colours_for("Colourful"))
            ),
            "#f7f0ff"
        );
        assert_eq!(
            apply_replacements("#171717", &replacements_svg("Dark", &colours_for("Dark"))),
            "#171717"
        );
        let funds = "<prop name=\"TextColor\" value=\"0xffebebeb\" />";
        let out = apply_replacements_original_aware(
            funds,
            &replacements_layout("Colourful", &rose),
            true,
        );
        assert_eq!(out, "<prop name=\"TextColor\" value=\"0xff5a3542\" />");
        // Residual Edit Town pink, exact rgb() disabled/duochrome
        // greys, near-accent typos and stray plumbob facets.
        assert_eq!(
            apply_replacements(
                "#ff6699 rgb(202,201,201) rgb(197,197,197) rgb(164,164,164) \
                 rgb(169,167,167) rgb(132,132,132) #97c93d #80aa2b #3c4f1a \
                 #536e22 #5b7c20",
                &svg
            ),
            "#d95d82 rgb(255,167,195) rgb(255,167,195) rgb(255,167,195) \
             rgb(255,167,195) rgb(255,167,195) #ffc2d4 #f28bab #b23a5e \
             #d95d82 #d95d82"
        );
        // Neutral drop-shadow floods keep their authored tone; the
        // accent flood in the same filter still follows Main Accent,
        // and duochrome floods outside Drop Shadow still recolour.
        let shadow = "<filter inkscape:label=\"Drop Shadow\">\
            <feFlood flood-color=\"#111111\" /><feFlood flood-color=\"rgb(68,68,68)\" />\
            <feFlood flood-color=\"#7fad2d\" /></filter>\
            <filter inkscape:label=\"Duochrome\">\
            <feFlood flood-color=\"rgb(68,68,68)\" /></filter>";
        let out = apply_replacements_original_aware(shadow, &svg, false);
        assert!(out.contains("flood-color=\"#111111\""), "{out}");
        assert_eq!(out.matches("rgb(68,68,68)").count(), 1, "{out}");
        assert!(out.contains("flood-color=\"#f28bab\""), "{out}");
        assert!(out.contains("rgb(255,167,195)"), "{out}");
        // Layout: ff6699, disabled blue-greys in neutral tuples,
        // white accent-glyph states, glow near-white identity,
        // grey captions, text/fill outliers.
        let layout = concat!(
            "<prop name=\"CaptionColors\" count=\"8\">",
            "<value>0xffff6699</value><value>0xff444444</value>",
            "<value>0xffffffff</value><value>0xffff6699</value>",
            "<value>0xffff6699</value><value>0xff444444</value>",
            "<value>0xffff6699</value><value>0xffff6699</value></prop>",
            "<prop name=\"StateColors\" count=\"8\">",
            "<value>0xffebebeb</value><value>0xff7a89a2</value>",
            "<value>0xffebebeb</value><value>0xffffffff</value>",
            "<value>0xffffffff</value><value>0xffffffff</value>",
            "<value>0xffffffff</value><value>0xffffffff</value></prop>",
            "<prop name=\"StateColors\" count=\"8\">",
            "<value>0xff7fad2d</value><value>0xff444444</value>",
            "<value>0xff7fad2d</value><value>0xffffffff</value>",
            "<value>0xffffffff</value><value>0xff444444</value>",
            "<value>0xff7fad2d</value><value>0xffffffff</value></prop>",
            "<prop name=\"StateColors\" count=\"8\">",
            "<value>0xffffffff</value><value>0xffcac9c9</value>",
            "<value>0xffebebeb</value><value>0xff7fad2d</value>",
            "<value>0xff7fad2d</value><value>0xffffffff</value>",
            "<value>0xff7fad2d</value><value>0xff7fad2d</value></prop>",
            "<prop name=\"CaptionColors\" count=\"8\">",
            "<value>0xff676767</value><value>0xff444444</value>",
            "<value>0xff141414</value><value>0xff676767</value>",
            "<value>0xff676767</value><value>0xff444444</value>",
            "<value>0xff676767</value><value>0xff676767</value></prop>",
            "<prop name=\"GlowColor\" value=\"0xfffaffff\" />",
            "<prop name=\"GlowColor\" value=\"0x4fcdfffa\" />",
            "<prop name=\"TextColor\" value=\"0xff474747\" />",
            "<prop name=\"FillColor\" value=\"0xffb0b0b0\" />",
            "<prop name=\"FillColor\" value=\"0xffd9ebed\" />"
        );
        let out = apply_replacements_original_aware(
            layout,
            &replacements_layout("Colourful", &rose),
            true,
        );
        assert!(!out.contains("ff6699"), "{out}");
        assert!(out.contains("0xffd95d82"), "{out}");
        assert!(!out.contains("7a89a2"), "{out}");
        // Disabled blue-grey and disabled white follow HUD Accent
        // Dark; white pressed/selected glyph states strengthen the
        // Rose Main Font instead of staying white on Light Accent.
        assert!(out.contains("0xffffa7c3"), "{out}");
        assert!(out.contains("0xff442832"), "{out}");
        // White-regular zodiac glyph follows Main Font; glow
        // near-whites stay identity; grey caption follows Main Font
        // with strengthened pressed state; text/fill outliers map.
        assert!(out.contains("0xff5a3542"), "{out}");
        assert!(out.contains("0xfffaffff"), "{out}");
        assert!(out.contains("0x4fcdfffa"), "{out}");
        assert!(!out.contains("676767"), "{out}");
        assert!(!out.contains("474747"), "{out}");
        assert!(!out.contains("b0b0b0"), "{out}");
        assert!(!out.contains("d9ebed"), "{out}");
        // Dark keeps Green Dark glyph states exactly.
        let dark = apply_replacements_original_aware(
            layout,
            &replacements_layout("Dark", &colours_for("Dark")),
            true,
        );
        assert!(dark.contains("0xffffffff"), "{dark}");
        assert!(!dark.contains("ff6699"), "{dark}");
        // Patch equivalence: rgb() pink detects an original file,
        // all-white no-tint StateColors stay exact inside it, and
        // original-light patch layouts (545354, no ebebeb/green)
        // map remaining white surfaces to HUD Accent Light while
        // blue-grey disabled/hover states follow their roles.
        let patch_svg = "<filter><feFlood flood-color=\"rgb(255,170,204)\" />            <feFlood flood-color=\"rgb(255,255,255)\" /></filter>";
        let out = apply_replacements_original_aware(
            patch_svg,
            &replacements_svg("Dark", &colours_for("Dark")),
            false,
        );
        assert!(out.contains("rgb(127,173,45)"), "{out}");
        assert!(out.contains("rgb(23,23,23)"), "{out}");
        let patch_layout = concat!(
            "<prop name=\"StateColors\" count=\"8\">",
            "<value>0xffffffff</value><value>0xffcac9c9</value>",
            "<value>0xffffffff</value><value>0xffffffff</value>",
            "<value>0xffffffff</value><value>0xffcac9c9</value>",
            "<value>0xffffffff</value><value>0xffffffff</value></prop>",
            "<prop name=\"StateColors\" count=\"8\">",
            "<value>0xff545354</value><value>0xff808fa9</value>",
            "<value>0xff545354</value><value>0xffffffff</value>",
            "<value>0xff545354</value><value>0xff808fa9</value>",
            "<value>0xff4c69c4</value><value>0xffffffff</value></prop>",
            "<prop name=\"FillColor\" value=\"0xffffffff\" />",
            "<prop name=\"Color2\" value=\"0xffffffff\" />"
        );
        let out = apply_replacements_original_aware(
            patch_layout,
            &replacements_layout("Dark", &colours_for("Dark")),
            true,
        );
        // Six no-tint whites, two Dark pressed white glyphs and
        // Color2 white stay exact; FillColor follows HUD Accent
        // Light. Before the identity sentinel the six no-tint
        // whites became 0xff171717 in this original layout.
        assert_eq!(out.matches("0xffffffff").count(), 9, "{out}");
        assert!(out.contains("0xff171717"), "{out}");
        assert!(!out.contains("808fa9"), "{out}");
        assert!(!out.contains("4c69c4"), "{out}");
        assert_eq!(apply_replacements("#c9c9c9", &svg), "#ffa7c3");
    }

    #[test]
    fn age_panel_icons_and_bar_follow_roles() {
        // HUDSimologyPanel age-stage icons: ShadeColor #ebebeb is
        // Green Dark's Main Font tinting a monochrome glyph. It was
        // protected as identity modulation, so the icons stayed
        // near-white in Light/Colourful/Rose. The age FillBar
        // MainColor is recoded #8cff5c in the Base UI (it was
        // #7fad2d, hence Rose pink before that recode) and its
        // white SecondaryColor track follows HUD Background 2.
        let layout = "<prop name=\"MainColor\" value=\"0xff8cff5c\" />\
            <prop name=\"SecondaryColor\" value=\"0xffffffff\" />\
            <prop name=\"ShadeColor\" value=\"0xffebebeb\" />\
            <prop name=\"Comment\" value=\"Age current - Destination\" />\
            <prop name=\"ShadeColor\" value=\"0xffebebeb\" />\
            <prop name=\"Comment\" value=\"Age next\" />\
            <prop name=\"ShadeColor\" value=\"0xffebebeb\" />\
            <prop name=\"Comment\" value=\"Vacation Age current\" />\
            <prop name=\"ShadeColor\" value=\"0xffebebeb\" />\
            <prop name=\"Comment\" value=\"Small Panel\" />";
        for (preset, colours, font, track) in [
            ("Light", colours_for("Light"), "0xff545354", "0xfff9f9f9"),
            (
                "Colourful",
                colours_for("Colourful"),
                "0xff545354",
                "0xffe7d6ff",
            ),
            ("Dark", colours_for("Dark"), "0xffebebeb", "0xff222222"),
        ] {
            let out = apply_replacements_original_aware(
                layout,
                &replacements_layout(preset, &colours),
                true,
            );
            assert_eq!(
                out.matches(font).count(),
                if preset == "Dark" { 4 } else { 3 },
                "{preset}: {out}"
            );
            assert!(out.contains("0xff8cff5c"), "{preset}: {out}");
            assert!(out.contains(track), "{preset}: {out}");
            // Panel ShadeColor #ebebeb stays identity.
            assert_eq!(
                out.matches("0xffebebeb").count(),
                if preset == "Dark" { 4 } else { 1 },
                "{preset}: {out}"
            );
        }
        let mut rose = colours_for("Colourful");
        rose.insert("Main Font".to_string(), "#5a3542".to_string());
        rose.insert("HUD Background 2".to_string(), "#ffe0e9".to_string());
        let out = apply_replacements_original_aware(
            layout,
            &replacements_layout("Colourful", &rose),
            true,
        );
        assert_eq!(out.matches("0xff5a3542").count(), 3, "{out}");
        assert!(out.contains("0xff8cff5c"), "{out}");
        assert!(out.contains("0xffffe0e9"), "{out}");
    }

    #[test]
    fn full_sweep_patch_white_tick_cross_and_hud_opacity() {
        // Patch copies with no pink/green signature carry the
        // cloud-ui-original-patch marker: white surfaces follow HUD
        // Accent Light, while labelled Tick/Cross white glyphs
        // follow the Main Font like David's #fcfcfc equivalents.
        // The HUDSimDisplay Main - Background element now carries
        // the opacity:0.75 marker (it was fill-opacity:1), so the
        // Opacity control reaches it in every preset.
        let svg = "<!-- cloud-ui-original-patch -->            <rect style=\"fill:#ffffff\" inkscape:label=\"Main CASt background sections\" />            <path style=\"fill:#ffffff\" inkscape:label=\"Tick\" />            <path style=\"fill:#ffffff\" inkscape:label=\"Cross\" />            <path style=\"display:inline;opacity:0.75;fill:#111111\" inkscape:label=\"Main - Background\" />";
        for (preset, surface, font, bg, opacity) in [
            ("Light", "#ffffff", "#545354", "#f2f2f2", "opacity:0.75"),
            ("Colourful", "#f7f0ff", "#545354", "#c398ff", "opacity:0.80"),
            ("Dark", "#171717", "#ebebeb", "#111111", "opacity:1"),
        ] {
            let colours = colours_for(preset);
            let out =
                apply_replacements_original_aware(svg, &replacements_svg(preset, &colours), false);
            assert_eq!(out.matches(font).count(), 2, "{preset}: {out}");
            assert!(out.contains(&format!("fill:{surface}")), "{preset}: {out}");
            assert!(
                out.contains(&format!("{opacity};fill:{bg}")),
                "{preset}: {out}"
            );
        }
        let mut rose = colours_for("Colourful");
        rose.insert("Main Font".to_string(), "#5a3542".to_string());
        rose.insert("HUD Accent Light".to_string(), "#ffffff".to_string());
        rose.insert("HUD Background 1".to_string(), "#fff5f7".to_string());
        rose.insert("Opacity".to_string(), "0.75".to_string());
        let out =
            apply_replacements_original_aware(svg, &replacements_svg("Colourful", &rose), false);
        assert_eq!(out.matches("#5a3542").count(), 2, "{out}");
        assert!(out.contains("opacity:0.75;fill:#fff5f7"), "{out}");
    }

    #[test]
    fn layout_glyph_states_and_check_cross_hover() {
        // Neutral monochrome glyph tuples (Accept/Cancel/Jelly
        // arrows) and original #545354 category tuples: regular
        // follows Main Font, hover/pressed/selected white follows
        // FONT_BRIGHT (strengthened Main Font in Light/Colourful/
        // Rose, white in Dark), disabled follows HUD Accent Dark.
        // Coloured-art tuples (Like) stay exact. Take All #111111
        // caption/glyph follows FONT_DARK; CellFormat Colors hover
        // text #c0c0c0 follows HUD Accent Dark with white cell
        // background identity.
        let layout = "<prop name=\"Comment\" value=\"Accept\" />\
            <prop name=\"StateColors\" count=\"8\">\
            <value>0xffebebeb</value><value>0xff444444</value>\
            <value>0xffffffff</value><value>0xffffffff</value>\
            <value>0xffffffff</value><value>0xff444444</value>\
            <value>0xffffffff</value><value>0xffffffff</value></prop>\
            <prop name=\"Comment\" value=\"Like\" />\
            <prop name=\"StateColors\" count=\"8\">\
            <value>0xffebebeb</value><value>0xff444444</value>\
            <value>0xffffffff</value><value>0xffffffff</value>\
            <value>0xffffffff</value><value>0xff444444</value>\
            <value>0xffffffff</value><value>0xffffffff</value></prop>\
            <prop name=\"Comment\" value=\"TOPS\" />\
            <prop name=\"StateColors\" count=\"8\">\
            <value>0xff545354</value><value>0xffcac9c9</value>\
            <value>0xff545354</value><value>0xffffffff</value>\
            <value>0xffffffff</value><value>0xffcac9c9</value>\
            <value>0xffffffff</value><value>0xff545354</value></prop>\
            <prop name=\"CaptionColors\" count=\"8\">\
            <value>0xff111111</value><value>0xff444444</value>\
            <value>0xff111111</value><value>0xffffffff</value>\
            <value>0xff111111</value><value>0xff444444</value>\
            <value>0xff111111</value><value>0xff111111</value></prop>\
            <prop name=\"Colors\" count=\"8\">\
            <value>0xff000000</value><value>0xffffffff</value>\
            <value>0xffc0c0c0</value><value>0xffffffff</value>\
            <value>0xff000000</value><value>0xff9acd3f</value>\
            <value>0xff000000</value><value>0xffffffff</value></prop>";
        // Light: font #545354, bright/dark #3f3e3f, HUD dark #b3b3b3.
        let out = apply_replacements_original_aware(
            layout,
            &replacements_layout("Light", &colours_for("Light")),
            true,
        );
        // Accept regular + TOPS regular/hover/pressed-eb = 4 font.
        assert_eq!(out.matches("0xff545354").count(), 4, "{out}");
        // Accept hover/pressed/selected/sel-hover/sel-pressed (5) +
        // TOPS pressed/selected/sel-hover (3) + Take All 5 = 13.
        assert_eq!(out.matches("0xff3f3e3f").count(), 14, "{out}");
        // Disabled: Accept 2 + TOPS 2 + caption 2 + Colors hover 1.
        assert_eq!(out.matches("0xffb3b3b3").count(), 7, "{out}");
        // Like art tuple exact + Colors white bg x3.
        assert_eq!(out.matches("0xffebebeb").count(), 1, "{out}");
        assert_eq!(out.matches("0xffffffff").count(), 8, "{out}");
        // Dark exact for glyph tuples: eb/white/444 preserved,
        // Take All #111111 -> #141414, TOPS -> eb/white/444.
        let out = apply_replacements_original_aware(
            layout,
            &replacements_layout("Dark", &colours_for("Dark")),
            true,
        );
        assert_eq!(out.matches("0xffebebeb").count(), 5, "{out}");
        assert_eq!(out.matches("0xff141414").count(), 6, "{out}");
        assert!(!out.contains("0xff545354"), "{out}");
        // Rose: font #5a3542, bright/dark #442832.
        let mut rose = colours_for("Colourful");
        rose.insert("Main Font".to_string(), "#5a3542".to_string());
        rose.insert("HUD Accent Dark".to_string(), "#ffa7c3".to_string());
        let out = apply_replacements_original_aware(
            layout,
            &replacements_layout("Colourful", &rose),
            true,
        );
        assert_eq!(out.matches("0xff5a3542").count(), 4, "{out}");
        assert_eq!(out.matches("0xff442832").count(), 14, "{out}");
    }

    #[test]
    fn svg_sweep_floods_and_shadow_matrices() {
        // Residual rgb() floods follow their roles; white duochrome
        // flood stays white even in an original-detected file;
        // rgb(204,204,204) duochrome secondary follows HUD Accent
        // Dark; neutral Drop Shadow matrix stays authored while an
        // accent matrix in the same filter recolours.
        let svg = "<!-- cloud-ui-original-patch -->\
            <filter inkscape:label=\"Duochrome\">\
            <feFlood flood-color=\"rgb(255,255,255)\"/>\
            <feFlood flood-color=\"rgb(204,204,204)\"/>\
            <feFlood flood-color=\"rgb(84,83,84)\"/>\
            <feFlood flood-color=\"rgb(255,116,172)\"/>\
            <feFlood flood-color=\"rgb(169,168,168)\"/></filter>\
            <filter inkscape:label=\"Drop Shadow\">\
            <feColorMatrix values=\"0 0 0 0 0.26666667 0 0 0 0 0.26666667 0 0 0 0 0.26666667 0 0 0 1 0\"/>\
            <feColorMatrix values=\"0 0 0 0 0.49803922 0 0 0 0 0.67843137 0 0 0 0 0.17647059 0 0 0 1 0\"/></filter>\
            <rect style=\"fill:#ffffff\"/>";
        let out = apply_replacements_original_aware(
            svg,
            &replacements_svg("Dark", &colours_for("Dark")),
            false,
        );
        assert!(out.contains("flood-color=\"rgb(255,255,255)\""), "{out}");
        assert!(out.contains("flood-color=\"rgb(68,68,68)\""), "{out}");
        assert!(out.contains("flood-color=\"rgb(235,235,235)\""), "{out}");
        assert!(out.contains("flood-color=\"rgb(97,132,34)\""), "{out}");
        assert_eq!(out.matches("rgb(68,68,68)").count(), 2, "{out}");
        assert!(out.contains("0.26666667"), "{out}");
        assert!(out.contains("fill:#171717"), "{out}");
        let out = apply_replacements_original_aware(
            svg,
            &replacements_svg("Light", &colours_for("Light")),
            false,
        );
        assert!(out.contains("flood-color=\"rgb(255,255,255)\""), "{out}");
        assert!(out.contains("flood-color=\"rgb(84,83,84)\""), "{out}");
        assert!(out.contains("0.26666667"), "{out}");
    }

    #[test]
    fn needs_bar_background_placeholder_and_white_default() {
        assert_eq!(COLOUR_KEYS.len(), 13);
        assert_eq!(COLOUR_KEYS[12], "Needs Bar Background");
        for preset in PRESETS {
            assert_eq!(default_colours()["Needs Bar Background"][preset], "#ffffff");
        }
        // Chosen colour reaches both placeholder forms, alpha kept.
        let mut colours = colours_for("Dark");
        colours.insert("Needs Bar Background".to_string(), "#123abc".to_string());
        assert_eq!(
            apply_replacements(
                "fill:#e500ff;flood:rgb(229,0,255)",
                &replacements_svg("Dark", &colours)
            ),
            "fill:#123abc;flood:rgb(18,58,188)"
        );
        assert_eq!(
            apply_replacements(
                "0xffe500ff 0x80E500FF",
                &replacements_layout("Dark", &colours)
            ),
            "0xff123abc 0x80123abc"
        );
        // A palette saved before the control existed (key absent)
        // means white, never an empty replacement.
        colours.remove("Needs Bar Background");
        assert_eq!(
            apply_replacements("fill:#e500ff", &replacements_svg("Dark", &colours)),
            "fill:#ffffff"
        );
        assert_eq!(
            apply_replacements("0xffe500ff", &replacements_layout("Dark", &colours)),
            "0xffffffff"
        );
        // Inference ignores the key: white (or any value) for it
        // alone identifies no preset, and it does not disturb a
        // palette that otherwise matches one.
        let mut only_needs = BTreeMap::new();
        only_needs.insert("Needs Bar Background".to_string(), "#ffffff".to_string());
        assert_eq!(infer_preset(&only_needs), None);
        let mut dark = colours_for("Dark");
        dark.insert("Needs Bar Background".to_string(), "#123abc".to_string());
        assert_eq!(infer_preset(&dark), Some("Dark"));
    }

    #[test]
    fn career_title_falls_back_only_on_near_identical_collision() {
        // Colourful: Dark Accent == HUD Background 1 (#c398ff).
        assert_eq!(
            career_title_colour(&colours_for("Colourful")),
            "#545354"
        );
        // Dark keeps the PrismUI green; Light keeps its Dark Accent.
        assert_eq!(career_title_colour(&colours_for("Dark")), "#618422");
        assert_eq!(career_title_colour(&colours_for("Light")), "#c398ff");
        // A Rose custom at 1.34:1 is legible and stays Dark Accent.
        let mut rose = colours_for("Colourful");
        rose.insert("Dark Accent".to_string(), "#ec5d89".to_string());
        rose.insert("HUD Background 1".to_string(), "#df90a9".to_string());
        rose.insert("Main Font".to_string(), "#5a3542".to_string());
        assert!(contrast_ratio("#ec5d89", "#df90a9") > CAREER_TITLE_MIN_CONTRAST);
        assert_eq!(career_title_colour(&rose), "#ec5d89");
        // A custom collision triggers; Main Font colliding too
        // falls through to black/white by contrast.
        let mut custom = colours_for("Dark");
        custom.insert("Dark Accent".to_string(), "#123456".to_string());
        custom.insert("HUD Background 1".to_string(), "#123456".to_string());
        assert_eq!(career_title_colour(&custom), "#ebebeb");
        custom.insert("Main Font".to_string(), "#123456".to_string());
        assert_eq!(career_title_colour(&custom), "#ffffff");
    }

    #[test]
    fn career_title_rewrite_touches_only_the_two_titles() {
        let layout = concat!(
            "<prop name=\"ControlID\" value=\"0x09190b14\" />",
            "<prop name=\"TextColor\" value=\"0xffc398ff\" />",
            "<prop name=\"GlowColor\" value=\"0xffc398ff\" />",
            "<prop name=\"ControlID\" value=\"0x06525f03\" />",
            "<prop name=\"TextColor\" value=\"0x80c398ff\" />",
            "<prop name=\"TextColor\" value=\"0xffc398ff\" />"
        );
        assert_eq!(
            apply_career_title_colour(layout, "#545354"),
            concat!(
                "<prop name=\"ControlID\" value=\"0x09190b14\" />",
                "<prop name=\"TextColor\" value=\"0xff545354\" />",
                "<prop name=\"GlowColor\" value=\"0xffc398ff\" />",
                "<prop name=\"ControlID\" value=\"0x06525f03\" />",
                "<prop name=\"TextColor\" value=\"0x80545354\" />",
                "<prop name=\"TextColor\" value=\"0xffc398ff\" />"
            )
        );
    }
}
