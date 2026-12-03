const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

// shortcut.js is a plain browser script, so load it into a sandbox.
const source = fs.readFileSync(path.join(__dirname, "../src/shortcut.js"), "utf8");
const sandbox = {};
vm.runInNewContext(`${source}; this.api = { keyLabel, shortcutFromEvent };`, sandbox);
const { keyLabel, shortcutFromEvent } = sandbox.api;

function keydown(key, code, keyCode, modifiers = "") {
  return {
    key,
    code,
    keyCode,
    ctrlKey: modifiers.includes("c"),
    altKey: modifiers.includes("a"),
    shiftKey: modifiers.includes("s"),
    metaKey: modifiers.includes("m"),
  };
}

test("makes the combination text in a fixed order", () => {
  assert.equal(shortcutFromEvent(keydown("n", "KeyN", 78, "ca")), "Control+Alt+KeyN");
  assert.equal(shortcutFromEvent(keydown("J", "KeyJ", 74, "cs")), "Control+Shift+KeyJ");
  assert.equal(shortcutFromEvent(keydown("1", "Digit1", 49, "a")), "Alt+Digit1");
  assert.equal(shortcutFromEvent(keydown("F5", "F5", 116, "casm")), "Control+Alt+Shift+Super+F5");
  assert.equal(shortcutFromEvent(keydown(" ", "Space", 32, "c")), "Control+Space");
});

test("uses the letter of the keyboard layout, not the key position", () => {
  // On a QWERTZ keyboard, the key with the label Z is in the position of KeyY.
  assert.equal(shortcutFromEvent(keydown("z", "KeyY", 90, "c")), "Control+KeyZ");
});

test("waits while only modifier keys are down", () => {
  for (const key of ["Control", "Alt", "Shift", "Meta", "AltGraph"]) {
    assert.equal(shortcutFromEvent(keydown(key, `${key}Left`, 17, "c")), "");
  }
});

test("refuses a key without Ctrl, Alt or Win", () => {
  assert.equal(shortcutFromEvent(keydown("n", "KeyN", 78)), null);
  assert.equal(shortcutFromEvent(keydown("N", "KeyN", 78, "s")), null);
  assert.equal(shortcutFromEvent(keydown("F5", "F5", 116)), null);
  assert.equal(shortcutFromEvent(keydown("F12", "F12", 123)), null);
  assert.equal(shortcutFromEvent(keydown("Unidentified", "", 0, "c")), null);
});

test("accepts F13 to F24 alone", () => {
  assert.equal(shortcutFromEvent(keydown("F13", "F13", 124)), "F13");
  assert.equal(shortcutFromEvent(keydown("F24", "F24", 135)), "F24");
});

test("makes short labels for the key caps", () => {
  assert.deepEqual(
    "Control+Alt+Shift+Super+KeyN".split("+").map(keyLabel),
    ["Ctrl", "Alt", "Shift", "Win", "N"]
  );
  assert.equal(keyLabel("Digit1"), "1");
  assert.equal(keyLabel("F13"), "F13");
  assert.equal(keyLabel("Space"), "Space");
});
