const PENCIL_ICON =
  '<svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M11 2.5l2.5 2.5L5.5 13l-3.2.7.7-3.2z"/><path d="M9.5 4l2.5 2.5"/></svg>';

// A list of notes, newest first, with edit and delete for each note.
// `invoke` calls the backend. `onRender(notes)` runs after each render of the list.
// `onDone()` runs after an edit closes and after a delete, so that the page can move the focus.
function createNotesList(listEl, { invoke, onRender, onDone = () => {} }) {
  let notes = [];
  // The note in edit mode: { id, text }. It is kept here because each data change rebuilds the list.
  let editing = null;
  let saving = false;

  function renderEditor(li) {
    const area = document.createElement("textarea");
    area.className = "edit";
    area.value = editing.text;
    area.addEventListener("input", () => {
      editing.text = area.value;
      area.classList.remove("invalid");
      area.title = "";
    });
    area.addEventListener("keydown", (event) => {
      if (event.key !== "Escape" && event.key !== "Enter") return;
      // These two keys are for the editor only. The page must not also close or save something.
      event.stopPropagation();
      if (event.key === "Escape") {
        cancelEdit();
      } else if (!event.shiftKey) {
        event.preventDefault();
        if (!event.repeat) saveEdit();
      }
    });

    const actions = document.createElement("div");
    actions.className = "actions";

    const cancel = document.createElement("button");
    cancel.type = "button";
    cancel.textContent = "Cancel";
    cancel.title = "Esc";
    cancel.addEventListener("click", cancelEdit);

    const save = document.createElement("button");
    save.type = "button";
    save.className = "primary";
    save.textContent = "Save";
    save.title = "Enter";
    save.addEventListener("click", saveEdit);

    actions.append(cancel, save);
    li.classList.add("editing");
    li.append(area, actions);
  }

  function renderNotes() {
    if (editing && !notes.some((note) => note.id === editing.id)) editing = null;

    // Keep the caret only if the user was in the editor. Do not take the focus from other fields.
    const active = document.activeElement;
    const selection =
      active && active.classList.contains("edit")
        ? [active.selectionStart, active.selectionEnd]
        : null;

    const sorted = [...notes].sort((a, b) => b.time - a.time);
    listEl.replaceChildren(
      ...sorted.map((note) => {
        const li = document.createElement("li");
        li.className = "note";
        li.style.setProperty("--c", note.color);

        if (editing && editing.id === note.id) {
          renderEditor(li);
          return li;
        }

        const p = document.createElement("p");
        p.textContent = note.text;

        const time = document.createElement("time");
        time.textContent = formatTime(note.time);

        const edit = document.createElement("button");
        edit.type = "button";
        edit.className = "icon edit-button";
        edit.innerHTML = PENCIL_ICON;
        edit.title = "Edit";
        edit.setAttribute("aria-label", "Edit");
        edit.addEventListener("click", () => startEdit(note));

        const del = document.createElement("button");
        del.type = "button";
        del.className = "icon delete-button";
        del.textContent = "×";
        del.title = "Delete";
        del.addEventListener("click", async () => {
          try {
            await invoke("delete_note", { id: note.id });
          } catch (error) {
            del.title = `The note was not deleted: ${error}`;
            return;
          }
          // An edit of a different note stays open, so the caret goes back to it.
          if (editing) focusEditor();
          else onDone();
        });

        li.append(p, time, edit, del);
        return li;
      })
    );

    if (selection) {
      const area = listEl.querySelector(".edit");
      if (area) {
        area.focus({ preventScroll: true });
        area.setSelectionRange(...selection);
      }
    }
    onRender(notes);
  }

  function focusEditor() {
    const area = listEl.querySelector(".edit");
    if (!area) return;
    area.focus();
    area.setSelectionRange(area.value.length, area.value.length);
  }

  function showEditError(message) {
    const area = listEl.querySelector(".edit");
    if (!area) return;
    area.classList.add("invalid");
    area.title = message;
    area.focus();
  }

  async function startEdit(note) {
    // An open edit is saved first. If that save fails, it stays open and this one does not start.
    if (editing && !(await saveEdit())) return;
    editing = { id: note.id, text: note.text };
    renderNotes();
    focusEditor();
  }

  function cancelEdit() {
    if (!editing || saving) return;
    editing = null;
    renderNotes();
    onDone();
  }

  // Returns true when the edit mode is closed.
  async function saveEdit() {
    if (!editing || saving) return false;
    const { id } = editing;
    const value = editing.text.trim();
    if (!value) {
      showEditError("A note cannot be empty. Use Cancel, or delete the note.");
      return false;
    }
    const note = notes.find((n) => n.id === id);
    if (note && note.text !== value) {
      saving = true;
      try {
        await invoke("update_note", { id, text: value });
        note.text = value;
      } catch (error) {
        showEditError(`The note was not saved: ${error}`);
        return false;
      } finally {
        saving = false;
      }
    }
    editing = null;
    renderNotes();
    onDone();
    return true;
  }

  return {
    setNotes(next) {
      notes = next;
      renderNotes();
    },
    cancelEdit,
    isEditing: () => editing !== null,
    editingId: () => (editing ? editing.id : null),
  };
}
