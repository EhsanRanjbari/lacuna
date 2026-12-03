const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

// export.js is a plain browser script, so load it into a sandbox.
const source = fs.readFileSync(path.join(__dirname, "../src/export.js"), "utf8");
const sandbox = {};
vm.runInNewContext(`${source}; this.api = { exportMarkdown, exportText, exportFileName };`, sandbox);
const { exportMarkdown, exportText, exportFileName } = sandbox.api;

// Local times, so that the result does not depend on the time zone of the computer.
const now = new Date(2026, 11, 3, 15, 40).getTime();
const notes = [
  { id: 1, text: "old note", color: "#8b7cf6", time: new Date(2026, 11, 2, 20, 50).getTime() },
  { id: 2, text: "first line\nsecond line", color: "#4ea8de", time: new Date(2026, 11, 3, 9, 5).getTime() },
];

test("makes Markdown with the newest note first", () => {
  assert.equal(
    exportMarkdown(notes, now),
    [
      "# Lacuna notes",
      "",
      "Exported 2026-12-03 15:40, 2 notes.",
      "",
      "## 2026-12-03 09:05",
      "",
      "first line  ",
      "second line",
      "",
      "## 2026-12-02 20:50",
      "",
      "old note",
      "",
    ].join("\n")
  );
});

test("makes plain text with the newest note first", () => {
  assert.equal(
    exportText(notes, now),
    [
      "Lacuna notes",
      "Exported 2026-12-03 15:40, 2 notes.",
      "",
      "2026-12-03 09:05",
      "first line",
      "second line",
      "",
      "2026-12-02 20:50",
      "old note",
      "",
    ].join("\n")
  );
});

test("writes the count of one note in the singular", () => {
  assert.match(exportMarkdown([notes[0]], now), /, 1 note\.\n/);
  assert.match(exportText([notes[0]], now), /, 1 note\.\n/);
});

test("makes a file with only the heading for an empty list", () => {
  assert.equal(exportMarkdown([], now), "# Lacuna notes\n\nExported 2026-12-03 15:40, 0 notes.\n");
  assert.equal(exportText([], now), "Lacuna notes\nExported 2026-12-03 15:40, 0 notes.\n");
});

test("keeps the note text as it is", () => {
  const special = [{ id: 3, text: "# not a heading <b>x</b> سلام 🙂", color: "", time: now }];
  assert.ok(exportMarkdown(special, now).includes("\n\n# not a heading <b>x</b> سلام 🙂\n"));
  assert.ok(exportText(special, now).includes("\n# not a heading <b>x</b> سلام 🙂\n"));
});

test("does not change the list of notes", () => {
  const copy = JSON.stringify(notes);
  exportMarkdown(notes, now);
  exportText(notes, now);
  assert.equal(JSON.stringify(notes), copy);
});

test("makes the file name from the local date", () => {
  assert.equal(exportFileName(now), "lacuna-notes-2026-12-03");
  assert.equal(exportFileName(new Date(2027, 0, 5, 1, 2).getTime()), "lacuna-notes-2027-01-05");
});
