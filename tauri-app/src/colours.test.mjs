import assert from "node:assert/strict";
import test from "node:test";

import {
  COLOUR_KEYS,
  DEFAULT_COLOURS,
  BASE_PRESET,
  GALLERY_PRESETS,
  PRESET_PALETTES,
  PRISM_GREEN_DARK,
  coloursForMode,
  generateShades,
  generateSurfaceColours,
  regenerateFromAccent,
} from "./colours.js";

const LILAC_RESIDUE = ["#b179ff", "#c398ff", "#dbb6ff", "#d4b6ff", "#e7d6ff", "#f7f0ff"];

function modeDefaults(mode) {
  const colours = {};
  for (const key of COLOUR_KEYS) colours[key] = DEFAULT_COLOURS[key][mode];
  return colours;
}

test("Dark mode is the PrismUI Green Dark palette exactly", () => {
  assert.deepEqual(modeDefaults("Dark"), PRISM_GREEN_DARK);
  assert.equal(DEFAULT_COLOURS["Opacity"]["Dark"], "1");
});

test("Light and Colourful are the same green palette transformed, no lilac", () => {
  assert.deepEqual(modeDefaults("Light"), {
    "Main Font": "#545354",
    "Darkest Accent": "#435c17",
    "Dark Accent": "#618422",
    "Main Accent": "#7fad2d",
    "Light Accent": "#9acd3f",
    "Background Light": "#e9f1da",
    "Background Dark": "#dcebc2",
    "HUD Background 1": "#f3f5ef",
    "HUD Background 2": "#fafbf9",
    "HUD Accent Light": "#ffffff",
    "HUD Accent Dark": "#bacd98",
    "Loading Bar": "#7fad2d",
  });
  assert.deepEqual(modeDefaults("Colourful"), {
    "Main Font": "#545354",
    "Darkest Accent": "#435c17",
    "Dark Accent": "#618422",
    "Main Accent": "#7fad2d",
    "Light Accent": "#9acd3f",
    "Background Light": "#e5f1d0",
    "Background Dark": "#d4eaae",
    "HUD Background 1": "#c3df90",
    "HUD Background 2": "#e5f1d0",
    "HUD Accent Light": "#f6f9f0",
    "HUD Accent Dark": "#c3df90",
    "Loading Bar": "#7fad2d",
  });
  assert.equal(DEFAULT_COLOURS["Opacity"]["Light"], "0.75");
  assert.equal(DEFAULT_COLOURS["Opacity"]["Colourful"], "0.80");
  for (const mode of ["Light", "Colourful"]) {
    for (const value of Object.values(modeDefaults(mode))) {
      assert.ok(!LILAC_RESIDUE.includes(value), `${mode} keeps lilac ${value}`);
    }
  }
});

test("mode transform keeps the accent family and regenerates surfaces from it", () => {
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
      assert.ok(!LILAC_RESIDUE.includes(value), `${mode} keeps lilac ${value}`);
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
  assert.equal(rose["Main Font"], "#5a3542");
  assert.equal(rose["Main Accent"], "#f28bab");
  assert.equal(rose["HUD Accent Dark"], "#ffa7c3");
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

test("preset dropdown lists PrismUI Green first, then the gallery", () => {
  assert.deepEqual(
    PRESET_PALETTES.map((preset) => preset.name),
    ["PrismUI Green", "Ocean", "Rose", "Sunset", "Forest", "Lavender", "Mono"],
  );
  assert.equal(BASE_PRESET.colours, PRISM_GREEN_DARK);
  assert.equal(BASE_PRESET.base, "Dark");
  // Selecting the base preset in Light/Colourful transforms the same
  // palette; in Dark it is exact.
  assert.equal(coloursForMode(BASE_PRESET.colours, "Light")["Background Light"], "#e9f1da");
  assert.equal(coloursForMode(BASE_PRESET.colours, "Colourful")["HUD Background 1"], "#c3df90");
  assert.deepEqual(coloursForMode(BASE_PRESET.colours, "Dark"), PRISM_GREEN_DARK);
});
