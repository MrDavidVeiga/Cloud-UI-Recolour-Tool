import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  COLOUR_KEYS,
  DEFAULT_COLOURS,
  BASE_PRESET,
  PRESET_PALETTES,
  basePaletteForMode,
  MODE_OPACITY,
  coloursForMode,
  hexToRgbString,
  invertHex,
  regenerateFromAccent,
  contrastWarnings,
  isLightColour,
  NEEDS_BAR_BACKGROUND_DEFAULT,
  PaletteHistory,
} from "./colours.js";
import { StartupUpdateGate } from "./update-gate.js";

// The startup update check is asynchronous and can finish after
// the user has already started editing. The gate defers its prompt
// to the next start in that case, so it never interrupts work.
const updateGate = new StartupUpdateGate();
for (const type of ["pointerdown", "keydown", "input", "change"]) {
  document.addEventListener(
    type,
    (event) => {
      const fromUpdatePopup = Boolean(
        event.target?.closest?.("#update-backdrop, .winui-titlebar"),
      );
      updateGate.noteInteraction(fromUpdatePopup);
    },
    true,
  );
}

// ---------- Custom title bar window controls ----------
try {
  const appWindow = getCurrentWindow();
  const maximizeButton = document.getElementById("titlebar-maximize");
  const updateCaptionMaximize = async () => {
    try {
      const maximized = await appWindow.isMaximized();
      maximizeButton?.querySelector(".winui-maximize-glyph")?.toggleAttribute("hidden", maximized);
      maximizeButton?.querySelector(".winui-restore-glyph")?.toggleAttribute("hidden", !maximized);
      const label = maximized ? "Restore" : "Maximize";
      maximizeButton?.setAttribute("aria-label", label);
      if (maximizeButton) maximizeButton.title = label;
    } catch { /* Browser preview: the static glyph stays visible. */ }
  };
  document.getElementById("titlebar-minimize")?.addEventListener("click", () => appWindow.minimize());
  maximizeButton?.addEventListener("click", async () => {
    await appWindow.toggleMaximize();
    void updateCaptionMaximize();
  });
  document.getElementById("titlebar-close")?.addEventListener("click", () => appWindow.close());
  document.querySelector(".winui-titlebar")?.addEventListener("dblclick", (event) => {
    if (!event.target.closest(".winui-caption-buttons")) void appWindow.toggleMaximize();
  });
  appWindow.onResized(() => { void updateCaptionMaximize(); }).catch(() => {});
  void updateCaptionMaximize();
} catch { /* Browser preview without Tauri: caption buttons stay inert. */ }

// One base preset replicated in three modes: Dark is the PrismUI
// Green Dark palette exactly, Light/Colourful carry the original
// Cloud UI lilac colours. The palette logic lives in colours.js.

const state = {
  preset: "Light",
  colours: {},
  opacity: DEFAULT_COLOURS["Opacity"]["Light"],
  inkscapePath: "",
  baseUiExists: false,
  previewSvg: null,
  generating: false,
  cancelling: false,
  // Colours edited explicitly in the detailed controls (or imported).
  // Accent regeneration preserves them; reapplying a mode or a
  // gallery palette clears the set and regenerates everything.
  customColourKeys: new Set(),
  // Name shown in the preset dropdown. Editing colours by hand (or
  // importing) turns the palette into a Custom one; switching the
  // colour mode keeps the selected preset.
  selectedPreset: BASE_PRESET.name,
  // Presets the user saved in the Presets folder beside the tool
  // (plus the ones saved automatically after generating a UI).
  savedPresets: [],
};
for (const key of COLOUR_KEYS) state.colours[key] = DEFAULT_COLOURS[key]["Light"];

const $ = (id) => document.getElementById(id);
const colourInputs = {};
const colourSwatches = {};

// ---------- Palette undo/redo + footer status + contrast ----------

function paletteSnapshot() {
  return {
    preset: state.preset,
    colours: { ...state.colours },
    opacity: state.opacity,
    customColourKeys: [...state.customColourKeys],
    selectedPreset: state.selectedPreset,
  };
}

const paletteHistory = new PaletteHistory(paletteSnapshot());

function recordHistory(coalesceKey = null) {
  paletteHistory.push(paletteSnapshot(), { coalesceKey });
  updateFooterStatus();
  scheduleSessionSave();
}

function replaceHistorySelection() {
  paletteHistory.replaceCurrent(paletteSnapshot());
  updateFooterStatus();
  scheduleSessionSave();
}

// ---------- Last-session restore ----------
// The current palette/mode/name/selection is saved (debounced) on
// every change and restored silently on the next start, so closing
// the tool never loses work in progress. Saving only starts after
// the restore attempt in init(), so the defaults can never overwrite
// a saved session before it has been read.

let sessionReady = false;
let restoringSession = false;
let sessionSaveTimer = null;

function currentSession() {
  return {
    preset: state.preset,
    colours: { ...state.colours },
    customKeys: [...state.customColourKeys],
    opacity: state.opacity,
    uiName: $("ui-name")?.value ?? "My Custom UI",
    selectedPreset: state.selectedPreset,
  };
}

function scheduleSessionSave() {
  if (!sessionReady || restoringSession) return;
  if (sessionSaveTimer) clearTimeout(sessionSaveTimer);
  sessionSaveTimer = setTimeout(() => {
    sessionSaveTimer = null;
    invoke("save_session", { session: currentSession() }).catch(() => {});
  }, 400);
}

const HEX_COLOUR_RE = /^#[0-9a-fA-F]{6}$/;
function validSessionColour(value) {
  return typeof value === "string" && HEX_COLOUR_RE.test(value.trim())
    ? value.trim().toLowerCase()
    : null;
}

function paletteMatches(colours, opacity, presetColours, presetOpacity) {
  if (String(opacity) !== String(presetOpacity)) return false;
  return COLOUR_KEYS.every((key) => {
    const expected =
      presetColours?.[key] ||
      (key === "Needs Bar Background" ? NEEDS_BAR_BACKGROUND_DEFAULT : null);
    return (
      expected &&
      String(colours[key]).toLowerCase() === String(expected).toLowerCase()
    );
  });
}

// Apply a loaded session field by field: anything missing or
// corrupt falls back to that field's default instead of discarding
// the whole session. Returns false when there was no usable
// session object at all.
function applySession(session) {
  if (!session || typeof session !== "object" || Array.isArray(session)) {
    return false;
  }
  restoringSession = true;
  try {
    const mode = [session.preset, session.mode, session.colourMode, session.colorMode]
      .find((value) => ["Light", "Colourful", "Dark"].includes(value));
    if (mode) setPresetRadioOnly(mode);

    const savedColours =
      session.colours && typeof session.colours === "object"
        ? session.colours
        : session.colors && typeof session.colors === "object"
          ? session.colors
          : {};
    for (const key of COLOUR_KEYS) {
      const value = validSessionColour(savedColours[key]);
      setColour(key, value || DEFAULT_COLOURS[key][state.preset], false);
    }

    const customKeys =
      session.customKeys ?? session.customColourKeys ??
      session.custom_keys ?? session.custom_colour_keys;
    state.customColourKeys = new Set(
      Array.isArray(customKeys)
        ? customKeys.filter((key) => COLOUR_KEYS.includes(key))
        : [],
    );

    const rawOpacity = session.opacity ?? savedColours["Opacity"];
    const opacity = Number(rawOpacity);
    setOpacity(
      rawOpacity !== undefined &&
        rawOpacity !== null &&
        rawOpacity !== "" &&
        Number.isFinite(opacity) &&
        opacity >= 0 &&
        opacity <= 1
        ? String(rawOpacity)
        : MODE_OPACITY[state.preset],
      false,
    );

    const uiName = session.uiName ?? session.ui_name;
    if (typeof uiName === "string" && normalizedUiName(uiName)) {
      $("ui-name").value = normalizedUiName(uiName);
    }

    // The selected preset name only sticks when it still exists and
    // the restored palette still matches it; otherwise the restored
    // palette is an unsaved Custom one (Save preset enabled) --
    // unless it exactly matches a saved preset, which is then
    // selected instead.
    const wanted =
      session.selectedPreset ?? session.selected_preset ??
      session.selectedPresetName ?? session.presetName;
    const savedMatch = state.savedPresets.find((preset) =>
      paletteMatches(state.colours, state.opacity, preset.colours, preset.opacity) &&
      (!preset.base || preset.base === state.preset),
    );
    if (wanted === BASE_PRESET.name) {
      state.selectedPreset = paletteMatches(
        state.colours, state.opacity,
        basePaletteForMode(state.preset), MODE_OPACITY[state.preset],
      ) ? BASE_PRESET.name : (savedMatch ? savedMatch.name : "Custom");
    } else if (PRESET_PALETTES.some((preset) => preset.name === wanted)) {
      const gallery = PRESET_PALETTES.find((preset) => preset.name === wanted);
      state.selectedPreset = paletteMatches(
        state.colours, state.opacity, gallery.colours, gallery.opacity,
      ) && gallery.base === state.preset
        ? gallery.name
        : (savedMatch ? savedMatch.name : "Custom");
    } else if (state.savedPresets.some((preset) => preset.name === wanted)) {
      state.selectedPreset =
        savedMatch && savedMatch.name === wanted ? wanted : "Custom";
    } else if (wanted === "Custom" || typeof wanted === "string") {
      state.selectedPreset = savedMatch ? savedMatch.name : "Custom";
    }
    // No usable selection field: keep the default selection only
    // when the palette is still the default one.
    if (typeof wanted !== "string" && state.selectedPreset === BASE_PRESET.name &&
        !paletteMatches(state.colours, state.opacity,
          basePaletteForMode(state.preset), MODE_OPACITY[state.preset])) {
      state.selectedPreset = savedMatch ? savedMatch.name : "Custom";
    }
  } finally {
    restoringSession = false;
  }
  buildPresetMenu();
  updatePresetDropdown();
  updateFooterStatus();
  return true;
}

async function restoreSession() {
  let session = null;
  try {
    session = await invoke("load_session");
  } catch (e) {
    return; // No session support / unreadable: open with defaults.
  }
  if (session) applySession(session);
}

function updateFooterStatus() {
  const status = $("footer-status");
  if (status) {
    const name =
      state.selectedPreset === BASE_PRESET.name
        ? `Default (${state.preset})`
        : state.selectedPreset;
    status.textContent =
      state.selectedPreset === "Custom"
        ? `Custom · ${state.preset} mode · Unsaved`
        : `${name} · ${state.preset} mode`;
    $("footer-status-dot")?.classList.toggle(
      "is-custom",
      state.selectedPreset === "Custom",
    );
  }
  const undoBtn = $("undo-btn");
  const redoBtn = $("redo-btn");
  if (undoBtn) undoBtn.disabled = !paletteHistory.canUndo;
  if (redoBtn) redoBtn.disabled = !paletteHistory.canRedo;
  updateContrastWarning();
}

function updateContrastWarning() {
  const box = $("contrast-warning");
  if (!box) return;
  const warnings = contrastWarnings(state.colours, state.preset);
  const panel = document.querySelector(".preview-panel");
  if (!warnings.length) {
    box.hidden = true;
    box.textContent = "";
    panel?.classList.remove("has-contrast-warning");
    return;
  }
  const shown = warnings.slice(0, 3);
  const extra = warnings.length - shown.length;
  box.textContent =
    "Contrast warning: " +
    shown
      .map((w) => `${w.label} ${w.ratio.toFixed(2)}:1`)
      .join("; ") +
    (extra > 0 ? `; and ${extra} more` : "") +
    ". Text may be hard to read (below 3:1).";
  box.title = warnings
    .map((w) => `${w.label}: ${w.foreground} on ${w.background} = ${w.ratio.toFixed(2)}:1`)
    .join("\n");
  box.hidden = false;
  panel?.classList.add("has-contrast-warning");
}

function applyPaletteSnapshot(snapshot) {
  state.customColourKeys = new Set(snapshot.customColourKeys);
  state.selectedPreset = snapshot.selectedPreset;
  setPresetRadioOnly(snapshot.preset);
  for (const key of COLOUR_KEYS) setColour(key, snapshot.colours[key], false);
  setOpacity(snapshot.opacity, false);
  buildPresetMenu();
  updatePresetDropdown();
  updateFooterStatus();
  scheduleSessionSave();
  schedulePreview();
}

function undoPalette() {
  const snapshot = paletteHistory.undo();
  if (snapshot) applyPaletteSnapshot(snapshot);
}

function redoPalette() {
  const snapshot = paletteHistory.redo();
  if (snapshot) applyPaletteSnapshot(snapshot);
}

// ---------- Main Accent regeneration ----------

// Editing the basic Main Accent regenerates the accent family and
// the current mode's Background/HUD surfaces from the new accent, so
// no surface keeps the previous palette's hue (green accents no
// longer sit on lilac backgrounds). Explicit detailed edits, the
// Main Font and a custom Loading Bar are preserved.
function updateShades(hexCode, preset) {
  if (!/^#[0-9a-fA-F]{6}$/.test(hexCode)) return;
  const next = regenerateFromAccent(
    state.colours,
    hexCode,
    preset,
    state.customColourKeys,
  );
  state.customColourKeys.delete("Main Accent");
  markPresetCustom();
  for (const key of COLOUR_KEYS) {
    if (next[key] !== state.colours[key]) setColour(key, next[key], false);
  }
  recordHistory("main-accent");
  schedulePreview();
}

// ---------- Replacement map (preview; mirrors the Rust backend map) ----------

function previewReplacements() {
  const c = state.colours;
  const opacity = state.opacity;
  // Pie-menu highlighted text (#141414 in the preview SVG, the inverse
  // of the Dark Main Font) follows the layout logic: Main Font itself
  // in Light/Colourful, inverse of Main Font in Dark.
  const pie =
    state.preset === "Dark" || isLightColour(c["Main Font"])
      ? invertHex(c["Main Font"])
      : c["Main Font"];
  return [
    ["#435c17", c["Darkest Accent"]],
    ["#ff5599", c["Darkest Accent"]],
    ["#618422", c["Dark Accent"]],
    ["#ff80b2", c["Dark Accent"]],
    ["#ff6699", c["Dark Accent"]],
    ["rgb(255,102,153)", hexToRgbString(c["Dark Accent"])],
    ["rgb(255,128,178)", hexToRgbString(c["Dark Accent"])],
    ["#7fad2d", c["Main Accent"]],
    ["rgb(127,173,45)", hexToRgbString(c["Main Accent"])],
    ["#ffaacc", c["Main Accent"]],
    ["rgb(255,170,204)", hexToRgbString(c["Main Accent"])],
    ["#9acd3f", c["Light Accent"]],
    ["#ffd5e5", c["Light Accent"]],
    ["rgb(154,205,63)", hexToRgbString(c["Light Accent"])],
    ["#353535", c["Background Light"]],
    ["#333333", c["Background Dark"]],
    ["rgb(51,51,51)", hexToRgbString(c["Background Dark"])],
    ["#111111", c["HUD Background 1"]],
    ["#222222", c["HUD Background 2"]],
    ["rgb(34,34,34)", hexToRgbString(c["HUD Background 2"])],
    ["#171717", c["HUD Accent Light"]],
    ["rgb(23,23,23)", hexToRgbString(c["HUD Accent Light"])],
    ["#181818", c["HUD Accent Light"]],
    ["rgb(24,24,24)", hexToRgbString(c["HUD Accent Light"])],
    ["#191919", c["HUD Accent Light"]],
    ["rgb(25,25,25)", hexToRgbString(c["HUD Accent Light"])],
    ["#444444", c["HUD Accent Dark"]],
    ["rgb(68,68,68)", hexToRgbString(c["HUD Accent Dark"])],
    ["#404040", c["HUD Accent Dark"]],
    ["rgb(64,64,64)", hexToRgbString(c["HUD Accent Dark"])],
    ["#cac9c9", c["HUD Accent Dark"]],
    // Full Base UI colour sweep (mirrors the Rust backend map).
    ["#fcfcfc", c["Main Font"]],
    ["rgb(252,252,252)", hexToRgbString(c["Main Font"])],
    ["#b3b3b3", c["HUD Accent Dark"]],
    ["rgb(179,179,179)", hexToRgbString(c["HUD Accent Dark"])],
    ["#f9f9f9", c["HUD Background 2"]],
    ["#999999", c["HUD Accent Dark"]],
    ["#808080", c["HUD Accent Dark"]],
    ["#ececec", c["HUD Accent Dark"]],
    ["#7fae2d", c["Main Accent"]],
    ["#121212", c["HUD Background 1"]],
    ["#101010", c["HUD Background 1"]],
    ["#151515", c["HUD Accent Light"]],
    ["#919191", c["HUD Accent Dark"]],
    ["#585858", c["Main Accent"]],
    ["#595959", c["Main Accent"]],
    ["rgb(151,151,151)", hexToRgbString(c["HUD Accent Dark"])],
    ["rgb(191,191,191)", hexToRgbString(c["HUD Accent Dark"])],
    ["rgb(201,201,201)", hexToRgbString(c["HUD Accent Dark"])],
    ["rgb(62,62,62)", hexToRgbString(c["HUD Accent Dark"])],
    ["#666666", c["HUD Accent Dark"]],
    ["rgb(102,102,102)", hexToRgbString(c["HUD Accent Dark"])],
    ["#4d4d4d", c["HUD Accent Dark"]],
    ["#575757", c["HUD Accent Dark"]],
    ["#3d3d3d", c["HUD Accent Dark"]],
    ["#414141", c["HUD Accent Dark"]],
    ["#9b9b9b", c["HUD Accent Dark"]],
    ["#e8e8e8", c["Main Font"]],
    ["rgb(89,87,87)", hexToRgbString(c["HUD Accent Dark"])],
    ["rgb(101,101,101)", hexToRgbString(c["HUD Accent Dark"])],
    ["rgb(104,102,102)", hexToRgbString(c["HUD Accent Dark"])],
    ["rgb(122,122,122)", hexToRgbString(c["HUD Accent Dark"])],
    ["rgb(121,118,118)", hexToRgbString(c["HUD Accent Dark"])],
    ["rgb(163,163,163)", hexToRgbString(c["HUD Accent Dark"])],
    // Semantic audit (mirrors the Rust backend map): exact rgb()
    // forms of the disabled/duochrome greys and near-accent typos.
    ["rgb(202,201,201)", hexToRgbString(c["HUD Accent Dark"])],
    ["#c9c9c9", c["HUD Accent Dark"]],
    ["rgb(197,197,197)", hexToRgbString(c["HUD Accent Dark"])],
    ["rgb(164,164,164)", hexToRgbString(c["HUD Accent Dark"])],
    ["rgb(169,167,167)", hexToRgbString(c["HUD Accent Dark"])],
    ["rgb(132,132,132)", hexToRgbString(c["HUD Accent Dark"])],
    // Residual rgb() floods from the final sweep: Main Font
    // duochrome flood, residual pink and duochrome secondary grey.
    ["rgb(84,83,84)", hexToRgbString(c["Main Font"])],
    ["rgb(255,116,172)", hexToRgbString(c["Dark Accent"])],
    ["rgb(169,168,168)", hexToRgbString(c["HUD Accent Dark"])],
    ["#97c93d", c["Light Accent"]],
    ["#80aa2b", c["Main Accent"]],
    ["#3c4f1a", c["Darkest Accent"]],
    ["#536e22", c["Dark Accent"]],
    ["#5b7c20", c["Dark Accent"]],
    ["#fffdfd", c["HUD Accent Light"]],
    ["#fffcff", c["HUD Accent Light"]],
    ["#faffff", c["HUD Accent Light"]],
    ["#e5ffff", c["Main Accent"]],
    ["#d2eaff", c["Main Accent"]],
    ["#d8e9fc", c["Main Font"]],
    // Former MISC sources follow HUD Background 1, the colour the
    // restored elements share in the Base UI.
    ["#5c5c5c", c["HUD Background 1"]],
    ["#cccccc", c["HUD Background 1"]],
    ["rgb(204,204,204)", hexToRgbString(c["HUD Background 1"])],
    ["#ebebeb", c["Main Font"]],
    ["rgb(235,235,235)", hexToRgbString(c["Main Font"])],
    ["rgb(67,92,23)", hexToRgbString(c["Darkest Accent"])],
    ["rgb(97,132,34)", hexToRgbString(c["Dark Accent"])],
    ["rgb(255,213,229)", hexToRgbString(c["Light Accent"])],
    ["rgb(53,53,53)", hexToRgbString(c["Background Light"])],
    ["#fafafa", c["Background Light"]],
    ["#fde7f0", c["Background Light"]],
    ["#ebc7d0", c["Background Dark"]],
    ["#ffdbe9", c["Background Dark"]],
    ["rgb(17,17,17)", hexToRgbString(c["HUD Background 1"])],
    ["#f2f2f2", c["HUD Background 1"]],
    ["rgb(92,92,92)", hexToRgbString(c["HUD Background 1"])],
    ["#e6e6e6", c["HUD Background 1"]],
    ["#545354", c["Main Font"]],
    // Internal placeholder for the labelled loading progress meters;
    // the preview file itself keeps their #7fad2d source fill.
    ["#00e5ff", c["Loading Bar"]],
    ["rgb(0,229,255)", hexToRgbString(c["Loading Bar"])],
    // Internal placeholder for the needs-bar background elements.
    ["#e500ff", c["Needs Bar Background"] || NEEDS_BAR_BACKGROUND_DEFAULT],
    ["rgb(229,0,255)", hexToRgbString(c["Needs Bar Background"] || NEEDS_BAR_BACKGROUND_DEFAULT)],
    ["#141414", pie],
    ["rgb(20,20,20)", hexToRgbString(pie)],
    ["opacity:0.801", `opacity:${opacity}`, true],
    ["opacity:0.80", `opacity:${opacity}`, true],
    ["opacity:0.75", `opacity:${opacity}`, true],
    ["opacity:0.8", `opacity:${opacity}`, true],
  ];
}

// Some SVGs carry their colour in a constant-colour feColorMatrix
// filter (channels as decimals) instead of a fill, so the hex
// replacement never reaches it. Rewrite those matrices when their
// colour matches a hex source colour. Mirrors the Rust backend.
function rewriteColourMatrices(text, replacements) {
  if (!text.includes("feColorMatrix")) return text;
  const parse = (hex) => {
    const m = /^#([0-9a-f]{6})$/i.exec(hex || "");
    if (!m) return null;
    const n = parseInt(m[1], 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const map = new Map();
  for (const [pattern, value] of replacements) {
    const source = parse(pattern);
    const chosen = parse(value);
    if (source && chosen) map.set(source.join(","), chosen);
  }
  if (!map.size) return text;
  return text.replace(/values="([^"]+)"/g, (whole, values) => {
    const parts = values
      .replace(/&#10;|&#xA;|&#xa;/g, " ")
      .trim()
      .split(/\s+/);
    if (parts.length !== 20) return whole;
    const nums = parts.map(Number);
    if (nums.some(Number.isNaN)) return whole;
    const constant = [0, 1, 2, 3, 5, 6, 7, 8, 10, 11, 12, 13].every(
      (i) => nums[i] === 0
    );
    if (!constant) return whole;
    const source = [4, 9, 14].map((i) => Math.round(nums[i] * 255));
    const chosen = map.get(source.join(","));
    if (!chosen) return whole;
    [4, 9, 14].forEach((slot, i) => {
      parts[slot] = (chosen[i] / 255).toFixed(9);
    });
    return `values="${parts.join(" ")}"`;
  });
}


// Neutral drop-shadow floods are shading, not palette surfaces:
// mapping them to HUD roles turned shadows into pale or
// palette-coloured halos in Light/Colourful/Rose while the black
// equivalent stayed a shadow. Protect them inside filters labelled
// "Drop Shadow" (accent floods there still follow their role).
// Mirrors the Rust backend.
const DROP_SHADOW_PROTECTED = "\uE020";
function protectDropShadowFloods(text) {
  if (!/drop shadow/i.test(text)) return text;
  const neutral = [
    "#ffffff", "#111111", "#222222", "#333333", "#444444",
    "rgb(17,17,17)", "rgb(23,23,23)", "rgb(34,34,34)", "rgb(51,51,51)",
    "rgb(62,62,62)", "rgb(68,68,68)", "rgb(106,106,106)",
    "rgb(151,151,151)", "rgb(163,163,163)", "rgb(191,191,191)",
    "rgb(201,201,201)", "rgb(202,201,201)", "rgb(255,255,255)",
  ];
  return text.replace(
    /<filter\b[^>]*inkscape:label="Drop Shadow"[^>]*>[\s\S]*?<\/filter>/gi,
    (segment) => {
      for (const source of neutral) {
        const escaped = source.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
        segment = segment.replace(new RegExp(escaped, "gi"), (match) =>
          match.startsWith("#")
            ? DROP_SHADOW_PROTECTED + match.slice(1)
            : "rgb" + DROP_SHADOW_PROTECTED + match.slice(3)
        );
      }
      return segment;
    }
  );
}
function restoreDropShadowFloods(text) {
  return text
    .split("rgb" + DROP_SHADOW_PROTECTED + "(").join("rgb(")
    .split(DROP_SHADOW_PROTECTED).join("#");
}

// Single-pass replacement so a chosen colour equal to another source
// colour is not replaced again. One combined regex scans the (large)
// preview SVG instead of checking every pattern at every character;
// the pattern set is static, so the compiled regex is cached and only
// the replacement values are rebuilt per render.
let cachedReplacementRegex = null;
let cachedReplacementKey = "";
function applyReplacements(text, replacements) {
  text = protectDropShadowFloods(text);
  text = rewriteColourMatrices(text, replacements);
  const key = replacements.map(([pattern]) => pattern).join("\n");
  if (key !== cachedReplacementKey) {
    const alternation = replacements
      .map(([pattern, , digitBoundary]) => {
        const escaped = pattern.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
        return digitBoundary ? `${escaped}(?![0-9])` : escaped;
      })
      .join("|");
    cachedReplacementRegex = new RegExp(alternation, "gi");
    cachedReplacementKey = key;
  }
  const values = new Map(
    replacements.map(([pattern, value]) => [pattern.toLowerCase(), value])
  );
  return restoreDropShadowFloods(
    text.replace(cachedReplacementRegex, (match) => {
      const value = values.get(match.toLowerCase());
      return value === undefined ? match : value;
    })
  );
}

// ---------- Modal (messagebox equivalent) ----------

function showMessage(title, body) {
  $("modal-title").textContent = title;
  $("modal-body").textContent = body;
  $("modal-backdrop").hidden = false;
  $("modal-ok").focus();
}
$("modal-ok").addEventListener("click", () => { $("modal-backdrop").hidden = true; });

// ---------- Themes (Cowplantcartel colours) ----------

const THEMES = [
  "cloud-ui-pink-light", "cloud-ui-blue-light",
  "cloud-ui-green-light", "cloud-ui-purple-light",
  "cloud-ui-pink-dark", "cloud-ui-blue-dark",
  "cloud-ui-green-dark", "cloud-ui-purple-dark",
];
// Saved values from before the Cloud UI naming (Lilac became Purple).
const LEGACY_THEMES = {
  "pink-light": "cloud-ui-pink-light",
  "pink-dark": "cloud-ui-pink-dark",
  "blue-light": "cloud-ui-blue-light",
  "blue-dark": "cloud-ui-blue-dark",
  "green-light": "cloud-ui-green-light",
  "green-dark": "cloud-ui-green-dark",
  "lilac-light": "cloud-ui-purple-light",
  "lilac-dark": "cloud-ui-purple-dark",
};
const THEME_KEY = "cloud-ui-theme";
const osDarkQuery = window.matchMedia("(prefers-color-scheme: dark)");

function savedTheme() {
  try {
    const saved = localStorage.getItem(THEME_KEY);
    if (THEMES.includes(saved)) return saved;
    const migrated = LEGACY_THEMES[saved];
    if (migrated) {
      try { localStorage.setItem(THEME_KEY, migrated); } catch (e) {}
      return migrated;
    }
    return null;
  } catch (e) {
    return null;
  }
}

function applyTheme(theme, persist = false) {
  theme = LEGACY_THEMES[theme] ?? theme;
  if (!THEMES.includes(theme)) theme = "cloud-ui-pink-light";
  document.documentElement.dataset.theme = theme;
  document.querySelectorAll("[data-theme-option]").forEach((btn) => {
    btn.setAttribute(
      "aria-checked",
      btn.dataset.themeOption === theme ? "true" : "false"
    );
  });
  if (persist) {
    try { localStorage.setItem(THEME_KEY, theme); } catch (e) {}
  }
}

function closeThemeMenu() {
  $("theme-menu").hidden = true;
  $("theme-btn").setAttribute("aria-expanded", "false");
}

$("theme-btn").addEventListener("click", () => {
  const menu = $("theme-menu");
  const show = menu.hidden;
  menu.hidden = !show;
  $("theme-btn").setAttribute("aria-expanded", show ? "true" : "false");
});

document.querySelectorAll("[data-theme-option]").forEach((btn) => {
  btn.addEventListener("click", () => {
    applyTheme(btn.dataset.themeOption, true);
    closeThemeMenu();
    $("theme-btn").focus();
  });
});

document.addEventListener("click", (event) => {
  if (!$("theme-menu").hidden && !event.target.closest(".theme-menu-wrap")) {
    closeThemeMenu();
  }
});

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !$("theme-menu").hidden) closeThemeMenu();
});

// Until the user picks a theme, follow the OS with Cloud UI Pink.
applyTheme(savedTheme() ?? (osDarkQuery.matches ? "cloud-ui-pink-dark" : "cloud-ui-pink-light"));
osDarkQuery.addEventListener("change", (event) => {
  if (!savedTheme()) applyTheme(event.matches ? "cloud-ui-pink-dark" : "cloud-ui-pink-light");
});

// ---------- Credits popup ----------

function closeCredits() { $("credits-backdrop").hidden = true; }
$("credits-btn").addEventListener("click", () => {
  $("credits-backdrop").hidden = false;
  // Always open at the top: focusing the Close button at the bottom would
  // otherwise scroll the credits modal straight to the end.
  document.querySelector(".credits-body").scrollTop = 0;
  $("credits-close").focus({ preventScroll: true });
});
$("credits-close").addEventListener("click", closeCredits);
$("credits-backdrop").addEventListener("click", (event) => {
  if (event.target === $("credits-backdrop")) closeCredits();
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !$("credits-backdrop").hidden) closeCredits();
});
document.querySelectorAll(".credits-body a[data-url]").forEach((link) => {
  link.addEventListener("click", (event) => {
    event.preventDefault();
    invoke("open_url", { url: link.dataset.url }).catch(() => {});
  });
});


// ---------- Custom colour picker flyout ----------
// Native <input type="color"> positioning is OS-controlled and went
// off-screen for the last colour options in a small window, so Edit
// and swatches open this WinUI-style flyout instead: bottom options
// open upward, top options downward, middle ones beside the row,
// always fully inside the viewport.

function hexToHsv(hex) {
  const r = parseInt(hex.slice(1, 3), 16) / 255;
  const g = parseInt(hex.slice(3, 5), 16) / 255;
  const b = parseInt(hex.slice(5, 7), 16) / 255;
  const max = Math.max(r, g, b), min = Math.min(r, g, b), d = max - min;
  let h = 0;
  if (d) {
    if (max === r) h = ((g - b) / d) % 6;
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h *= 60;
    if (h < 0) h += 360;
  }
  return { h, s: max ? d / max : 0, v: max };
}

function hsvToHex(h, s, v) {
  const c = v * s, x = c * (1 - Math.abs(((h / 60) % 2) - 1)), m = v - c;
  let r = 0, g = 0, b = 0;
  if (h < 60) [r, g, b] = [c, x, 0];
  else if (h < 120) [r, g, b] = [x, c, 0];
  else if (h < 180) [r, g, b] = [0, c, x];
  else if (h < 240) [r, g, b] = [0, x, c];
  else if (h < 300) [r, g, b] = [x, 0, c];
  else [r, g, b] = [c, 0, x];
  const part = (n) => Math.round((n + m) * 255).toString(16).padStart(2, "0");
  return `#${part(r)}${part(g)}${part(b)}`;
}

const cp = { el: null, sv: null, thumb: null, hue: null, hex: null, preview: null,
             h: 0, s: 0, v: 1, onPick: null, anchor: null };

function buildColourPicker() {
  const el = document.createElement("div");
  el.className = "cp-flyout";
  el.hidden = true;
  el.setAttribute("role", "dialog");
  el.setAttribute("aria-label", "Colour picker");
  el.innerHTML = `
    <div class="cp-sv" tabindex="0" role="slider" aria-label="Saturation and brightness">
      <div class="cp-thumb"></div>
    </div>
    <input class="cp-hue" type="range" min="0" max="360" step="1" aria-label="Hue">
    <div class="cp-row">
      <span class="cp-preview"></span>
      <input class="cp-hex" type="text" spellcheck="false" aria-label="Hex colour">
    </div>`;
  document.body.appendChild(el);
  cp.el = el;
  cp.sv = el.querySelector(".cp-sv");
  cp.thumb = el.querySelector(".cp-thumb");
  cp.hue = el.querySelector(".cp-hue");
  cp.hex = el.querySelector(".cp-hex");
  cp.preview = el.querySelector(".cp-preview");

  const pickFromEvent = (event) => {
    const rect = cp.sv.getBoundingClientRect();
    cp.s = Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
    cp.v = Math.min(1, Math.max(0, 1 - (event.clientY - rect.top) / rect.height));
    applyPickerColour();
  };
  cp.sv.addEventListener("pointerdown", (event) => {
    cp.sv.setPointerCapture(event.pointerId);
    pickFromEvent(event);
    const move = (e) => pickFromEvent(e);
    const up = () => {
      cp.sv.removeEventListener("pointermove", move);
      cp.sv.removeEventListener("pointerup", up);
    };
    cp.sv.addEventListener("pointermove", move);
    cp.sv.addEventListener("pointerup", up);
  });
  cp.sv.addEventListener("keydown", (event) => {
    const step = event.shiftKey ? 0.1 : 0.02;
    let used = true;
    if (event.key === "ArrowLeft") cp.s = Math.max(0, cp.s - step);
    else if (event.key === "ArrowRight") cp.s = Math.min(1, cp.s + step);
    else if (event.key === "ArrowUp") cp.v = Math.min(1, cp.v + step);
    else if (event.key === "ArrowDown") cp.v = Math.max(0, cp.v - step);
    else used = false;
    if (used) { event.preventDefault(); applyPickerColour(); }
  });
  cp.hue.addEventListener("input", () => { cp.h = Number(cp.hue.value); applyPickerColour(); });
  cp.hex.addEventListener("input", () => {
    let val = cp.hex.value.trim();
    if (val && !val.startsWith("#")) val = "#" + val;
    if (/^#[0-9a-fA-F]{6}$/.test(val)) {
      ({ h: cp.h, s: cp.s, v: cp.v } = hexToHsv(val));
      applyPickerColour(false);
    }
  });

  document.addEventListener("pointerdown", (event) => {
    if (!cp.el.hidden && !cp.el.contains(event.target) && event.target !== cp.anchor) closeColourPicker();
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !cp.el.hidden) { closeColourPicker(); cp.anchor?.focus(); }
  });
  window.addEventListener("resize", closeColourPicker);
  document.addEventListener("scroll", (event) => {
    if (!cp.el.hidden && !cp.el.contains(event.target)) closeColourPicker();
  }, true);
}

function applyPickerColour(updateHex = true) {
  const hex = hsvToHex(cp.h, cp.s, cp.v);
  cp.sv.style.background =
    `linear-gradient(to top, #000, transparent), linear-gradient(to right, #fff, ${hsvToHex(cp.h, 1, 1)})`;
  cp.thumb.style.left = `${cp.s * 100}%`;
  cp.thumb.style.top = `${(1 - cp.v) * 100}%`;
  cp.thumb.style.background = hex;
  cp.hue.value = String(Math.round(cp.h));
  if (updateHex) cp.hex.value = hex;
  cp.preview.style.background = hex;
  cp.sv.setAttribute("aria-valuetext", hex);
  if (cp.onPick) cp.onPick(hex);
}

function openColourPicker(anchor, row, currentHex, onPick) {
  if (!cp.el) buildColourPicker();
  cp.anchor = anchor;
  cp.onPick = onPick;
  const valid = /^#[0-9a-fA-F]{6}$/.test(currentHex) ? currentHex : "#000000";
  ({ h: cp.h, s: cp.s, v: cp.v } = hexToHsv(valid));
  cp.el.hidden = false;
  applyPickerColour();

  const rect = (row || anchor).getBoundingClientRect();
  const flyW = cp.el.offsetWidth, flyH = cp.el.offsetHeight;
  const vw = window.innerWidth, vh = window.innerHeight;
  const centreY = rect.top + rect.height / 2;
  let left, top;
  if (centreY > vh * 0.66) {
    // Bottom options: open upward, above the row.
    left = rect.left;
    top = rect.top - flyH - 8;
  } else if (centreY < vh * 0.33) {
    // Top options: open downward, below the row.
    left = rect.left;
    top = rect.bottom + 8;
  } else {
    // Middle options: beside the row, to the right of the sidebar.
    left = rect.right + 12;
    top = centreY - flyH / 2;
    if (left + flyW > vw - 8) left = rect.left - flyW - 12;
  }
  left = Math.min(Math.max(8, left), Math.max(8, vw - flyW - 8));
  top = Math.min(Math.max(8, top), Math.max(8, vh - flyH - 8));
  cp.el.style.left = `${left}px`;
  cp.el.style.top = `${top}px`;
  cp.sv.focus({ preventScroll: true });
}

function closeColourPicker() {
  if (cp.el) cp.el.hidden = true;
  cp.onPick = null;
}

// ---------- Colour rows ----------

function setColour(key, value, updatePreview = true, custom = false) {
  if (custom) {
    state.customColourKeys.add(key);
    markPresetCustom();
  }
  state.colours[key] = value;
  if (colourInputs[key]) colourInputs[key].value = value;
  if (colourSwatches[key]) {
    colourSwatches[key].style.background = value;
    colourSwatches[key].title = `Edit ${key} (${value})`;
    colourSwatches[key].setAttribute("aria-label", `Edit ${key} colour, current ${value}`);
  }
  if (key === "Main Accent") {
    $("main-accent-hex").value = value;
    $("main-accent-swatch").style.background = value;
    $("main-accent-swatch").title = `Edit Main Accent Colour (${value})`;
    $("main-accent-swatch").setAttribute(
      "aria-label",
      `Edit Main Accent Colour, current ${value}`,
    );
  }
  updateFooterStatus();
  if (updatePreview) schedulePreview();
}

const DETAILED_GROUPS = [
  ["Accents", ["Darkest Accent", "Dark Accent", "Main Accent", "Light Accent"]],
  ["Surfaces", ["Background Light", "Background Dark", "HUD Background 1", "HUD Background 2", "HUD Accent Light", "HUD Accent Dark"]],
  ["Text, Loading and Needs", ["Main Font", "Loading Bar", "Needs Bar Background"]],
];

function baselinePalette() {
  const selected = [...PRESET_PALETTES, ...state.savedPresets].find(
    (preset) => preset.name === state.selectedPreset,
  );
  if (selected) {
    return {
      colours: {
        ...selected.colours,
        // Saved presets from before this control existed have no
        // Needs Bar Background: their baseline is the white default.
        "Needs Bar Background":
          selected.colours["Needs Bar Background"] || NEEDS_BAR_BACKGROUND_DEFAULT,
      },
      opacity: selected.opacity,
    };
  }
  return {
    colours: basePaletteForMode(state.preset),
    opacity: MODE_OPACITY[state.preset],
  };
}

function resetDetailedGroup(groupName) {
  const baseline = baselinePalette();
  if (groupName === "Opacity") {
    if (state.opacity === baseline.opacity) return;
    setOpacity(baseline.opacity, false);
    if (state.selectedPreset !== "Custom") markPresetCustom();
    recordHistory();
    schedulePreview();
    return;
  }
  const group = DETAILED_GROUPS.find(([name]) => name === groupName);
  if (!group) return;
  let changed = false;
  for (const key of group[1]) {
    const baselineValue =
      baseline.colours[key] ||
      (key === "Needs Bar Background" ? NEEDS_BAR_BACKGROUND_DEFAULT : state.colours[key]);
    if (state.colours[key] !== baselineValue) changed = true;
    state.customColourKeys.delete(key);
    setColour(key, baselineValue, false);
  }
  if (!changed) return;
  if (state.selectedPreset !== "Custom") markPresetCustom();
  recordHistory();
  schedulePreview();
}

function buildColourRows() {
  const container = $("colour-rows");
  for (const [groupName, keys] of DETAILED_GROUPS) {
    const group = document.createElement("div");
    group.className = "detailed-group";
    const heading = document.createElement("div");
    heading.className = "detailed-group-heading";
    const title = document.createElement("h3");
    title.textContent = groupName;
    const reset = document.createElement("button");
    reset.type = "button";
    reset.className = "group-reset";
    reset.textContent = "Reset";
    reset.title = `Reset ${groupName} to the preset values`;
    reset.addEventListener("click", () => resetDetailedGroup(groupName));
    heading.append(title, reset);
    group.appendChild(heading);
    for (const key of keys) {
      const row = document.createElement("div");
      row.className = "colour-row";
      const label = document.createElement("label");
      label.textContent = key;
      label.htmlFor = `hex-${key}`;
      const input = document.createElement("input");
      input.type = "text";
      input.id = `hex-${key}`;
      input.className = "hex-input";
      input.spellcheck = false;
      input.value = state.colours[key];
      const swatch = document.createElement("button");
      swatch.type = "button";
      swatch.className = "swatch";
      swatch.title = `Edit ${key} (${state.colours[key]})`;
      swatch.setAttribute("aria-label", `Edit ${key} colour, current ${state.colours[key]}`);
      swatch.style.background = state.colours[key];
      const edit = document.createElement("button");
      edit.type = "button";
      edit.textContent = "Edit";
      edit.setAttribute("aria-label", `Edit ${key} colour`);
      const copy = document.createElement("button");
      copy.type = "button";
      copy.className = "copy-hex-btn";
      copy.textContent = "Copy";
      copy.title = `Copy ${key} hex`;
      copy.setAttribute("aria-label", `Copy ${key} hex ${state.colours[key]}`);
      copy.addEventListener("click", async () => {
        try {
          await navigator.clipboard.writeText(state.colours[key]);
          copy.textContent = "Copied";
          setTimeout(() => { copy.textContent = "Copy"; }, 1200);
        } catch {
          input.focus();
          input.select();
        }
      });
      const openPicker = (event) => {
        openColourPicker(event.currentTarget, row, state.colours[key], (hex) => {
          setColour(key, hex, true, true);
          recordHistory(`colour:${key}`);
        });
      };
      swatch.addEventListener("click", openPicker);
      edit.addEventListener("click", openPicker);
      input.addEventListener("input", () => {
        let val = input.value;
        if (val && !val.startsWith("#")) val = "#" + val;
        if (/^#[0-9a-fA-F]{0,6}$/.test(val) || val === "") {
          input.value = val;
          if (/^#[0-9a-fA-F]{6}$/.test(val)) {
            setColour(key, val, true, true);
            recordHistory(`colour:${key}`);
          }
        } else {
          input.value = state.colours[key];
        }
      });
      input.addEventListener("blur", () => {
        let val = input.value;
        if (val && !val.startsWith("#")) val = "#" + val;
        input.value = val;
        if (/^#[0-9a-fA-F]{6}$/.test(val)) {
          setColour(key, val, true, true);
          recordHistory(`colour:${key}`);
        }
      });
      colourInputs[key] = input;
      colourSwatches[key] = swatch;
      row.append(label, input, swatch, edit, copy);
      group.appendChild(row);
    }
    container.appendChild(group);
  }
  document.querySelectorAll("[data-reset-group]").forEach((btn) => {
    btn.addEventListener("click", () => resetDetailedGroup(btn.dataset.resetGroup));
  });
}

// ---------- Preset palette dropdown + colour mode ----------
//
// Two separate choices: the preset dropdown selects the palette
// (PrismUI Green, Ocean, Rose, Sunset, Forest, Lavender, Mono) and
// the segmented Colour Mode control defines it as Light, Colourful
// or Dark. For the base preset, Dark is the PrismUI Green Dark
// palette exactly and Light/Colourful are the original Cloud UI
// lilac palettes; Light and Colourful share the Main Font #545354,
// Dark uses #ebebeb.

function presetSwatches(colours) {
  const swatches = document.createElement("span");
  swatches.className = "preset-swatches";
  for (const key of ["Main Accent", "Light Accent", "HUD Background 1", "Background Dark"]) {
    const dot = document.createElement("span");
    dot.style.background = colours[key];
    swatches.appendChild(dot);
  }
  return swatches;
}

function updatePresetDropdown() {
  const name = $("preset-dropdown-name");
  if (!name) return;
  name.textContent =
    state.selectedPreset === BASE_PRESET.name
      ? `Default (${state.preset})`
      : state.selectedPreset;
  const selected = [BASE_PRESET, ...PRESET_PALETTES, ...state.savedPresets].find(
    (preset) => preset.name === state.selectedPreset,
  );
  const swatches = $("preset-dropdown-swatches");
  // The base preset's swatches follow the current mode (lilac in
  // Light/Colourful, green in Dark); gallery swatches are their
  // exact curated colours.
  const swatchColours =
    selected === BASE_PRESET
      ? basePaletteForMode(state.preset)
      : selected
        ? selected.colours
        : state.colours;
  swatches.replaceChildren(...presetSwatches(swatchColours).childNodes);
  document.querySelectorAll("#preset-dropdown-menu button").forEach((btn) => {
    btn.setAttribute("aria-checked", btn.dataset.presetPalette === state.selectedPreset ? "true" : "false");
  });
  // Save preset is only for a new preset: while an existing preset
  // (built-in or saved) is selected unmodified it stays disabled,
  // and it enables once the colours/mode are edited into a Custom
  // palette.
  const saveBtn = $("save-preset-btn");
  if (saveBtn) {
    saveBtn.disabled = state.selectedPreset !== "Custom";
    saveBtn.title = saveBtn.disabled
      ? "Edit a colour to save it as a new preset"
      : "Save the current colours as a new preset";
  }
  // Only user-saved presets can be deleted; the built-in palettes
  // (PrismUI Green and the gallery) never can.
  const deleteBtn = $("delete-preset-btn");
  const isSavedSelected = state.savedPresets.some(
    (preset) => preset.name === state.selectedPreset,
  );
  if (deleteBtn) deleteBtn.disabled = !isSavedSelected;
  // Rename/duplicate likewise only apply to user-saved presets; the
  // built-in palettes (PrismUI Green and the gallery) are protected.
  for (const [id, verb] of [["rename-preset-btn", "rename"], ["duplicate-preset-btn", "duplicate"]]) {
    const btn = $(id);
    if (!btn) continue;
    btn.disabled = !isSavedSelected;
    btn.title = isSavedSelected
      ? `${verb[0].toUpperCase()}${verb.slice(1)} the saved preset "${state.selectedPreset}"`
      : `Select a saved preset to ${verb} it`;
  }
  updateFooterStatus();
}

function markPresetCustom() {
  if (state.selectedPreset !== "Custom") {
    state.selectedPreset = "Custom";
    buildPresetMenu();
    updatePresetDropdown();
  }
}

function closePresetDropdown() {
  const menu = $("preset-dropdown-menu");
  if (menu) menu.hidden = true;
  $("preset-dropdown-btn")?.setAttribute("aria-expanded", "false");
}

function applyBasePreset() {
  // The base preset in the currently chosen mode, exactly as
  // defined: Dark is the PrismUI Green Dark palette, Light and
  // Colourful are the original Cloud UI lilac palettes. No shade
  // generation overwrites these static values.
  state.customColourKeys.clear();
  state.selectedPreset = BASE_PRESET.name;
  const transformed = basePaletteForMode(state.preset);
  for (const key of COLOUR_KEYS) setColour(key, transformed[key], false);
  setOpacity(MODE_OPACITY[state.preset], false);
  updatePresetDropdown();
  recordHistory();
  schedulePreview();
}

function applyGalleryPreset(gallery) {
  // A gallery palette replaces the whole palette with its exact
  // curated colours on its base mode; nothing of the previous
  // palette's hue is left behind. The mode can be changed afterwards
  // to transform the same palette.
  state.customColourKeys.clear();
  state.selectedPreset = gallery.name;
  setPresetRadioOnly(gallery.base);
  for (const key of COLOUR_KEYS) setColour(key, gallery.colours[key], false);
  setOpacity(gallery.opacity, false);
  buildPresetMenu();
  updatePresetDropdown();
  recordHistory();
  schedulePreview();
}

function applySavedPreset(saved) {
  // A saved preset restores its exact colours, colour mode,
  // opacity and Loading Bar, exactly as they were when it was
  // saved in the Presets folder.
  state.customColourKeys.clear();
  state.selectedPreset = saved.name;
  setPresetRadioOnly(saved.base);
  for (const key of COLOUR_KEYS) {
    if (saved.colours[key]) setColour(key, saved.colours[key], false);
    // Presets saved before this control existed default to white.
    else if (key === "Needs Bar Background") {
      setColour(key, NEEDS_BAR_BACKGROUND_DEFAULT, false);
    }
  }
  setOpacity(saved.opacity, false);
  buildPresetMenu();
  updatePresetDropdown();
  recordHistory();
  schedulePreview();
}

async function refreshSavedPresets(selectName = null) {
  try {
    state.savedPresets = await invoke("list_saved_presets");
  } catch (e) {
    state.savedPresets = [];
  }
  buildPresetMenu();
  if (
    selectName &&
    state.savedPresets.some((preset) => preset.name === selectName)
  ) {
    state.selectedPreset = selectName;
    buildPresetMenu();
    replaceHistorySelection();
  }
  updatePresetDropdown();
}

function currentColoursPayload() {
  const colours = {};
  for (const key of COLOUR_KEYS) {
    colours[key] = (colourInputs[key]?.value ?? state.colours[key]).trim();
  }
  colours["Opacity"] = $("opacity-number").value.trim();
  return colours;
}

function buildPresetMenu() {
  const menu = $("preset-dropdown-menu");
  const button = $("preset-dropdown-btn");
  if (!menu || !button) return;
  menu.replaceChildren();
  const addOption = (preset, title, onPick) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.setAttribute("role", "menuitemradio");
    btn.dataset.presetPalette = preset.name;
    btn.setAttribute("aria-checked", preset.name === state.selectedPreset ? "true" : "false");
    btn.title = title;
    const label = document.createElement("span");
    label.textContent = preset.name;
    const check = document.createElement("span");
    check.className = "theme-check";
    check.setAttribute("aria-hidden", "true");
    btn.append(presetSwatches(preset.colours), label, check);
    btn.addEventListener("click", () => {
      onPick();
      closePresetDropdown();
      button.focus();
    });
    menu.appendChild(btn);
  };
  // The dropdown lists only gallery and saved presets: the
  // Light/Colourful/Dark defaults live on the colour-mode tabs,
  // not here. An edited palette shows a Custom indicator instead.
  if (state.selectedPreset === "Custom") {
    const custom = document.createElement("button");
    custom.type = "button";
    custom.disabled = true;
    custom.setAttribute("role", "menuitemradio");
    custom.dataset.presetPalette = "Custom";
    custom.setAttribute("aria-checked", "true");
    const label = document.createElement("span");
    label.textContent = "Custom";
    const check = document.createElement("span");
    check.className = "theme-check";
    check.setAttribute("aria-hidden", "true");
    custom.append(presetSwatches(state.colours), label, check);
    menu.appendChild(custom);
  }
  for (const preset of PRESET_PALETTES) {
    addOption(preset, `${preset.name} (${preset.base})`, () =>
      applyGalleryPreset(preset),
    );
  }
  if (state.savedPresets.length) {
    const divider = document.createElement("div");
    divider.className = "theme-menu-divider";
    divider.setAttribute("role", "separator");
    const heading = document.createElement("div");
    heading.className = "theme-menu-heading";
    heading.textContent = "Saved presets";
    menu.append(divider, heading);
    for (const saved of state.savedPresets) {
      addOption(saved, `${saved.name} (${saved.base}, saved)`, () =>
        applySavedPreset(saved),
      );
    }
  }
}

let presetDropdownWired = false;
function buildPresetDropdown() {
  const menu = $("preset-dropdown-menu");
  const button = $("preset-dropdown-btn");
  if (!menu || !button) return;
  buildPresetMenu();
  if (presetDropdownWired) {
    updatePresetDropdown();
    return;
  }
  presetDropdownWired = true;
  button.addEventListener("click", () => {
    const show = menu.hidden;
    menu.hidden = !show;
    button.setAttribute("aria-expanded", show ? "true" : "false");
    if (show) {
      const selected = menu.querySelector('[aria-checked="true"]') || menu.querySelector("button");
      selected?.focus();
    }
  });
  menu.addEventListener("keydown", (event) => {
    const options = [...menu.querySelectorAll("button")];
    const index = options.indexOf(document.activeElement);
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next = event.key === "ArrowDown"
        ? options[(index + 1) % options.length]
        : options[(index - 1 + options.length) % options.length];
      next.focus();
    } else if (event.key === "Home" || event.key === "End") {
      event.preventDefault();
      (event.key === "Home" ? options[0] : options[options.length - 1]).focus();
    } else if (event.key === "Tab") {
      closePresetDropdown();
    }
  });
  document.addEventListener("click", (event) => {
    if (!menu.hidden && !event.target.closest(".preset-dropdown-wrap")) {
      closePresetDropdown();
    }
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !menu.hidden) {
      closePresetDropdown();
      button.focus();
    }
  });
  updatePresetDropdown();
}

// ---------- Save / delete user presets (Presets folder) ----------

function askPresetName(defaultName, options = {}) {
  return new Promise((resolve) => {
    const input = $("preset-name-input");
    $("preset-name-title").textContent = options.title || "Save preset";
    $("preset-name-body").textContent =
      options.body || "Save the current colours as a preset in the Presets folder.";
    $("preset-name-confirm").textContent = options.confirmLabel || "Save";
    input.value = defaultName;
    $("preset-name-backdrop").hidden = false;
    input.focus({ preventScroll: true });
    input.select();
    const finish = (value) => {
      $("preset-name-backdrop").hidden = true;
      $("preset-name-confirm").onclick = null;
      $("preset-name-cancel").onclick = null;
      $("preset-name-backdrop").onclick = null;
      input.onkeydown = null;
      document.removeEventListener("keydown", onKey);
      resolve(value);
    };
    const onKey = (event) => {
      if (event.key === "Escape") finish(null);
    };
    $("preset-name-confirm").onclick = () => finish(input.value.trim());
    $("preset-name-cancel").onclick = () => finish(null);
    $("preset-name-backdrop").onclick = (event) => {
      if (event.target === $("preset-name-backdrop")) finish(null);
    };
    input.onkeydown = (event) => {
      if (event.key === "Enter") finish(input.value.trim());
    };
    document.addEventListener("keydown", onKey);
  });
}

$("save-preset-btn").addEventListener("click", async () => {
  if (!validateAllInputs()) return;
  const suggested =
    state.selectedPreset !== "Custom" &&
    state.savedPresets.some((preset) => preset.name === state.selectedPreset)
      ? state.selectedPreset
      : normalizedUiName();
  const name = await askPresetName(suggested);
  if (!name) return;
  const payload = {
    name,
    preset: state.preset,
    colours: currentColoursPayload(),
  };
  try {
    let result = await invoke("save_preset", { ...payload, overwrite: false });
    if (result.exists || result.status === "exists") {
      const replace = await askConfirm(
        "Replace saved preset?",
        `A saved preset named "${result.name}" already exists in the Presets folder. Replace it with the current colours?`,
        "Replace",
      );
      if (!replace) return;
      result = await invoke("save_preset", { ...payload, overwrite: true });
    }
    await refreshSavedPresets(result.name);
    replaceHistorySelection();
    showMessage(
      "Preset saved",
      `"${result.name}" was saved to the Presets folder and is now in the preset dropdown.`,
    );
  } catch (e) {
    showMessage("Could not save preset", String(e));
  }
});

$("delete-preset-btn").addEventListener("click", async () => {
  const name = state.selectedPreset;
  if (!state.savedPresets.some((preset) => preset.name === name)) return;
  const confirmed = await askConfirm(
    "Delete saved preset?",
    `Delete the saved preset "${name}" from the Presets folder? The current colours stay as they are.`,
    "Delete",
  );
  if (!confirmed) return;
  try {
    await invoke("delete_preset", { name });
    state.selectedPreset = "Custom";
    await refreshSavedPresets();
    replaceHistorySelection();
    showMessage("Preset deleted", `"${name}" was deleted from the Presets folder.`);
  } catch (e) {
    showMessage("Could not delete preset", String(e));
  }
});

// Rename / duplicate a user-saved preset. The backend result
// mirrors save_preset: { name, exists } (or a status field), where
// exists means the target name is taken and nothing was changed
// until the user confirms the overwrite.
let presetActionBusy = false;
async function renameOrDuplicatePreset(kind) {
  const name = state.selectedPreset;
  if (presetActionBusy) return;
  if (!state.savedPresets.some((preset) => preset.name === name)) return;
  const isRename = kind === "rename";
  const verb = isRename ? "Rename" : "Duplicate";
  const newName = await askPresetName(isRename ? name : `${name} copy`, {
    title: `${verb} preset`,
    body: isRename
      ? `Rename the saved preset "${name}" in the Presets folder.`
      : `Save a copy of the saved preset "${name}" under a new name in the Presets folder.`,
    confirmLabel: verb,
  });
  if (!newName || (isRename && newName === name)) return;
  presetActionBusy = true;
  try {
    const command = isRename ? "rename_preset" : "duplicate_preset";
    let result = await invoke(command, { name, newName, overwrite: false });
    if (result?.exists || result?.status === "exists") {
      const replace = await askConfirm(
        "Replace saved preset?",
        `A saved preset named "${result.name || newName}" already exists in the Presets folder. Replace it?`,
        "Replace",
      );
      if (!replace) return;
      result = await invoke(command, { name, newName, overwrite: true });
    }
    const resultName = result?.name || result?.newName || newName;
    await refreshSavedPresets(resultName);
    replaceHistorySelection();
    showMessage(
      isRename ? "Preset renamed" : "Preset duplicated",
      isRename
        ? `"${name}" was renamed to "${resultName}" in the Presets folder.`
        : `"${name}" was duplicated as "${resultName}" in the Presets folder.`,
    );
  } catch (e) {
    showMessage(`Could not ${verb.toLowerCase()} preset`, String(e));
  } finally {
    presetActionBusy = false;
    updatePresetDropdown();
  }
}

$("rename-preset-btn").addEventListener("click", () => renameOrDuplicatePreset("rename"));
$("duplicate-preset-btn").addEventListener("click", () => renameOrDuplicatePreset("duplicate"));

function applyPreset(preset) {
  state.preset = preset;
  document.querySelectorAll(".segmented button").forEach((btn) => {
    btn.setAttribute("aria-checked", btn.dataset.preset === preset ? "true" : "false");
  });
  // Switching mode: while the base preset is selected, the mode's
  // exact replicated palette applies (green Dark, lilac Light and
  // Colourful). A gallery or custom palette keeps its accent
  // family and only transforms Main Font, Background/HUD surfaces
  // and opacity. Reapplying a mode also clears explicit detailed
  // edits. The selected preset in the dropdown does not change.
  state.customColourKeys.clear();
  const transformed =
    state.selectedPreset === BASE_PRESET.name
      ? basePaletteForMode(preset)
      : coloursForMode(state.colours, preset);
  for (const key of COLOUR_KEYS) setColour(key, transformed[key], false);
  setOpacity(MODE_OPACITY[preset], false);
  // Transforming a gallery or saved palette into another mode makes
  // it a new (Custom) palette, so Save preset enables; the base
  // preset's modes are existing presets and stay unmodified.
  if (state.selectedPreset !== BASE_PRESET.name) {
    state.selectedPreset = "Custom";
    buildPresetMenu();
  }
  updatePresetDropdown();
  recordHistory();
  schedulePreview();
}

function setPresetRadioOnly(preset) {
  state.preset = preset;
  document.querySelectorAll(".segmented button").forEach((btn) => {
    btn.setAttribute("aria-checked", btn.dataset.preset === preset ? "true" : "false");
  });
}

document.querySelectorAll(".segmented button").forEach((btn) => {
  btn.addEventListener("click", () => applyPreset(btn.dataset.preset));
});

// ---------- Main accent (basic control) ----------

function wireMainAccent() {
  const input = $("main-accent-hex");
  const swatch = $("main-accent-swatch");
  input.value = state.colours["Main Accent"];
  swatch.style.background = state.colours["Main Accent"];

  const openPicker = (event) => {
    openColourPicker(event.currentTarget, input.closest(".colour-row") || input, input.value, (hex) => {
      input.value = hex;
      swatch.style.background = hex;
      updateShades(hex, state.preset);
    });
  };
  swatch.addEventListener("click", openPicker);
  $("main-accent-edit").addEventListener("click", openPicker);

  input.addEventListener("input", () => {
    let val = input.value;
    if (val && !val.startsWith("#")) val = "#" + val;
    if (/^#[0-9a-fA-F]{0,6}$/.test(val) || val === "") {
      input.value = val;
      if (/^#[0-9a-fA-F]{6}$/.test(val)) {
        swatch.style.background = val;
        updateShades(val, state.preset);
      }
    }
  });
  input.addEventListener("blur", () => {
    let val = input.value;
    if (val && !val.startsWith("#")) val = "#" + val;
    input.value = val;
    if (/^#[0-9a-fA-F]{6}$/.test(val)) {
      swatch.style.background = val;
      updateShades(val, state.preset);
    }
  });
}

// ---------- Opacity (slider + typed input, synced both ways) ----------

function syncOpacitySliderFill(value) {
  const num = parseFloat(value);
  const clamped = Number.isNaN(num) ? 0 : Math.min(1, Math.max(0, num));
  $("opacity-slider").style.setProperty("--opacity-percent", `${clamped * 100}%`);
}

function setOpacity(value, updatePreview = true) {
  state.opacity = String(value);
  const num = parseFloat(value);
  if (!Number.isNaN(num)) $("opacity-slider").value = String(Math.min(1, Math.max(0, num)));
  syncOpacitySliderFill(value);
  $("opacity-number").value = String(value);
  updateFooterStatus();
  if (updatePreview) schedulePreview();
}

function wireOpacity() {
  const slider = $("opacity-slider");
  const number = $("opacity-number");
  slider.value = state.opacity;
  number.value = state.opacity;
  syncOpacitySliderFill(state.opacity);

  slider.addEventListener("input", () => {
    const val = parseFloat(slider.value).toFixed(2);
    state.opacity = val;
    number.value = val;
    syncOpacitySliderFill(val);
    markPresetCustom();
    recordHistory("opacity");
    schedulePreview();
  });

  number.addEventListener("input", () => {
    const val = number.value.trim();
    if (val === "") return;
    const num = parseFloat(val);
    if (!Number.isNaN(num) && num >= 0 && num <= 1 && /^-?\d*\.?\d*$/.test(val)) {
      state.opacity = val;
      slider.value = String(num);
      syncOpacitySliderFill(val);
      markPresetCustom();
      recordHistory("opacity");
      schedulePreview();
    }
  });

  number.addEventListener("blur", () => {
    const num = parseFloat(number.value);
    if (Number.isNaN(num)) {
      number.value = state.opacity;
      return;
    }
    const clamped = Math.min(1, Math.max(0, num));
    if (String(clamped) !== state.opacity) markPresetCustom();
    setOpacity(String(clamped));
    recordHistory("opacity");
  });
}

// ---------- Detailed toggle ----------

$("toggle-detailed").addEventListener("click", () => {
  const detailed = $("detailed");
  const show = detailed.hidden;
  detailed.hidden = !show;
  $("toggle-detailed").textContent = show ? "Hide Detailed Controls" : "Show Detailed Controls";
  $("toggle-detailed").setAttribute("aria-expanded", show ? "true" : "false");
});

// ---------- Validation (ported from validate_all_inputs) ----------

// Windows silently strips trailing spaces and dots from folder and
// file names, so "Rose UI " used to reach the backend verbatim and
// creating Creations/Rose UI /Processing failed with os error 3.
// Normalize once here (and again in the backend) so the field, the
// existing-UI check, generation and the auto-saved preset all use
// exactly the same name.
function normalizedUiName(value = $("ui-name").value) {
  return value.trim().replace(/[. ]+$/, "");
}

$("ui-name").addEventListener("input", scheduleSessionSave);
$("ui-name").addEventListener("blur", () => {
  const normalized = normalizedUiName();
  if (normalized) $("ui-name").value = normalized;
  scheduleSessionSave();
});

function validateAllInputs() {
  const invalid = [];
  for (const key of COLOUR_KEYS) {
    const val = (colourInputs[key]?.value ?? state.colours[key]).trim();
    if (val === "") invalid.push(`${key} (cannot be blank)`);
    else if (!/^#[0-9a-fA-F]{6}$/.test(val)) invalid.push(`${key} (invalid hex code)`);
  }
  const opacityVal = $("opacity-number").value.trim();
  if (opacityVal === "" || Number.isNaN(parseFloat(opacityVal)) || parseFloat(opacityVal) < 0 || parseFloat(opacityVal) > 1) {
    invalid.push("Opacity (must be a number between 0 and 1)");
  }
  const uiName = normalizedUiName();
  const invalidChars = '<>:"/\\|?*';
  if (!uiName) {
    invalid.push("UI Name (cannot be blank)");
  } else if ([...uiName].some((ch) => invalidChars.includes(ch) || ch.charCodeAt(0) < 32)) {
    invalid.push(`UI Name (contains invalid characters: ${invalidChars})`);
  } else if (
    /^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(\.|$)/i.test(uiName)
  ) {
    invalid.push(`UI Name ("${uiName}" is a reserved file name on Windows)`);
  }
  if (invalid.length) {
    showMessage("Invalid Input", "Please fix the following field(s):\n\n" + invalid.join("\n"));
    return false;
  }
  return true;
}

// ---------- Preview (real UI_Preview.svg, recoloured live) ----------

let previewTimer = null;
function schedulePreview() {
  if (previewTimer) clearTimeout(previewTimer);
  previewTimer = setTimeout(renderPreview, 150);
}

async function ensurePreviewLoaded() {
  if (state.previewSvg !== null) return true;
  try {
    // Strip scripts once, when the source SVG is loaded and cached,
    // instead of on every recolour/render.
    const svg = await invoke("load_preview_svg");
    state.previewSvg = svg.replace(/<script[\s\S]*?<\/script>/gi, "");
    return true;
  } catch (e) {
    $("preview").innerHTML = "";
    const p = document.createElement("p");
    p.className = "preview-placeholder";
    p.textContent = `Failed to load preview.\nCheck that UI_Preview.svg is in the same folder as Cloud UI Recolour Tool.exe\n${e}`;
    $("preview").appendChild(p);
    return false;
  }
}

// The loading progress meters in UI_Preview.svg carry the Main Accent
// source fill (#7fad2d), like the other accent elements. Mark only the
// elements labelled "Coloured progress meter" (not the "(bg)" track,
// which stays fixed #555555) with the internal placeholder, in memory,
// so they follow the Loading Bar control while every other #7fad2d
// element keeps following Main Accent. The file on disk is unchanged.
function markPreviewLoadingBars(svg) {
  return svg.replace(
    /<[^>]*?inkscape:label="Coloured progress meter"[^>]*?>/g,
    (tag) =>
      tag
        .replace(/#7fad2d/gi, "#00e5ff")
        .replace(/rgb\(\s*127\s*,\s*173\s*,\s*45\s*\)/gi, "rgb(0,229,255)")
  );
}

let lastPreviewSignature = null;
async function renderPreview() {
  if (!(await ensurePreviewLoaded())) return;
  // Skip the recolour and DOM replacement when nothing changed.
  const signature = JSON.stringify([state.preset, state.colours, state.opacity]);
  if (signature === lastPreviewSignature) return;
  lastPreviewSignature = signature;
  $("preview").innerHTML = applyReplacements(
    markPreviewLoadingBars(state.previewSvg),
    previewReplacements()
  );
}

// ---------- Import Colour_Selections.txt ----------

$("import-btn").addEventListener("click", async () => {
  const path = await open({
    title: "Import Colour Selections",
    multiple: false,
    filters: [
      { name: "Text files", extensions: ["txt"] },
      { name: "All files", extensions: ["*"] },
    ],
  });
  if (!path) return;

  let result;
  try {
    result = await invoke("import_colours", { path });
  } catch (e) {
    showMessage("Import failed", `Could not read the selected file.\n\n${e}`);
    return;
  }

  if (!result.applied.length) {
    showMessage(
      "Import failed",
      "No recognisable colour selections were found in that file.\nPlease choose a Colour_Selections.txt generated by this tool."
    );
    return;
  }

  for (const [key, value] of Object.entries(result.values)) {
    if (key === "Opacity") setOpacity(value, false);
    // Imported colours are explicit choices: accent regeneration
    // preserves them until a mode or gallery palette is reapplied.
    else setColour(key, value, false, true);
  }
  // Older Colour_Selections.txt files have no Loading Bar: follow the
  // imported Main Accent, as the bar did before it was separate.
  if (!("Loading Bar" in result.values) && result.values["Main Accent"]) {
    setColour("Loading Bar", result.values["Main Accent"], false, true);
  }
  // Older Colour_Selections.txt files have no Needs Bar Background:
  // it defaults to white.
  if (!("Needs Bar Background" in result.values)) {
    setColour("Needs Bar Background", NEEDS_BAR_BACKGROUND_DEFAULT, false, true);
  }
  if (result.preset) setPresetRadioOnly(result.preset);
  // Imported colours are a new palette until saved as a preset.
  markPresetCustom();
  recordHistory();
  schedulePreview();

  let message = "Your saved colours have been applied.";
  if (result.detected_preset) {
    message += `\n\nPreset detected from the imported colours: ${result.detected_preset}`;
  }
  if (result.ignored.length) message += "\n\nIgnored (not used by this version): " + result.ignored.join(", ");
  if (result.invalid.length) message += "\n\nSkipped (invalid value): " + result.invalid.join(", ");
  showMessage("Import complete", message);
});

$("export-btn").addEventListener("click", async () => {
  if (!validateAllInputs()) return;
  const path = await save({
    title: "Export Colour Selections",
    defaultPath: "Colour_Selections.txt",
    filters: [
      { name: "Text files", extensions: ["txt"] },
      { name: "All files", extensions: ["*"] },
    ],
  });
  if (!path) return;
  try {
    await invoke("export_colours", {
      path,
      preset: state.preset,
      colours: currentColoursPayload(),
    });
    showMessage("Export complete", `Colour selections exported to:\n${path}`);
  } catch (e) {
    showMessage("Export failed", String(e));
  }
});

// ---------- Inkscape ----------

function setInkscapeDetailsVisible(visible) {
  const details = $("inkscape-details");
  if (details) details.hidden = !visible;
  $("inkscape-change")?.setAttribute("aria-expanded", visible ? "true" : "false");
}

function updateInkscapeStatus() {
  const status = $("inkscape-status");
  const check = $("inkscape-check");
  if (state.inkscapePath) {
    status.textContent = state.inkscapePath;
    status.title = `Inkscape found: ${state.inkscapePath}`;
    if (check) check.hidden = false;
    $("inkscape-path").value = state.inkscapePath;
    $("inkscape-guidance").textContent =
      "Inkscape is ready. Change the location only if you installed another version.";
    setInkscapeDetailsVisible(false);
  } else {
    status.textContent = "Not found";
    status.title = "Unable to locate Inkscape";
    if (check) check.hidden = true;
    $("inkscape-guidance").textContent =
      "Unable to locate Inkscape. You can manually search for it by clicking the 'Browse...' button, then Continue.";
    setInkscapeDetailsVisible(true);
  }
}

$("inkscape-change").addEventListener("click", () => {
  setInkscapeDetailsVisible($("inkscape-details").hidden);
});

$("inkscape-browse").addEventListener("click", async () => {
  const path = await open({
    title: "Locate Inkscape",
    multiple: false,
    filters: [
      { name: "Executable Files", extensions: ["exe"] },
      { name: "All Files", extensions: ["*"] },
    ],
  });
  if (path) {
    $("inkscape-path").value = path;
    setInkscapeDetailsVisible(true);
  }
});

$("inkscape-continue").addEventListener("click", async () => {
  const path = $("inkscape-path").value.trim();
  try {
    state.inkscapePath = await invoke("set_inkscape_path", { path });
    updateInkscapeStatus();
    showMessage("Inkscape", "Valid Inkscape location found and saved for later use.");
  } catch (e) {
    showMessage("Invalid Entry", "The path entered is not a valid Inkscape executable.");
  }
});

$("inkscape-link").addEventListener("click", (event) => {
  event.preventDefault();
  invoke("open_url", { url: "https://inkscape.org/release/" }).catch(() => {});
});

// ---------- Generation progress popup ----------

function setProgress(percent, message) {
  const value = Math.max(0, Math.min(100, Number(percent) || 0));
  $("progress-bar").style.width = `${value}%`;
  $("progress-track").setAttribute("aria-valuenow", String(Math.round(value)));
  if (message) $("progress-text").textContent = message;
}

function openProgressPopup() {
  $("progress-title").textContent = "Creating UI";
  $("progress-detail").hidden = true;
  $("progress-detail").textContent = "";
  $("progress-close").hidden = true;
  const cancelBtn = $("progress-cancel");
  cancelBtn.hidden = false;
  cancelBtn.disabled = false;
  cancelBtn.textContent = "Cancel";
  setProgress(0, "Starting...");
  $("progress-backdrop").hidden = false;
  document.querySelector(".progress-modal").focus({ preventScroll: true });
}

function finishProgressPopup(title, message, percent) {
  $("progress-title").textContent = title;
  setProgress(
    percent,
    title === "Done!" ? "Done!" : title === "Cancelled" ? "Cancelled." : "Failed.",
  );
  // The Done message includes the multiline validation report; the
  // detail element preserves line breaks and scrolls (style.css).
  $("progress-detail").textContent = message || "";
  $("progress-detail").hidden = !message;
  $("progress-cancel").hidden = true;
  $("progress-close").hidden = false;
  $("progress-close").focus({ preventScroll: true });
}

$("progress-cancel").addEventListener("click", async () => {
  if (!state.generating || state.cancelling) return;
  state.cancelling = true;
  const cancelBtn = $("progress-cancel");
  cancelBtn.disabled = true;
  cancelBtn.textContent = "Cancelling...";
  try {
    await invoke("cancel_generation");
    // The generate-cancelled event resets the popup.
  } catch (e) {
    state.cancelling = false;
    cancelBtn.disabled = false;
    cancelBtn.textContent = "Cancel";
    $("progress-detail").textContent = `Could not cancel generation.\n\n${e}`;
    $("progress-detail").hidden = false;
  }
});

$("progress-close").addEventListener("click", () => {
  if (!state.generating) $("progress-backdrop").hidden = true;
});

// ---------- Create UI ----------

function askConfirm(title, body, confirmLabel) {
  return new Promise((resolve) => {
    $("replace-title").textContent = title;
    $("replace-body").textContent = body;
    $("replace-confirm").textContent = confirmLabel;
    $("replace-backdrop").hidden = false;
    $("replace-confirm").focus({ preventScroll: true });
    const finish = (value) => {
      $("replace-backdrop").hidden = true;
      $("replace-confirm").onclick = null;
      $("replace-cancel").onclick = null;
      $("replace-backdrop").onclick = null;
      document.removeEventListener("keydown", onKey);
      resolve(value);
    };
    const onKey = (event) => {
      if (event.key === "Escape") finish(false);
    };
    $("replace-confirm").onclick = () => finish(true);
    $("replace-cancel").onclick = () => finish(false);
    $("replace-backdrop").onclick = (event) => {
      if (event.target === $("replace-backdrop")) finish(false);
    };
    document.addEventListener("keydown", onKey);
  });
}

function askReplaceExisting(uiName) {
  return askConfirm(
    "Replace existing UI?",
    `A UI named "${uiName}" already exists in Creations. ` +
      "Creating it again will replace the existing files. Continue?",
    "Replace",
  );
}

$("create-btn").addEventListener("click", async () => {
  if (state.generating) return;
  if (!validateAllInputs()) return;
  if (!state.baseUiExists) {
    showMessage(
      "Missing Base UI",
      "Base UI folder was not found. Please ensure the Base UI folder is in the same folder as Cloud UI Recolour Tool.exe"
    );
    return;
  }
  if (!state.inkscapePath) {
    showMessage(
      "Inkscape Path Required",
      "Unable to locate Inkscape. Please set a valid Inkscape path in the Inkscape section above."
    );
    return;
  }

  const uiName = normalizedUiName();
  $("ui-name").value = uiName;

  // Ask before replacing an existing UI with the same name.
  try {
    const exists = await invoke("check_existing_ui", { uiName });
    if (exists) {
      const replace = await askReplaceExisting(uiName);
      if (!replace) return;
    }
  } catch (e) {
    // If the check fails, continue as before.
  }

  const colours = {};
  for (const key of COLOUR_KEYS) colours[key] = colourInputs[key].value.trim();
  colours["Opacity"] = $("opacity-number").value.trim();

  state.generating = true;
  state.cancelling = false;
  $("create-btn").disabled = true;
  openProgressPopup();

  try {
    await invoke("generate_ui", {
      request: {
        ui_name: uiName,
        preset: state.preset,
        colours,
        inkscape_path: state.inkscapePath,
        run_logos: $("include-logos").checked,
        run_patches: $("include-patches").checked,
        delete_processing: $("delete-processing").checked,
      },
    });
  } catch (e) {
    state.generating = false;
    state.cancelling = false;
    $("create-btn").disabled = false;
    // A cancellation already reported via generate-cancelled wins.
    if ($("progress-title").textContent !== "Cancelled") {
      finishProgressPopup("Error", String(e), 0);
    }
  }
});

async function wireGenerateEvents() {
  await listen("generate-progress", (event) => {
    const { percent, message } = event.payload;
    if ($("progress-backdrop").hidden) openProgressPopup();
    setProgress(percent, message);
  });
  await listen("generate-done", (event) => {
    state.generating = false;
    state.cancelling = false;
    $("create-btn").disabled = false;
    finishProgressPopup("Done!", event.payload.message, 100);
    // The generated colours were saved automatically to the Presets
    // folder under the UI name: refresh the dropdown and select it.
    refreshSavedPresets(normalizedUiName()).catch(() => {});
  });
  await listen("generate-error", (event) => {
    state.generating = false;
    state.cancelling = false;
    $("create-btn").disabled = false;
    finishProgressPopup("Error", event.payload.message, $("progress-track").getAttribute("aria-valuenow"));
  });
  await listen("generate-cancelled", (event) => {
    state.generating = false;
    state.cancelling = false;
    $("create-btn").disabled = false;
    // No preset refresh: a cancelled generation saved nothing.
    finishProgressPopup(
      "Cancelled",
      event.payload?.message || "Generation was cancelled.",
      $("progress-track").getAttribute("aria-valuenow"),
    );
  });
}

// ---------- Updates from GitHub ----------
// On startup a newer executable is checked first in GitHub Releases.
// If it is declined (or none exists), the Base UI files are compared
// with the GitHub repository as before. Without internet both checks
// fail silently and the tool opens as usual.

let updating = false;
let updateMode = "files";
let updateListenersReady = false;
let updateCheckStarted = false;
// Manual ("Check for updates" button) checks are user-initiated:
// they bypass the startup interaction gate and always report their
// outcome in the footer status line instead of failing silently.
let manualUpdateChecking = false;
let updatePromptManual = false;

function setUpdateCheckStatus(text, isError = false) {
  const status = $("update-check-status");
  if (!status) return;
  status.textContent = text;
  status.title = text;
  status.classList.toggle("is-error", isError);
}

function formatBytes(bytes) {
  if (!bytes) return "";
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function setUpdateProgress(percent, message) {
  const value = Math.max(0, Math.min(100, Number(percent) || 0));
  $("update-progress-bar").style.width = `${value}%`;
  $("update-progress-track").setAttribute("aria-valuenow", String(Math.round(value)));
  if (message) $("update-progress-text").textContent = message;
}

function closeUpdatePopup() {
  if (updating) return;
  $("update-backdrop").hidden = true;
  const wasManual = updatePromptManual;
  updatePromptManual = false;
  // Declining or closing the executable prompt still allows the
  // Base UI file check to run.
  if (updateMode === "app") {
    updateMode = "files";
    if (wasManual) {
      // User-initiated: the follow-up file check also bypasses the
      // startup gate and reports in the footer status line.
      void manualFileCheckAfterAppPrompt();
    } else {
      updateGate.beginFollowUpCheck();
      checkForFileUpdates()
        .then((shown) => {
          if (!shown) updateGate.finishCheck();
        })
        .catch(() => updateGate.finishCheck());
    }
  } else {
    updateGate.finishCheck();
  }
}

function finishUpdatePopup(title, message, percent) {
  updating = false;
  $("check-updates-btn").disabled = false;
  setUpdateCheckStatus(
    title === "Update complete" ? "You're up to date." : "Update failed.",
    title !== "Update complete",
  );
  $("update-title").textContent = title;
  $("update-body").textContent = message;
  setUpdateProgress(percent, title === "Update complete" ? "Done!" : "Failed.");
  $("update-now").hidden = true;
  $("update-later").hidden = true;
  $("update-close").hidden = false;
  $("update-close").focus({ preventScroll: true });
}

$("update-later").addEventListener("click", closeUpdatePopup);
$("update-close").addEventListener("click", closeUpdatePopup);
$("update-backdrop").addEventListener("click", (event) => {
  if (event.target === $("update-backdrop")) closeUpdatePopup();
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !$("update-backdrop").hidden) closeUpdatePopup();
});
$("update-now").addEventListener("click", () => {
  if (updating) return;
  updating = true;
  $("check-updates-btn").disabled = true;
  setUpdateCheckStatus("Updating...");
  $("update-now").disabled = true;
  $("update-later").disabled = true;
  $("update-progress-wrap").hidden = false;
  setUpdateProgress(0, "Starting...");
  invoke(updateMode === "app" ? "apply_app_update" : "apply_updates").catch((e) =>
    finishUpdatePopup("Update failed", String(e), 0)
  );
});

async function wireUpdateEvents() {
  if (updateListenersReady) return;
  updateListenersReady = true;
  await listen("update-progress", (event) => {
    setUpdateProgress(event.payload.percent, event.payload.message);
  });
  await listen("update-done", (event) => {
    finishUpdatePopup("Update complete", event.payload.message, 100);
    state.baseUiExists = true;
    // UI_Preview.svg may have been replaced: drop the cached
    // preview source and signature so the new file is loaded.
    state.previewSvg = null;
    lastPreviewSignature = null;
    renderPreview();
  });
  await listen("update-error", (event) => {
    const detail =
      updateMode === "app"
        ? "The current executable was not replaced. You can keep using the tool and try again next time it opens."
        : "You can keep using the tool.";
    finishUpdatePopup(
      "Update failed",
      `${event.payload.message}\n\n${detail}`,
      $("update-progress-track").getAttribute("aria-valuenow")
    );
  });
}

function showUpdatePopup(title, body) {
  updateGate.promptShown();
  $("update-title").textContent = title;
  $("update-body").textContent = body;
  $("update-progress-wrap").hidden = true;
  $("update-now").hidden = false;
  $("update-now").disabled = false;
  $("update-later").hidden = false;
  $("update-later").disabled = false;
  $("update-close").hidden = true;
  $("update-backdrop").hidden = false;
  $("update-now").focus({ preventScroll: true });
}

async function acknowledgeFileCheck(shown) {
  // The backend only records the baseline/recovery decision once
  // the prompt has actually been shown (or there was nothing to
  // show). A prompt deferred because the user was already editing
  // is acknowledged as not shown, so the same offer is made again
  // on the next start instead of being silently consumed.
  try {
    await invoke("acknowledge_update_check", { shown });
  } catch (e) { /* Older backend: nothing to acknowledge. */ }
}

async function checkForFileUpdates({ manual = false } = {}) {
  let result;
  try {
    result = await invoke("check_updates");
  } catch (e) {
    // Startup: no internet or GitHub unreachable, open silently.
    // Manual: surface the error to the caller for the status line.
    if (manual) throw e;
    return false;
  }
  if (!result || !result.count) {
    await acknowledgeFileCheck(true);
    return false;
  }
  if (!manual && !updateGate.canShowPrompt()) {
    await acknowledgeFileCheck(false);
    updateGate.finishCheck();
    return false;
  }
  updateMode = "files";
  updatePromptManual = manual;
  const size = formatBytes(result.total_bytes);
  showUpdatePopup(
    "Update available",
    result.count === 1
      ? `1 Base UI file has been updated on GitHub${size ? ` (${size})` : ""}. Download and replace it now? The replaced file will be backed up to the .cloud-ui/update/backups folder.`
      : `${result.count} Base UI files have been updated on GitHub${size ? ` (${size})` : ""}. Download and replace them now? Replaced files will be backed up to the .cloud-ui/update/backups folder.`
  );
  await acknowledgeFileCheck(true);
  return true;
}

function showAppUpdatePopup(appResult, manual = false) {
  updateMode = "app";
  updatePromptManual = manual;
  const size = formatBytes(appResult.total_bytes);
  const build = appResult.build_id ? ` (build ${String(appResult.build_id).slice(0, 7)})` : "";
  showUpdatePopup(
    "Tool update available",
    `A newer Cloud UI Recolour Tool executable is available on GitHub: version ${appResult.version}${build}${size ? ` (${size})` : ""}. Download it now? The download is verified, the current executable is backed up to the .cloud-ui/update/backups folder, and the tool restarts with the new executable. Base UI files are checked separately after the restart.`
  );
}

async function manualFileCheckAfterAppPrompt() {
  if (manualUpdateChecking || updating) return;
  manualUpdateChecking = true;
  $("check-updates-btn").disabled = true;
  setUpdateCheckStatus("Checking for updates...");
  try {
    const shown = await checkForFileUpdates({ manual: true });
    setUpdateCheckStatus(shown ? "Update available." : "You're up to date.");
  } catch (e) {
    setUpdateCheckStatus(`Could not check for updates: ${e}`, true);
  } finally {
    manualUpdateChecking = false;
    $("check-updates-btn").disabled = updating;
    updateGate.finishCheck();
  }
}

// The footer "Check for updates" button: executable check first,
// then the Base UI file check, prompting immediately when either
// finds something. Concurrent checks and checks while an update is
// being applied (or its popup is open) are ignored.
async function manualCheckForUpdates() {
  if (manualUpdateChecking || updating) return;
  if (!$("update-backdrop").hidden) return;
  manualUpdateChecking = true;
  $("check-updates-btn").disabled = true;
  setUpdateCheckStatus("Checking for updates...");
  try {
    await wireUpdateEvents();
    let appResult = null;
    let appError = null;
    try {
      appResult = await invoke("check_app_update");
    } catch (e) {
      appError = e;
    }
    let fileChecked = false;
    // After an executable update the Base UI file check goes first,
    // mirroring the startup order.
    if (appResult && appResult.file_check_first) {
      fileChecked = true;
      if (await checkForFileUpdates({ manual: true })) {
        setUpdateCheckStatus("Update available.");
        return;
      }
    }
    if (appResult && appResult.available) {
      showAppUpdatePopup(appResult, true);
      setUpdateCheckStatus("Update available.");
      return;
    }
    if (!fileChecked && (await checkForFileUpdates({ manual: true }))) {
      setUpdateCheckStatus("Update available.");
      return;
    }
    if (appError) throw appError;
    setUpdateCheckStatus("You're up to date.");
  } catch (e) {
    setUpdateCheckStatus(`Could not check for updates: ${e}`, true);
  } finally {
    manualUpdateChecking = false;
    $("check-updates-btn").disabled = updating;
  }
}

$("check-updates-btn").addEventListener("click", () => {
  void manualCheckForUpdates();
});

async function checkForUpdates() {
  if (updateCheckStarted) return;
  updateCheckStarted = true;
  await wireUpdateEvents();

  let appResult = null;
  try {
    appResult = await invoke("check_app_update");
  } catch (e) {
    appResult = null; // No release yet or GitHub unreachable.
  }
  // After an executable update the Base UI file check goes first,
  // so a newer executable cannot defer it again.
  if (appResult && appResult.file_check_first) {
    if (await checkForFileUpdates()) return;
  }
  if (appResult && appResult.available) {
    if (!updateGate.canShowPrompt()) {
      // Already editing: defer to the next start.
      updateGate.finishCheck();
      return;
    }
    showAppUpdatePopup(appResult);
    return;
  }

  if (!(await checkForFileUpdates())) updateGate.finishCheck();
}

// ---------- Keyboard shortcuts ----------

$("undo-btn").addEventListener("click", undoPalette);
$("redo-btn").addEventListener("click", redoPalette);

document.addEventListener("keydown", (event) => {
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
  const key = event.key.toLowerCase();
  const target = event.target;
  const inTextField = Boolean(
    target?.closest?.('input[type="text"], textarea, [contenteditable="true"]'),
  );
  const modalOpen = [
    "modal-backdrop",
    "progress-backdrop",
    "update-backdrop",
    "replace-backdrop",
    "preset-name-backdrop",
    "credits-backdrop",
  ].some((id) => !$(id).hidden);
  if (key === "s") {
    event.preventDefault();
    if (!modalOpen && !$("save-preset-btn").disabled) $("save-preset-btn").click();
  } else if (key === "enter") {
    event.preventDefault();
    if (!modalOpen && !state.generating) $("create-btn").click();
  } else if (!inTextField && !modalOpen && key === "z" && !event.shiftKey) {
    event.preventDefault();
    undoPalette();
  } else if (!inTextField && !modalOpen && (key === "y" || (key === "z" && event.shiftKey))) {
    event.preventDefault();
    redoPalette();
  }
});

// ---------- Init ----------

async function init() {
  buildColourRows();
  buildPresetDropdown();
  wireMainAccent();
  wireOpacity();
  setPresetRadioOnly(state.preset);
  // Saved presets first (the restored selection is validated
  // against them), then the last session; undo history starts at
  // the restored state and session saving starts only afterwards.
  await refreshSavedPresets().catch(() => {});
  await restoreSession();
  paletteHistory.replaceCurrent(paletteSnapshot());
  updatePresetDropdown();
  updateFooterStatus();
  sessionReady = true;
  await wireGenerateEvents();

  try {
    const status = await invoke("app_status");
    state.inkscapePath = status.inkscape_path || "";
    state.baseUiExists = status.base_ui_exists;
  } catch (e) {
    state.inkscapePath = "";
  }
  updateInkscapeStatus();
  renderPreview();
  checkForUpdates().catch(() => {});
}

init();
