const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

// search.js is a plain browser script, so load it into a sandbox.
const source = fs.readFileSync(path.join(__dirname, "../src/search.js"), "utf8");
const sandbox = {};
vm.runInNewContext(`${source}; this.api = { filterNotes, notesToShow };`, sandbox);
const { filterNotes, notesToShow } = sandbox.api;

const notes = [
  { id: 1, text: "Call the supplier about the gripper" },
  { id: 2, text: "INFO: order M6 bolts" },
  { id: 3, text: "Gripper idea\nsecond line with bolts" },
  { id: 4, text: "سلام دنیا 🙂" },
];
const ids = (query) => filterNotes(notes, query).map((note) => note.id);

test("returns all notes for an empty query", () => {
  assert.deepEqual(ids(""), [1, 2, 3, 4]);
  assert.deepEqual(ids("  \t "), [1, 2, 3, 4]);
});

test("ignores the difference between capital and small letters", () => {
  assert.deepEqual(ids("gripper"), [1, 3]);
  assert.deepEqual(ids("GRIPPER"), [1, 3]);
  assert.deepEqual(ids("info"), [2]);
});

test("finds only notes that contain all words", () => {
  assert.deepEqual(ids("bolts"), [2, 3]);
  assert.deepEqual(ids("bolts gripper"), [3]);
  assert.deepEqual(ids("  bolts   order "), [2]);
});

test("finds a part of a word and text on a second line", () => {
  assert.deepEqual(ids("suppl"), [1]);
  assert.deepEqual(ids("second"), [3]);
});

test("finds text that is not ASCII", () => {
  assert.deepEqual(ids("دنیا"), [4]);
  assert.deepEqual(ids("🙂"), [4]);
});

test("returns an empty list when no note matches", () => {
  assert.deepEqual(ids("nothing"), []);
});

test("does not change the list of notes", () => {
  const copy = JSON.stringify(notes);
  filterNotes(notes, "gripper");
  assert.equal(JSON.stringify(notes), copy);
});

test("keeps the note in edit mode in the list when the search does not find it", () => {
  assert.deepEqual(notesToShow(notes, "bolts", 1).map((note) => note.id), [2, 3, 1]);
  assert.deepEqual(notesToShow(notes, "nothing", 4).map((note) => note.id), [4]);
});

test("does not add the note in edit mode a second time", () => {
  assert.deepEqual(notesToShow(notes, "bolts", 2).map((note) => note.id), [2, 3]);
  assert.deepEqual(notesToShow(notes, "", 2).map((note) => note.id), [1, 2, 3, 4]);
});

test("ignores an edit of a note that does not exist, and no edit", () => {
  assert.deepEqual(notesToShow(notes, "bolts", 99).map((note) => note.id), [2, 3]);
  assert.deepEqual(notesToShow(notes, "bolts", null).map((note) => note.id), [2, 3]);
});
