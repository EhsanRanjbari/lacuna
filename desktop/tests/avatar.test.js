const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

// avatar.js is a plain browser script, so load it into a sandbox.
const source = fs.readFileSync(path.join(__dirname, "../src/avatar.js"), "utf8");
const sandbox = {};
vm.runInNewContext(`${source}; this.api = { AVATAR_LOOKS, avatarLooks, avatarPicture, nextAvatarLook };`, sandbox);
const { AVATAR_LOOKS, avatarLooks, avatarPicture, nextAvatarLook } = sandbox.api;

const IDS = ["build", "plan", "Bed_suka", "Bed_sulan", "Bed_sulize", "Bed_suriewer"];
const plain = (value) => JSON.parse(JSON.stringify(value));

test("has twelve looks: two animals in six colors", () => {
  assert.equal(AVATAR_LOOKS, 12);
  const pictures = new Set();
  for (let look = 0; look < AVATAR_LOOKS; look += 1) {
    const { animal, hue } = avatarPicture(look);
    assert.ok(["cat", "dog"].includes(animal));
    pictures.add(`${animal} ${hue}`);
  }
  assert.equal(pictures.size, 12);
});

test("gives each agent a different look, the same one each time", () => {
  const looks = plain(avatarLooks(IDS, {}));
  assert.deepEqual(Object.keys(looks), IDS);
  assert.equal(new Set(Object.values(looks)).size, IDS.length);
  for (const look of Object.values(looks)) assert.ok(look >= 0 && look < AVATAR_LOOKS);
  assert.deepEqual(plain(avatarLooks(IDS, {})), looks);
});

test("keeps the look that the user selected, and the others go around it", () => {
  const free = plain(avatarLooks(IDS, {}));
  const looks = plain(avatarLooks(IDS, { plan: free.build }));
  assert.equal(looks.plan, free.build);
  assert.notEqual(looks.build, free.build);
  assert.equal(new Set(Object.values(looks)).size, IDS.length);
});

test("ignores a selected look that is not valid", () => {
  const free = plain(avatarLooks(IDS, {}));
  assert.deepEqual(plain(avatarLooks(IDS, { build: 12, plan: -1, Bed_suka: "3", other: 2 })), free);
});

test("gives a look to an agent whose id is a name that each object has", () => {
  const ids = ["constructor", "toString", "valueOf", "__proto__"];
  const looks = avatarLooks(ids, {});
  for (const id of ids) {
    assert.ok(Number.isInteger(looks[id]) && looks[id] >= 0 && looks[id] < AVATAR_LOOKS, id);
    assert.ok(Number.isInteger(nextAvatarLook(looks, id)), id);
  }
  assert.equal(new Set(ids.map((id) => looks[id])).size, ids.length);
});

test("a change of one avatar does not move a different one", () => {
  // "build" and "Bed_suka" get the same look from their ids, so the list has a collision.
  for (const clicked of IDS) {
    const chosen = {};
    let looks = avatarLooks(IDS, chosen);
    const others = IDS.filter((id) => id !== clicked);
    const seen = new Set([looks[clicked]]);
    for (let click = 0; click < AVATAR_LOOKS; click += 1) {
      const before = others.map((id) => looks[id]);
      chosen[clicked] = nextAvatarLook(looks, clicked);
      looks = avatarLooks(IDS, chosen);
      assert.equal(looks[clicked], chosen[clicked]);
      assert.deepEqual(others.map((id) => looks[id]), before, clicked);
      seen.add(looks[clicked]);
    }
    // The clicks go through all looks that the other five agents do not have.
    assert.equal(seen.size, AVATAR_LOOKS - 5, clicked);
  }
});

test("clicks on many avatars of many lists do not move a different one", () => {
  let seed = 7;
  const random = (limit) => {
    seed = (seed * 1103515245 + 12345) % 2147483648;
    return seed % limit;
  };
  for (let list = 0; list < 300; list += 1) {
    const ids = Array.from({ length: 2 + random(9) }, (_, index) => `a${random(1000)}-${index}`);
    const chosen = {};
    let looks = avatarLooks(ids, chosen);
    for (let click = 0; click < 30; click += 1) {
      const clicked = ids[random(ids.length)];
      const before = ids.filter((id) => id !== clicked).map((id) => looks[id]);
      chosen[clicked] = nextAvatarLook(looks, clicked);
      looks = avatarLooks(ids, chosen);
      assert.deepEqual(ids.filter((id) => id !== clicked).map((id) => looks[id]), before);
      assert.equal(new Set(ids.map((id) => looks[id])).size, ids.length);
    }
  }
});

test("with no free look, a change goes to the next look", () => {
  const many = Array.from({ length: 12 }, (_, index) => `agent-${index}`);
  const looks = avatarLooks(many, {});
  assert.equal(nextAvatarLook(looks, "agent-0"), (looks["agent-0"] + 1) % AVATAR_LOOKS);
});

test("gives a look to each agent also when there are more agents than looks", () => {
  const many = Array.from({ length: 30 }, (_, index) => `agent-${index}`);
  const looks = plain(avatarLooks(many, {}));
  assert.equal(Object.keys(looks).length, 30);
  assert.equal(new Set(Object.values(looks)).size, AVATAR_LOOKS);
});
