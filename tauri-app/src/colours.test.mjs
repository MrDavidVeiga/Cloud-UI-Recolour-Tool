import assert from "node:assert/strict";
import test from "node:test";

import {
  COLOUR_KEYS,
  DEFAULT_COLOURS,
  BASE_PRESET,
  GALLERY_PRESETS,
  PRESET_PALETTES,
  PRISM_GREEN_DARK,
  ORIGINAL_LIGHT,
  ORIGINAL_COLOURFUL,
  basePaletteForMode,
  coloursForMode,
  generateShades,
  generateSurfaceColours,
  regenerateFromAccent,
  strengthenHex,
  contrastRatio,
  contrastChecks,
  contrastWarnings,
  careerTitleColour,
  CAREER_TITLE_MIN_CONTRAST,
  PaletteHistory,
  NEEDS_BAR_BACKGROUND_DEFAULT,
  NEEDS_FILL,
} from "./colours.js";

const GREEN_ACCENTS = ["#435c17", "#618422", "#7fad2d", "#9acd3f"];

function modeDefaults(mode) {
  const colours = {};
  for (const key of COLOUR_KEYS) colours[key] = DEFAULT_COLOURS[key][mode];
  return colours;
}

test("Dark mode is the PrismUI Green Dark palette exactly", () => {
  assert.deepEqual(modeDefaults("Dark"), PRISM_GREEN_DARK);
  assert.equal(DEFAULT_COLOURS["Opacity"]["Dark"], "1");
});

test("Light and Colourful replicate Dark with the original lilac values exactly", () => {
  assert.deepEqual(modeDefaults("Light"), ORIGINAL_LIGHT);
  assert.deepEqual(modeDefaults("Colourful"), ORIGINAL_COLOURFUL);
  assert.deepEqual(modeDefaults("Light"), {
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
  });
  assert.deepEqual(modeDefaults("Colourful"), {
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
  });
  assert.equal(DEFAULT_COLOURS["Opacity"]["Light"], "0.75");
  assert.equal(DEFAULT_COLOURS["Opacity"]["Colourful"], "0.80");
  // Green stays only in Dark; no green accent leaks into
  // Light/Colourful, and applying the base preset in a mode
  // returns these static values with no shade overwrite.
  for (const mode of ["Light", "Colourful"]) {
    for (const value of Object.values(modeDefaults(mode))) {
      assert.ok(!GREEN_ACCENTS.includes(value), `${mode} keeps green ${value}`);
    }
    assert.deepEqual(basePaletteForMode(mode), modeDefaults(mode));
  }
  assert.deepEqual(basePaletteForMode("Dark"), PRISM_GREEN_DARK);
});

test("gallery/custom mode transform keeps the accent family and regenerates surfaces", () => {
  // The reported case: green accents with lilac surfaces left over.
  const stale = {
    ...PRISM_GREEN_DARK,
    "Background Light": "#e7d6ff",
    "Background Dark": "#d4b6ff",
    "HUD Background 1": "#c398ff",
    "HUD Background 2": "#e7d6ff",
    "HUD Accent Light": "#f7f0ff",
    "HUD Accent Dark": "#c398ff",
  };
  for (const mode of ["Light", "Colourful"]) {
    const transformed = coloursForMode(stale, mode);
    assert.equal(transformed["Main Accent"], "#7fad2d");
    assert.equal(transformed["Light Accent"], "#9acd3f");
    assert.equal(transformed["Dark Accent"], "#618422");
    assert.equal(transformed["Darkest Accent"], "#435c17");
    assert.equal(transformed["Loading Bar"], "#7fad2d");
    assert.equal(transformed["Main Font"], "#545354");
    assert.deepEqual(
      Object.fromEntries(
        Object.entries(transformed).filter(([key]) => key.startsWith("Background") || key.startsWith("HUD")),
      ),
      generateSurfaceColours("#7fad2d", mode),
    );
    for (const value of Object.values(transformed)) {
      assert.ok(
        !["#b179ff", "#c398ff", "#dbb6ff", "#d4b6ff", "#e7d6ff", "#f7f0ff"].includes(value),
        `${mode} keeps lilac ${value}`,
      );
    }
  }
  // And back to Dark: exact Green Dark again.
  assert.deepEqual(coloursForMode(coloursForMode(stale, "Colourful"), "Dark"), PRISM_GREEN_DARK);
});

test("surfaces follow any accent hue", () => {
  assert.deepEqual(generateSurfaceColours("#f28bab", "Colourful"), {
    "Background Light": "#f1d0da",
    "Background Dark": "#ebadc0",
    "HUD Background 1": "#df90a9",
    "HUD Background 2": "#f1d0da",
    "HUD Accent Light": "#f9f0f3",
    "HUD Accent Dark": "#df90a9",
  });
  assert.deepEqual(generateSurfaceColours("#1f8ac0", "Light"), {
    "Background Light": "#dae9f1",
    "Background Dark": "#c2ddeb",
    "HUD Background 1": "#eff3f5",
    "HUD Background 2": "#f9fafb",
    "HUD Accent Light": "#ffffff",
    "HUD Accent Dark": "#98bbcd",
  });
  // A grey accent keeps the neutral Light HUD greys.
  assert.equal(generateSurfaceColours("#8a8a8a", "Light")["HUD Background 1"], "#f2f2f2");
  assert.equal(generateSurfaceColours("#8a8a8a", "Light")["HUD Accent Dark"], "#b3b3b3");
});

test("accent shades from the Prism green reproduce the Green Dark family", () => {
  assert.deepEqual(generateShades("#7fad2d"), ["#9acd3f", "#7fad2d", "#618422", "#435c17"]);
});

test("changing the Main Accent regenerates shades and surfaces, no residual hue", () => {
  const lavender = GALLERY_PRESETS.find((g) => g.name === "Lavender").colours;
  const next = regenerateFromAccent(lavender, "#7fad2d", "Colourful");
  assert.equal(next["Main Accent"], "#7fad2d");
  assert.equal(next["Light Accent"], "#9acd3f");
  assert.equal(next["Dark Accent"], "#618422");
  assert.equal(next["Darkest Accent"], "#435c17");
  assert.equal(next["Background Light"], "#e5f1d0");
  assert.equal(next["HUD Background 1"], "#c3df90");
  assert.equal(next["HUD Accent Dark"], "#c3df90");
  // The curated gallery Main Font and the Loading Bar following the
  // accent are kept coherent.
  assert.equal(next["Main Font"], "#463a5e");
  assert.equal(next["Loading Bar"], "#7fad2d");
  for (const value of Object.values(next)) {
    assert.ok(!["#ece4fa", "#ddcff5", "#f7f3ff", "#e9e0fa", "#a68fc9"].includes(value));
  }
});

test("explicit detailed edits survive accent regeneration", () => {
  const custom = new Set(["Background Light", "Light Accent", "Loading Bar"]);
  const colours = {
    ...modeDefaults("Colourful"),
    "Background Light": "#123456",
    "Light Accent": "#654321",
    "Loading Bar": "#7fad2d",
  };
  const next = regenerateFromAccent(colours, "#f28bab", "Colourful", custom);
  assert.equal(next["Background Light"], "#123456");
  assert.equal(next["Light Accent"], "#654321");
  assert.equal(next["Loading Bar"], "#7fad2d");
  // Everything not edited explicitly follows the new accent.
  assert.equal(next["Main Accent"], "#f28bab");
  assert.equal(next["Background Dark"], "#ebadc0");
  assert.equal(next["HUD Background 1"], "#df90a9");
});

test("gallery palettes keep their exact curated colours and base modes", () => {
  assert.deepEqual(
    GALLERY_PRESETS.map((g) => [g.name, g.base, g.opacity]),
    [
      ["Ocean", "Colourful", "1"],
      ["Rose", "Colourful", "0.75"],
      ["Sunset", "Colourful", "0.80"],
      ["Forest", "Colourful", "1"],
      ["Lavender", "Colourful", "0.75"],
      ["Mono", "Dark", "1"],
    ],
  );
  for (const gallery of GALLERY_PRESETS) {
    assert.deepEqual(Object.keys(gallery.colours).sort(), [...COLOUR_KEYS].sort(), gallery.name);
  }
  const rose = GALLERY_PRESETS.find((g) => g.name === "Rose").colours;
  assert.deepEqual(rose, {
    "Main Font": "#5a3542", "Darkest Accent": "#b23a5e", "Dark Accent": "#d95d82",
    "Main Accent": "#f28bab", "Light Accent": "#ffc2d4", "Background Light": "#ffe5ec",
    "Background Dark": "#ffd0dd", "HUD Background 1": "#fff5f7", "HUD Background 2": "#ffe0e9",
    "HUD Accent Light": "#ffffff", "HUD Accent Dark": "#ffa7c3", "Loading Bar": "#f28bab",
    "Needs Bar Background": "#ffffff",
  });
  // Original first-made HUD Accent Dark values for the other palettes.
  const byName = Object.fromEntries(GALLERY_PRESETS.map((g) => [g.name, g.colours]));
  assert.equal(byName.Sunset["HUD Accent Dark"], "#e08a4c");
  assert.equal(byName.Forest["HUD Accent Dark"], "#4a7a5f");
  assert.equal(byName.Ocean["HUD Accent Dark"], "#3d6a8a");
  assert.equal(byName.Lavender["HUD Accent Dark"], "#a68fc9");
  assert.equal(byName.Mono["HUD Accent Dark"], "#666666");
  assert.equal(rose["HUD Background 1"], "#fff5f7");
  const mono = GALLERY_PRESETS.find((g) => g.name === "Mono").colours;
  assert.equal(mono["Main Accent"], "#8a8a8a");
  assert.equal(mono["HUD Background 1"], "#141414");
  // Transforming a gallery palette to another mode keeps its accents
  // and derives surfaces from its own hue.
  const roseLight = coloursForMode(rose, "Light");
  assert.equal(roseLight["Main Accent"], "#f28bab");
  assert.equal(roseLight["Main Font"], "#545354");
  assert.equal(roseLight["Background Light"], "#f1dae1");
  assert.equal(roseLight["HUD Accent Dark"], "#cd98a8");
});

test("preset dropdown lists only the gallery, defaults stay on the tabs", () => {
  assert.deepEqual(
    PRESET_PALETTES.map((preset) => preset.name),
    ["Ocean", "Rose", "Sunset", "Forest", "Lavender", "Mono"],
  );
  assert.equal(BASE_PRESET.colours, PRISM_GREEN_DARK);
  assert.equal(BASE_PRESET.base, "Dark");
  // Selecting the base preset applies the mode's exact replicated
  // palette: lilac Light/Colourful, green Dark.
  assert.deepEqual(basePaletteForMode("Light"), ORIGINAL_LIGHT);
  assert.deepEqual(basePaletteForMode("Colourful"), ORIGINAL_COLOURFUL);
  assert.deepEqual(basePaletteForMode("Dark"), PRISM_GREEN_DARK);
});

test("contrast checker flags invisible text and passes readable pairs", () => {
  assert.equal(strengthenHex("#5a3542"), "#442832");
  assert.equal(strengthenHex("#545354"), "#3f3e3f");
  assert.ok(Math.abs(contrastRatio("#000000", "#ffffff") - 21) < 0.01);
  const rose = GALLERY_PRESETS.find((g) => g.name === "Rose").colours;
  const roseChecks = contrastChecks(rose, "Colourful");
  const selected = roseChecks.find((c) => c.label.startsWith("Selected tab"));
  assert.equal(selected.foreground, "#442832");
  assert.ok(selected.ratio > 8, `Rose selected ratio ${selected.ratio}`);
  assert.ok(selected.ok);
  const funds = roseChecks.find((c) => c.label.startsWith("Funds"));
  assert.equal(funds.background, "#ffffff");
  assert.ok(funds.ok);
  // White Main Font on the Light HUD is the invisible-text case.
  const invisible = { ...ORIGINAL_LIGHT, "Main Font": "#ffffff" };
  const warnings = contrastWarnings(invisible, "Light");
  assert.ok(warnings.length >= 3);
  assert.ok(warnings[0].ratio < 1.2);
  assert.ok(warnings.some((w) => w.label.includes("HUD Background 1")));
  // Dark keeps white hover/selected and the #141414 pressed inverse.
  // Ocean/Forest sit on Colourful with a near-white Main Font:
  // selected/pressed text follows Dark logic, not strengthened
  // near-white on the Light Accent fill.
  for (const name of ["Ocean", "Forest"]) {
    const gallery = GALLERY_PRESETS.find((g) => g.name === name).colours;
    const checks = contrastChecks(gallery, "Colourful");
    const sel = checks.find((c) => c.label.startsWith("Selected tab"));
    assert.equal(sel.foreground, "#ffffff", name);
    const pressed = checks.find((c) => c.label.startsWith("Pressed"));
    assert.ok(pressed.ratio > 3, `${name} pressed ratio ${pressed.ratio}`);
  }
  const darkChecks = contrastChecks(PRISM_GREEN_DARK, "Dark");
  assert.equal(darkChecks.find((c) => c.label.startsWith("Hover")).foreground, "#ffffff");
  assert.equal(darkChecks.find((c) => c.label.startsWith("Pressed")).foreground, "#141414");
});

test("palette history undo/redo, coalescing and redo invalidation", () => {
  const snap = (accent, selectedPreset = "Custom") => ({
    preset: "Light",
    colours: { "Main Accent": accent },
    opacity: "0.75",
    customColourKeys: [],
    selectedPreset,
  });
  const history = new PaletteHistory(snap("#111111", "PrismUI Green"));
  assert.equal(history.canUndo, false);
  // Picker drag: rapid pushes with one key collapse to one entry.
  history.push(snap("#222222"), { coalesceKey: "colour:Main Accent", now: 1000 });
  history.push(snap("#333333"), { coalesceKey: "colour:Main Accent", now: 1200 });
  history.push(snap("#444444"), { coalesceKey: "colour:Main Accent", now: 1400 });
  assert.equal(history.entries.length, 2);
  assert.equal(history.current.colours["Main Accent"], "#444444");
  assert.equal(history.undo().colours["Main Accent"], "#111111");
  assert.equal(history.current.selectedPreset, "PrismUI Green");
  assert.equal(history.redo().colours["Main Accent"], "#444444");
  history.undo();
  // A new edit after undo clears redo.
  history.push(snap("#555555"), { now: 5000 });
  assert.equal(history.canRedo, false);
  assert.equal(history.redo(), null);
  // Identical snapshots and selection renames add no entry.
  assert.equal(history.push(snap("#555555"), { now: 6000 }), false);
  history.replaceCurrent(snap("#555555", "My Saved"));
  assert.equal(history.current.selectedPreset, "My Saved");
  assert.equal(history.undo().colours["Main Accent"], "#111111");
});

test("Needs Bar Background defaults to white everywhere and is preserved", () => {
  // Listed right after Loading Bar in the detailed controls order.
  assert.equal(
    COLOUR_KEYS.indexOf("Needs Bar Background"),
    COLOUR_KEYS.indexOf("Loading Bar") + 1,
  );
  assert.equal(NEEDS_BAR_BACKGROUND_DEFAULT, "#ffffff");
  for (const mode of ["Light", "Colourful", "Dark"]) {
    assert.equal(DEFAULT_COLOURS["Needs Bar Background"][mode], "#ffffff", mode);
    assert.equal(basePaletteForMode(mode)["Needs Bar Background"], "#ffffff", mode);
  }
  for (const gallery of GALLERY_PRESETS) {
    assert.equal(gallery.colours["Needs Bar Background"], "#ffffff", gallery.name);
  }
  // Not accent-derived: regeneration preserves a chosen value even
  // when it was not marked as an explicit detailed edit, and old
  // palettes without the key fall back to white.
  const chosen = { ...modeDefaults("Dark"), "Needs Bar Background": "#223344" };
  assert.equal(
    regenerateFromAccent(chosen, "#f28bab", "Dark")["Needs Bar Background"],
    "#223344",
  );
  assert.equal(
    regenerateFromAccent(chosen, "#f28bab", "Dark", new Set(["Needs Bar Background"]))["Needs Bar Background"],
    "#223344",
  );
  const legacy = { ...modeDefaults("Light") };
  delete legacy["Needs Bar Background"];
  assert.equal(
    regenerateFromAccent(legacy, "#f28bab", "Light")["Needs Bar Background"],
    "#ffffff",
  );
  // Mode transforms preserve it too.
  assert.equal(coloursForMode(chosen, "Light")["Needs Bar Background"], "#223344");
  assert.equal(coloursForMode(legacy, "Dark")["Needs Bar Background"], "#ffffff");
});

test("contrast checker covers the needs fill on its background", () => {
  assert.equal(NEEDS_FILL, "#8cff5c");
  const checks = contrastChecks(modeDefaults("Dark"), "Dark");
  const needs = checks.find((c) => c.label === "Needs fill on Needs Bar Background");
  assert.ok(needs);
  assert.equal(needs.foreground, "#8cff5c");
  assert.equal(needs.background, "#ffffff");
  // Green on the white default track is the original look
  // (1.27:1) and must not warn; only a background approaching
  // the fill colour itself warns.
  assert.ok(needs.ratio < 1.5, `needs ratio ${needs.ratio}`);
  assert.equal(needs.ok, true);
  const vanished = contrastChecks(
    { ...modeDefaults("Dark"), "Needs Bar Background": "#8cff5c" },
    "Dark",
  ).find((c) => c.label.startsWith("Needs fill"));
  assert.equal(vanished.ok, false);
  const dark = contrastChecks(
    { ...modeDefaults("Dark"), "Needs Bar Background": "#111111" },
    "Dark",
  ).find((c) => c.label.startsWith("Needs fill"));
  assert.ok(dark.ratio > 10, `dark needs ratio ${dark.ratio}`);
  assert.ok(dark.ok);
  // Palettes from before the control existed check against white.
  const legacy = { ...modeDefaults("Light") };
  delete legacy["Needs Bar Background"];
  assert.equal(
    contrastChecks(legacy, "Light").find((c) => c.label.startsWith("Needs fill")).background,
    "#ffffff",
  );
});

test("career title falls back to Main Font only on a near-identical collision", () => {
  // Colourful: Dark Accent == HUD Background 1 (#c398ff), 1.00:1.
  assert.equal(careerTitleColour(modeDefaults("Colourful")), "#545354");
  // Dark keeps the PrismUI green title; Light keeps its Dark Accent.
  assert.equal(careerTitleColour(modeDefaults("Dark")), "#618422");
  assert.equal(careerTitleColour(modeDefaults("Light")), "#c398ff");
  // David's Rose custom is low-contrast (1.34:1) but legible: kept.
  const rose = {
    ...modeDefaults("Colourful"),
    "Dark Accent": "#ec5d89",
    "HUD Background 1": "#df90a9",
    "Main Font": "#5a3542",
  };
  assert.ok(contrastRatio("#ec5d89", "#df90a9") > CAREER_TITLE_MIN_CONTRAST);
  assert.equal(careerTitleColour(rose), "#ec5d89");
  // A custom collision triggers the fallback too.
  const custom = {
    ...modeDefaults("Dark"),
    "Dark Accent": "#123456",
    "HUD Background 1": "#123456",
  };
  assert.equal(careerTitleColour(custom), "#ebebeb");
  // If Main Font collides as well, black/white wins by contrast.
  const allCollide = { ...custom, "Main Font": "#123456" };
  assert.equal(careerTitleColour(allCollide), "#ffffff");
});
