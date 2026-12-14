const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

// avatar.js is a plain browser script, so load it into a sandbox.
const source = fs.readFileSync(path.join(__dirname, "../src/avatar.js"), "utf8");
const sandbox = {};
vm.runInNewContext(`${source}; this.api = { AVATAR_LOOKS, avatarLooks, avatarPicture };`, sandbox);
const { AVATAR_LOOKS, avatarLooks, avatarPicture } = sandbox.api;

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

test("gives a look to each agent also when there are more agents than looks", () => {
  const many = Array.from({ length: 30 }, (_, index) => `agent-${index}`);
  const looks = plain(avatarLooks(many, {}));
  assert.equal(Object.keys(looks).length, 30);
  assert.equal(new Set(Object.values(looks)).size, AVATAR_LOOKS);
});
