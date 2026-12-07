// Returns the notes that contain each word of the query in their text.
// Capital letters and small letters are equal. An empty query returns all notes.
function filterNotes(notes, query) {
  // toLowerCase, not toLocaleLowerCase: the result must not depend on the language of the computer.
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return notes;
  return notes.filter((note) => {
    const text = note.text.toLowerCase();
    return words.every((word) => text.includes(word));
  });
}
