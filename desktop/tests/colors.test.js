const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

// colors.js is a plain browser script, so load it into a sandbox.
const source = fs.readFileSync(path.join(__dirname, "../src/colors.js"), "utf8");
const sandbox = {};
vm.runInNewContext(`${source}; this.api = { COLORS, nextColor };`, sandbox);
const { COLORS, nextColor } = sandbox.api;

test("has seven different colors", () => {
  assert.equal(COLORS.length, 7);
  assert.equal(new Set(COLORS).size, 7);
  for (const color of COLORS) assert.match(color, /^#[0-9a-f]{6}$/);
});

test("goes through all colors and starts again", () => {
  let color = COLORS[0];
  const seen = [];
  for (let i = 0; i < COLORS.length; i += 1) {
    seen.push(color);
    color = nextColor(color);
  }
  assert.deepEqual(seen, [...COLORS]);
  assert.equal(color, COLORS[0]);
});

test("starts at the first color for a color that is not in the palette", () => {
  assert.equal(nextColor("#000000"), COLORS[0]);
  assert.equal(nextColor(""), COLORS[0]);
});
