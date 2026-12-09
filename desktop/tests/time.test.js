const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

// time.js is a plain browser script, so load it into a sandbox.
const source = fs.readFileSync(path.join(__dirname, "../src/time.js"), "utf8");
const sandbox = {};
vm.runInNewContext(`${source}; this.api = { relativeTime, folderName };`, sandbox);
const { relativeTime, folderName } = sandbox.api;

const now = new Date(2026, 11, 9, 12, 0).getTime();
const minute = 60000;

test("gives the age in minutes, hours and days", () => {
  assert.equal(relativeTime(now, now), "now");
  assert.equal(relativeTime(now - 59000, now), "now");
  assert.equal(relativeTime(now - minute, now), "1 min");
  assert.equal(relativeTime(now - 59 * minute, now), "59 min");
  assert.equal(relativeTime(now - 60 * minute, now), "1 h");
  assert.equal(relativeTime(now - 23 * 60 * minute, now), "23 h");
  assert.equal(relativeTime(now - 24 * 60 * minute, now), "1 d");
  assert.equal(relativeTime(now - 29 * 24 * 60 * minute, now), "29 d");
});

test("gives a date for an old time, and 'now' for a time in the future", () => {
  const old = relativeTime(now - 40 * 24 * 60 * minute, now);
  assert.match(old, /2026/);
  assert.equal(relativeTime(now + 5 * minute, now), "now");
});

test("gives the last part of a folder", () => {
  assert.equal(folderName("/home/you/project"), "project");
  assert.equal(folderName("/home/you/project/"), "project");
  assert.equal(folderName("/"), "/");
  assert.equal(folderName(""), "");
});
