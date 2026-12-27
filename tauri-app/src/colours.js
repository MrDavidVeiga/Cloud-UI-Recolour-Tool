// Pure colour-palette logic for the Cloud UI Recolour Tool.
//
// The base preset replicates one structure in three modes: Dark is
// David_Mtv/VeigaSims' PrismUI Green Dark exactly (green accents),
// and Light/Colourful are that same structure with the original
// Cloud UI Light/Colourful colours in place of the green ones
// (lilac accents). Applying the base preset or switching its mode
// uses those static values exactly; no shade generation overwrites
// them. Gallery/custom palettes keep their own accents when the
// mode changes and only transform font, surfaces and opacity.

export const COLOUR_KEYS = [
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

// The background behind the in-game needs bars. It is not derived
// from the accent: every built-in palette defaults it to white and
// accent regeneration / mode transforms preserve the chosen value.
export const NEEDS_BAR_BACKGROUND_DEFAULT = "#ffffff";
// The fixed green fill of the needs bars themselves, used by the
// contrast checker against the chosen background.
export const NEEDS_FILL = "#8cff5c";

export const PRESETS = ["Light", "Colourful", "Dark"];

export const MODE_OPACITY = { Light: "0.75", Colourful: "0.80", Dark: "1" };

export const SURFACE_KEYS = [
  "Background Light",
  "Background Dark",
  "HUD Background 1",
  "HUD Background 2",
  "HUD Accent Light",
  "HUD Accent Dark",
];

// The PrismUI Green Dark palette itself: the Dark mode, exactly.
export const PRISM_GREEN_DARK = {
  "Main Font": "#ebebeb",
  "Darkest Accent": "#435c17",
  "Dark Accent": "#618422",
  "Main Accent": "#7fad2d",
  "Light Accent": "#9acd3f",
  "Background Light": "#333333",
  "Background Dark": "#333333",
  "HUD Background 1": "#111111",
  "HUD Background 2": "#222222",
  "HUD Accent Light": "#171717",
  "HUD Accent Dark": "#444444",
  "Loading Bar": "#7fad2d",
  "Needs Bar Background": "#ffffff",
};

// The original Cloud UI Light palette, replicated into the Dark
// structure: lilac accents, neutral HUD, Main Font #545354 (no
// #141414 inverse; that exists only in Dark, as the inverse of
// #ebebeb). The original had no Loading Bar control; it follows
// the Main Accent. The original MISC value was #cccccc; the MISC
// control was removed, so former-MISC sources follow HUD
// Background 1.
export const ORIGINAL_LIGHT = {
  "Main Font": "#545354",
  "Darkest Accent": "#b179ff",
  "Dark Accent": "#c398ff",
  "Main Accent": "#dbb6ff",
  "Light Accent": "#e7d6ff",
  "Background Light": "#e7d6ff",
  "Background Dark": "#d4b6ff",
  "HUD Background 1": "#f2f2f2",
  "HUD Background 2": "#f9f9f9",
  "HUD Accent Light": "#ffffff",
  "HUD Accent Dark": "#b3b3b3",
  "Loading Bar": "#dbb6ff",
  "Needs Bar Background": "#ffffff",
};

// The original Cloud UI Colourful palette, replicated the same way:
// lilac accents with the HUD tinted by the accent family. Original
// MISC was #c398ff; former-MISC sources follow HUD Background 1.
export const ORIGINAL_COLOURFUL = {
  "Main Font": "#545354",
  "Darkest Accent": "#b179ff",
  "Dark Accent": "#c398ff",
  "Main Accent": "#d4b6ff",
  "Light Accent": "#e7d6ff",
  "Background Light": "#e7d6ff",
  "Background Dark": "#d4b6ff",
  "HUD Background 1": "#c398ff",
  "HUD Background 2": "#e7d6ff",
  "HUD Accent Light": "#f7f0ff",
  "HUD Accent Dark": "#c398ff",
  "Loading Bar": "#d4b6ff",
  "Needs Bar Background": "#ffffff",
};

// The base preset in each mode, exactly as defined: green only in
// Dark, original lilac in Light/Colourful.
export const BASE_PALETTES_BY_MODE = {
  Light: ORIGINAL_LIGHT,
  Colourful: ORIGINAL_COLOURFUL,
  Dark: PRISM_GREEN_DARK,
};

export function basePaletteForMode(mode) {
  return { ...(BASE_PALETTES_BY_MODE[mode] || PRISM_GREEN_DARK) };
}

// Ready-made palettes, in their original first-made colours
// (except Rose HUD Accent Dark). Each one sits on its defined
// base mode (Colourful for Ocean, Rose,
// Sunset, Forest and Lavender; Dark only for Mono), which keeps the
// pie-menu text logic and the exported Preset line working as
// before; the exact colours travel in Colour_Selections.txt.
// Applying one replaces the whole palette, so no hue from the
// previous palette is left behind.
export const GALLERY_PRESETS = [
  { name: "Ocean", base: "Colourful", opacity: "1", colours: {
    "Main Font": "#eaf4ff", "Darkest Accent": "#0b3d66", "Dark Accent": "#14639e",
    "Main Accent": "#1f8ac0", "Light Accent": "#5db9e8", "Background Light": "#16324a",
    "Background Dark": "#102636", "HUD Background 1": "#0a1a28", "HUD Background 2": "#14334d",
    "HUD Accent Light": "#1b425f", "HUD Accent Dark": "#3d6a8a", "Loading Bar": "#1f8ac0", "Needs Bar Background": "#ffffff" } },
  { name: "Rose", base: "Colourful", opacity: "0.75", colours: {
    "Main Font": "#5a3542", "Darkest Accent": "#b23a5e", "Dark Accent": "#d95d82",
    "Main Accent": "#f28bab", "Light Accent": "#ffc2d4", "Background Light": "#ffe5ec",
    "Background Dark": "#ffd0dd", "HUD Background 1": "#fff5f7", "HUD Background 2": "#ffe0e9",
    "HUD Accent Light": "#ffffff", "HUD Accent Dark": "#ffa7c3", "Loading Bar": "#f28bab", "Needs Bar Background": "#ffffff" } },
  { name: "Sunset", base: "Colourful", opacity: "0.80", colours: {
    "Main Font": "#5c3320", "Darkest Accent": "#b34a12", "Dark Accent": "#e06a1f",
    "Main Accent": "#f59a3c", "Light Accent": "#ffc46b", "Background Light": "#ffe3ba",
    "Background Dark": "#ffd29a", "HUD Background 1": "#ffb877", "HUD Background 2": "#ffcf9e",
    "HUD Accent Light": "#fff1de", "HUD Accent Dark": "#e08a4c", "Loading Bar": "#f59a3c", "Needs Bar Background": "#ffffff" } },
  { name: "Forest", base: "Colourful", opacity: "1", colours: {
    "Main Font": "#e8f5e9", "Darkest Accent": "#123d2a", "Dark Accent": "#1d5c3d",
    "Main Accent": "#2e8b57", "Light Accent": "#66c48a", "Background Light": "#1c3328",
    "Background Dark": "#15291f", "HUD Background 1": "#0d1f16", "HUD Background 2": "#1e3a2c",
    "HUD Accent Light": "#274a38", "HUD Accent Dark": "#4a7a5f", "Loading Bar": "#2e8b57", "Needs Bar Background": "#ffffff" } },
  { name: "Lavender", base: "Colourful", opacity: "0.75", colours: {
    "Main Font": "#463a5e", "Darkest Accent": "#6d4fa1", "Dark Accent": "#8f6fc4",
    "Main Accent": "#b79ce0", "Light Accent": "#d9c8f5", "Background Light": "#ece4fa",
    "Background Dark": "#ddcff5", "HUD Background 1": "#f7f3ff", "HUD Background 2": "#e9e0fa",
    "HUD Accent Light": "#ffffff", "HUD Accent Dark": "#a68fc9", "Loading Bar": "#b79ce0", "Needs Bar Background": "#ffffff" } },
  { name: "Mono", base: "Dark", opacity: "1", colours: {
    "Main Font": "#f0f0f0", "Darkest Accent": "#3a3a3a", "Dark Accent": "#5a5a5a",
    "Main Accent": "#8a8a8a", "Light Accent": "#c4c4c4", "Background Light": "#2e2e2e",
    "Background Dark": "#262626", "HUD Background 1": "#141414", "HUD Background 2": "#242424",
    "HUD Accent Light": "#333333", "HUD Accent Dark": "#666666", "Loading Bar": "#8a8a8a", "Needs Bar Background": "#ffffff" } },
];

// The Light/Colourful/Dark tabs are the defaults (PrismUI Green
// Dark, original lilac Light/Colourful); they are not dropdown
// entries. The preset dropdown lists only the gallery palettes and
// the user's saved presets.
export const BASE_PRESET = {
  name: "PrismUI Green",
  base: "Dark",
  opacity: "1",
  colours: PRISM_GREEN_DARK,
};

export const PRESET_PALETTES = [...GALLERY_PRESETS];

// ---------- Colour helpers (ported from utils.py) ----------

export function hexToRgbString(hex) {
  const h = hex.replace(/^#/, "");
  const r = parseInt(h.slice(0, 2), 16);
  const g = parseInt(h.slice(2, 4), 16);
  const b = parseInt(h.slice(4, 6), 16);
  return `rgb(${r},${g},${b})`;
}

// Same inversion as the Rust backend (colours.rs invert_hex), used for
// the pie-menu highlighted text colour in the Dark preset.
export function invertHex(hex) {
  const h = hex.replace(/^#/, "");
  const part = (i) => {
    const value = parseInt(h.slice(i, i + 2), 16);
    return (255 - (Number.isNaN(value) ? 0 : value))
      .toString(16)
      .padStart(2, "0");
  };
  return `#${part(0)}${part(2)}${part(4)}`;
}

// Python colorsys.rgb_to_hls / hls_to_rgb equivalents
function rgbToHls(r, g, b) {
  const maxc = Math.max(r, g, b);
  const minc = Math.min(r, g, b);
  const sumc = maxc + minc;
  const rangec = maxc - minc;
  const l = sumc / 2;
  if (minc === maxc) return [0, l, 0];
  let s;
  if (l <= 0.5) s = rangec / sumc;
  else s = rangec / (2 - sumc);
  const rc = (maxc - r) / rangec;
  const gc = (maxc - g) / rangec;
  const bc = (maxc - b) / rangec;
  let h;
  if (r === maxc) h = bc - gc;
  else if (g === maxc) h = 2 + rc - bc;
  else h = 4 + gc - rc;
  h = ((h / 6) % 1 + 1) % 1;
  return [h, l, s];
}

function hlsToRgb(h, l, s) {
  const m2 = l <= 0.5 ? l * (1 + s) : l + s - l * s;
  const m1 = 2 * l - m2;
  if (s === 0) return [l, l, l];
  const hue = (m1v, m2v, huev) => {
    huev = ((huev % 1) + 1) % 1;
    if (huev < 1 / 6) return m1v + (m2v - m1v) * huev * 6;
    if (huev < 1 / 2) return m2v;
    if (huev < 2 / 3) return m1v + (m2v - m1v) * (2 / 3 - huev) * 6;
    return m1v;
  };
  return [hue(m1, m2, h + 1 / 3), hue(m1, m2, h), hue(m1, m2, h - 1 / 3)];
}

function parseHex(hex) {
  const h = hex.replace(/^#/, "");
  return [
    parseInt(h.slice(0, 2), 16) / 255,
    parseInt(h.slice(2, 4), 16) / 255,
    parseInt(h.slice(4, 6), 16) / 255,
  ];
}

function toHex(r, g, b) {
  const part = (v) => Math.trunc(v * 255).toString(16).padStart(2, "0");
  return `#${part(r)}${part(g)}${part(b)}`;
}

function toHexRounded(r, g, b) {
  const part = (v) => Math.round(v * 255).toString(16).padStart(2, "0");
  return `#${part(r)}${part(g)}${part(b)}`;
}

// Accent family from a Main Accent: [Light, Main, Dark, Darkest].
// From the Prism green #7fad2d this reproduces the Green Dark family
// exactly (#9acd3f / #618422 / #435c17).
export function generateShades(inputHex) {
  const [r, g, b] = parseHex(inputHex);
  const [h, lOrig, s] = rgbToHls(r, g, b);
  const lLight = Math.min(lOrig + 0.1, 1);
  const lDark = Math.max(0, lOrig - 0.1);
  const lDarkest = Math.max(0, lOrig - 0.2);
  const light = hlsToRgb(h, lLight, s);
  const dark = hlsToRgb(h, lDark, s);
  const darkest = hlsToRgb(h, lDarkest, s);
  return [toHex(...light), inputHex, toHex(...dark), toHex(...darkest)];
}

// Background/HUD surfaces for a mode, derived from the Main Accent's
// hue so they always carry the palette's own tonality (green surfaces
// for the Prism green accent, rose for a rose accent, and so on)
// instead of keeping another palette's colours. Each surface keeps
// the accent hue at a fixed lightness with capped saturation, which
// keeps pastel surfaces pastel even for a saturated accent and keeps
// the #545354 Main Font readable on them. Dark keeps the neutral
// Green Dark surfaces exactly.
const SURFACE_RECIPES = {
  Light: {
    "Background Light": [0.90, 0.45],
    "Background Dark": [0.84, 0.50],
    "HUD Background 1": [0.95, 0.25],
    "HUD Background 2": [0.98, 0.20],
    "HUD Accent Light": [1, 0],
    "HUD Accent Dark": [0.70, 0.35],
  },
  Colourful: {
    "Background Light": [0.88, 0.55],
    "Background Dark": [0.80, 0.60],
    "HUD Background 1": [0.72, 0.55],
    "HUD Background 2": [0.88, 0.55],
    "HUD Accent Light": [0.96, 0.45],
    "HUD Accent Dark": [0.72, 0.55],
  },
};

export function generateSurfaceColours(mainAccent, mode) {
  if (mode === "Dark") {
    const surfaces = {};
    for (const key of SURFACE_KEYS) surfaces[key] = PRISM_GREEN_DARK[key];
    return surfaces;
  }
  const recipe = SURFACE_RECIPES[mode] || SURFACE_RECIPES.Colourful;
  const [h, , s] = rgbToHls(...parseHex(mainAccent));
  const surfaces = {};
  for (const key of SURFACE_KEYS) {
    const [lightness, maxSaturation] = recipe[key];
    surfaces[key] = toHexRounded(
      ...hlsToRgb(h, lightness, Math.min(s, maxSaturation)),
    );
  }
  return surfaces;
}

// Transform a palette into a mode: the accent family and the Loading
// Bar stay exactly as they are, the Main Font becomes the mode's font
// (#545354 in Light/Colourful, #ebebeb in Dark) and the surfaces are
// generated from the palette's own Main Accent.
export function coloursForMode(colours, mode) {
  return {
    ...colours,
    // Not accent- or mode-derived: preserved exactly (old palettes
    // without the key fall back to the white default).
    "Needs Bar Background":
      colours["Needs Bar Background"] || NEEDS_BAR_BACKGROUND_DEFAULT,
    "Main Font": mode === "Dark" ? "#ebebeb" : "#545354",
    ...generateSurfaceColours(colours["Main Accent"], mode),
  };
}

// The three mode defaults of the base preset, exactly as defined
// above: Dark is the PrismUI Green Dark palette, Light/Colourful
// are the original Cloud UI palettes. Nothing is generated or
// overwritten when a mode is applied.
export const DEFAULT_COLOURS = (() => {
  const byMode = BASE_PALETTES_BY_MODE;
  const defaults = {};
  for (const key of COLOUR_KEYS) {
    defaults[key] = {
      Light: byMode.Light[key],
      Colourful: byMode.Colourful[key],
      Dark: byMode.Dark[key],
    };
  }
  defaults["Opacity"] = { ...MODE_OPACITY };
  return defaults;
})();

// Regenerate a palette from a new Main Accent (the basic Main Accent
// control): the accent family and the mode's surfaces follow the new
// accent, so no surface keeps the previous palette's hue. Colours the
// user edited explicitly in the detailed controls (customKeys) are
// preserved; the Main Font, a custom Loading Bar and the Needs Bar
// Background (never accent-derived) are preserved too. The Loading Bar follows the accent only while it still equals
// the previous Main Accent.
export function regenerateFromAccent(colours, mainAccent, mode, customKeys = new Set()) {
  const shades = generateShades(mainAccent);
  const shadeKeys = ["Light Accent", "Main Accent", "Dark Accent", "Darkest Accent"];
  const next = { ...colours };
  shadeKeys.forEach((key, i) => {
    if (key === "Main Accent" || !customKeys.has(key)) next[key] = shades[i];
  });
  const surfaces = generateSurfaceColours(mainAccent, mode);
  for (const key of SURFACE_KEYS) {
    if (!customKeys.has(key)) next[key] = surfaces[key];
  }
  if (!next["Needs Bar Background"]) {
    next["Needs Bar Background"] = NEEDS_BAR_BACKGROUND_DEFAULT;
  }
  if (
    !customKeys.has("Loading Bar") &&
    colours["Loading Bar"] === colours["Main Accent"]
  ) {
    next["Loading Bar"] = mainAccent;
  }
  return next;
}

// ---------- Contrast checker ----------
// Non-blocking readability warnings for the text/background pairs
// the generated UI actually uses. The strengthened Main Font is
// the hover/pressed/selected caption shade in Light/Colourful
// (25% toward black, matching the layout colour map); in Dark the
// hover/selected caption is white and the pressed caption is the
// #141414 inverse of #ebebeb.

export function strengthenHex(hex, amount = 0.25) {
  const [r, g, b] = parseHex(hex);
  return toHexRounded(r * (1 - amount), g * (1 - amount), b * (1 - amount));
}

export function relativeLuminance(hex) {
  const channel = (value) =>
    value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  const [r, g, b] = parseHex(hex).map(channel);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrastRatio(foreground, background) {
  const a = relativeLuminance(foreground);
  const b = relativeLuminance(background);
  const [lighter, darker] = a >= b ? [a, b] : [b, a];
  return (lighter + 0.05) / (darker + 0.05);
}

// Gallery palettes such as Ocean and Forest sit on the Colourful
// base but carry a near-white Main Font on dark surfaces; their
// glyph/text states follow the Dark logic (hover white, pressed
// inverse), decided by the font colour itself. Mirrors colours.rs.
// The career panel title is Dark Accent, and the Runtime Palette
// copies its colour to the shift-days weekday letters. When Dark
// Accent nearly matches HUD Background 1 (Colourful: both #c398ff)
// title and days vanish on the panel, so generation writes those
// two title elements in Main Font instead and the preview mirrors
// it. Only a near-identical collision triggers this: palettes that
// are merely low-contrast but legible (David's Rose custom, 1.34:1)
// keep their Dark Accent title. Mirrors colours.rs.
export const CAREER_TITLE_MIN_CONTRAST = 1.25;

export function careerTitleColour(colours) {
  const darkAccent = colours["Dark Accent"];
  const background = colours["HUD Background 1"];
  const mainFont = colours["Main Font"];
  if (contrastRatio(darkAccent, background) >= CAREER_TITLE_MIN_CONTRAST) {
    return darkAccent;
  }
  if (contrastRatio(mainFont, background) >= CAREER_TITLE_MIN_CONTRAST) {
    return mainFont;
  }
  return contrastRatio("#000000", background) >=
    contrastRatio("#ffffff", background)
    ? "#000000"
    : "#ffffff";
}

export function isLightColour(hex) {
  return relativeLuminance(hex) > 0.35;
}

export function contrastChecks(colours, mode) {
  const mainFont = colours["Main Font"];
  const strengthened = strengthenHex(mainFont);
  const darkLogic = mode === "Dark" || isLightColour(mainFont);
  const hoverText = darkLogic ? "#ffffff" : strengthened;
  const selectedText = darkLogic ? "#ffffff" : strengthened;
  const pressedText = darkLogic ? invertHex(mainFont) : strengthened;
  const pairs = [
    ["Main Font on HUD Background 1", mainFont, colours["HUD Background 1"]],
    ["Main Font on HUD Background 2", mainFont, colours["HUD Background 2"]],
    ["Main Font on Background Light", mainFont, colours["Background Light"]],
    ["Main Font on Background Dark", mainFont, colours["Background Dark"]],
    // The household funds text sits on the Simoleons box, whose
    // background follows HUD Accent Light.
    ["Funds text on HUD Accent Light", mainFont, colours["HUD Accent Light"]],
    ["Hover text on Main Accent", hoverText, colours["Main Accent"]],
    ["Selected tab text on Light Accent", selectedText, colours["Light Accent"]],
    ["Pressed text on Light Accent", pressedText, colours["Light Accent"]],
    // The needs bars fill with a fixed green on a track that is
    // white by default (1.27:1, the original look), so this pair
    // only warns when the chosen background approaches the fill
    // colour itself and the fill would disappear.
    [
      "Needs fill on Needs Bar Background",
      NEEDS_FILL,
      colours["Needs Bar Background"] || NEEDS_BAR_BACKGROUND_DEFAULT,
      1.15,
    ],
  ];
  return pairs.map(([label, foreground, background, floor = 3]) => {
    const ratio = contrastRatio(foreground, background);
    // 3:1 is the floor for the large/bold UI captions checked
    // here; the original Light/Colourful palettes sit above it,
    // while white-on-light-accent invisible text falls well below.
    return { label, foreground, background, ratio, ok: ratio >= floor };
  });
}

export function contrastWarnings(colours, mode) {
  return contrastChecks(colours, mode)
    .filter((check) => !check.ok)
    .sort((a, b) => a.ratio - b.ratio);
}

// ---------- Palette undo/redo history ----------
// Snapshots are plain JSON state (mode, colours, opacity, custom
// keys, selected preset). Rapid edits with the same coalesce key
// (colour-picker drags, hex typing, opacity slider) collapse into
// one history entry; a new edit after undo clears the redo stack.

const cloneSnapshot = (snapshot) => JSON.parse(JSON.stringify(snapshot));

export class PaletteHistory {
  constructor(initial, limit = 100) {
    this.limit = limit;
    this.entries = [cloneSnapshot(initial)];
    this.index = 0;
    this.lastCoalesceKey = null;
    this.lastPushAt = 0;
  }

  get current() {
    return cloneSnapshot(this.entries[this.index]);
  }

  get canUndo() {
    return this.index > 0;
  }

  get canRedo() {
    return this.index < this.entries.length - 1;
  }

  push(snapshot, { coalesceKey = null, now = Date.now() } = {}) {
    const next = cloneSnapshot(snapshot);
    if (JSON.stringify(next) === JSON.stringify(this.entries[this.index])) {
      return false;
    }
    const coalesce =
      coalesceKey &&
      coalesceKey === this.lastCoalesceKey &&
      now - this.lastPushAt < 1000 &&
      this.index === this.entries.length - 1;
    if (coalesce) {
      this.entries[this.index] = next;
    } else {
      this.entries = this.entries.slice(0, this.index + 1);
      this.entries.push(next);
      if (this.entries.length > this.limit) this.entries.shift();
      this.index = this.entries.length - 1;
    }
    this.lastCoalesceKey = coalesceKey;
    this.lastPushAt = now;
    return true;
  }

  // Replace the current entry without adding history, for state
  // changes that are not undoable edits (saving/deleting a preset
  // only renames the selection; the colours do not change).
  replaceCurrent(snapshot) {
    this.entries[this.index] = cloneSnapshot(snapshot);
    this.lastCoalesceKey = null;
  }

  undo() {
    if (!this.canUndo) return null;
    this.index -= 1;
    this.lastCoalesceKey = null;
    return this.current;
  }

  redo() {
    if (!this.canRedo) return null;
    this.index += 1;
    this.lastCoalesceKey = null;
    return this.current;
  }
}
