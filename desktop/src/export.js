function pad(number) {
  return String(number).padStart(2, "0");
}

function exportDate(ms) {
  const date = new Date(ms);
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
}

// A fixed form in local time, so that the file is the same on each computer.
function exportTime(ms) {
  const date = new Date(ms);
  return `${exportDate(ms)} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function exportSummary(notes, now) {
  const count = notes.length === 1 ? "1 note" : `${notes.length} notes`;
  return `Exported ${exportTime(now)}, ${count}.`;
}

function newestFirst(notes) {
  return [...notes].sort((a, b) => b.time - a.time);
}

function exportMarkdown(notes, now) {
  const blocks = ["# Lacuna notes", exportSummary(notes, now)];
  for (const note of newestFirst(notes)) {
    // Two spaces at the end of a line keep the line break in a Markdown viewer.
    blocks.push(`## ${exportTime(note.time)}`, note.text.split("\n").join("  \n"));
  }
  return `${blocks.join("\n\n")}\n`;
}

function exportText(notes, now) {
  const lines = ["Lacuna notes", exportSummary(notes, now), ""];
  for (const note of newestFirst(notes)) {
    lines.push(exportTime(note.time), note.text, "");
  }
  return lines.join("\n");
}

function exportFileName(now) {
  return `lacuna-notes-${exportDate(now)}`;
}
