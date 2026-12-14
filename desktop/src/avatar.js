// The looks of an agent avatar: an animal and a turn of its colors.
var AVATAR_ANIMALS = ["cat", "dog"];
var AVATAR_HUES = [0, 60, 120, 180, 240, 300];
var AVATAR_LOOKS = AVATAR_ANIMALS.length * AVATAR_HUES.length;

function avatarHash(text) {
  let hash = 0;
  for (let i = 0; i < text.length; i += 1) hash = (hash * 31 + text.charCodeAt(i)) >>> 0;
  return hash;
}

// The looks without a selection of the user: each agent gets a look from its id, or the next
// free look if an agent before it in the list has that one.
function automaticLooks(ids) {
  // No inherited names: an agent can have an id such as "constructor".
  const looks = Object.create(null);
  const used = new Set();
  for (const id of ids) {
    let look = avatarHash(id) % AVATAR_LOOKS;
    for (let step = 0; step < AVATAR_LOOKS && used.has(look); step += 1) {
      look = (look + 1) % AVATAR_LOOKS;
    }
    looks[id] = look;
    used.add(look);
  }
  return looks;
}

// Gives each agent a look: { id: number }. A look that the user selected stays. Each other
// agent has its automatic look, which does not depend on the selections: it moves to a free
// look only if a selection took it. Two agents have the same look only when the list has
// more agents than looks.
function avatarLooks(ids, chosen) {
  const looks = automaticLooks(ids);
  const selected = new Set();
  const taken = new Set();
  for (const id of ids) {
    const look = Object.hasOwn(chosen, id) ? chosen[id] : undefined;
    if (Number.isInteger(look) && look >= 0 && look < AVATAR_LOOKS) {
      looks[id] = look;
      selected.add(id);
      taken.add(look);
    }
  }
  const used = new Set(ids.map((id) => looks[id]));
  for (const id of ids) {
    if (selected.has(id) || !taken.has(looks[id])) continue;
    let look = looks[id];
    for (let step = 0; step < AVATAR_LOOKS && used.has(look); step += 1) {
      look = (look + 1) % AVATAR_LOOKS;
    }
    looks[id] = look;
    used.add(look);
  }
  return looks;
}

// The look after the look of this agent, without the looks of the other agents, so that a
// change of one avatar does not move a different one. With no free look, it is the next look.
function nextAvatarLook(looks, id) {
  const used = new Set(Object.keys(looks).filter((other) => other !== id).map((other) => looks[other]));
  const next = (looks[id] + 1) % AVATAR_LOOKS;
  let look = next;
  for (let step = 0; step < AVATAR_LOOKS && used.has(look); step += 1) {
    look = (look + 1) % AVATAR_LOOKS;
  }
  return used.has(look) || look === looks[id] ? next : look;
}

// The picture file and the turn of the colors, in degrees, of a look.
function avatarPicture(look) {
  return {
    animal: AVATAR_ANIMALS[look % AVATAR_ANIMALS.length],
    hue: AVATAR_HUES[Math.floor(look / AVATAR_ANIMALS.length) % AVATAR_HUES.length],
  };
}
