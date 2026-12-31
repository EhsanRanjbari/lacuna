const assert = require("node:assert");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

// The parser and markdown.js are plain browser scripts, so load them into a sandbox.
const read = (file) => fs.readFileSync(path.join(__dirname, "../src", file), "utf8");
const sandbox = {};
vm.runInNewContext(read("vendor/marked.umd.js"), sandbox);
vm.runInNewContext(
  `${read("markdown.js")}; this.api = { markdownTree, markdownElements, linkAddress, markdownParts, keepElements, placeElements, renderAnswer };`,
  sandbox
);
const { markdownTree, markdownElements, linkAddress } = sandbox.api;
const { markdownParts, keepElements, placeElements, renderAnswer } = sandbox.api;

// The tree as plain data of this context, so that deepEqual can compare it.
const tree = (text) => JSON.parse(JSON.stringify(markdownTree(text)));

// The parent of each element of the stub document that is in a stub parent.
const parents = new WeakMap();

// A small document that records what the code makes. It has no "innerHTML" and no "href".
function stubDocument() {
  const made = [];
  const element = (tag) => {
    const node = {
      tag,
      attributes: {},
      children: [],
      append: (...nodes) => node.children.push(...nodes),
      setAttribute: (name, value) => (node.attributes[name] = value),
      remove() {
        const siblings = parents.get(this).children;
        siblings.splice(siblings.indexOf(this), 1);
      },
    };
    made.push(node);
    return new Proxy(node, {
      set(target, name, value) {
        const allowed = ["textContent", "className", "title", "type"];
        assert.ok(allowed.includes(name), `the code must not set "${String(name)}"`);
        target[name] = value;
        return true;
      },
    });
  };
  return { made, createElement: element, createTextNode: (text) => ({ text }) };
}

// All text of a node of the stub document.
function textOf(node) {
  if (node.text !== undefined) return node.text;
  return (node.textContent || "") + node.children.map(textOf).join("");
}

test("makes the usual parts of an answer", () => {
  assert.deepEqual(tree("# Title\n\nA **bold** *soft* ~~old~~ `code` word.  \nNext"), [
    { tag: "h1", children: ["Title"] },
    {
      tag: "p",
      children: [
        "A ",
        { tag: "strong", children: ["bold"] },
        " ",
        { tag: "em", children: ["soft"] },
        " ",
        { tag: "del", children: ["old"] },
        " ",
        { tag: "code", children: ["code"] },
        " word.",
        { tag: "br" },
        "Next",
      ],
    },
  ]);
  assert.deepEqual(tree("> quote\n\n---"), [
    { tag: "blockquote", children: [{ tag: "p", children: ["quote"] }] },
    { tag: "hr" },
  ]);
});

test("makes lists, with a list in a list and with tasks", () => {
  assert.deepEqual(tree("- one\n  - two\n- [ ] open\n- [x] done"), [
    {
      tag: "ul",
      start: null,
      children: [
        {
          tag: "li",
          task: false,
          children: ["one", { tag: "ul", start: null, children: [{ tag: "li", task: false, children: ["two"] }] }],
        },
        { tag: "li", task: true, children: ["☐ ", "open"] },
        { tag: "li", task: true, children: ["☑ ", "done"] },
      ],
    },
  ]);
  assert.deepEqual(tree("3. three\n4. four"), [
    {
      tag: "ol",
      start: 3,
      children: [
        { tag: "li", task: false, children: ["three"] },
        { tag: "li", task: false, children: ["four"] },
      ],
    },
  ]);
  assert.equal(tree("1. one")[0].start, null);
});

test("makes a table with the align of its columns", () => {
  const [table] = tree("| a | b | c |\n|---|:-:|--:|\n| 1 | **2** | 3 |");
  assert.equal(table.tag, "table");
  const [head, body] = table.children;
  assert.deepEqual(head.children[0].children, [
    { tag: "th", align: "", children: ["a"] },
    { tag: "th", align: "center", children: ["b"] },
    { tag: "th", align: "right", children: ["c"] },
  ]);
  assert.deepEqual(body.children[0].children[1], {
    tag: "td",
    align: "center",
    children: [{ tag: "strong", children: ["2"] }],
  });
});

test("keeps the text of a code block, also when the block has no end yet", () => {
  assert.deepEqual(tree("```js\nlet a = '<b>';\n```"), [{ tag: "pre", text: "let a = '<b>';" }]);
  assert.deepEqual(tree("Text\n\n```\nfirst line\nsecond"), [
    { tag: "p", children: ["Text"] },
    { tag: "pre", text: "first line\nsecond" },
  ]);
  assert.deepEqual(tree("    indented"), [{ tag: "pre", text: "indented" }]);
});

test("shows HTML as text", () => {
  assert.deepEqual(tree("<script>alert(1)</script>"), [
    { tag: "p", children: ["<script>alert(1)</script>"] },
  ]);
  assert.deepEqual(tree("a <img src=x onerror=alert(1)> b"), [
    { tag: "p", children: ["a ", "<img src=x onerror=alert(1)>", " b"] },
  ]);
  assert.deepEqual(tree("a &amp; b &lt;c&gt; &quot;d&quot; &#39;e&#39; &copy;"), [
    { tag: "p", children: [`a & b <c> "d" 'e' &copy;`] },
  ]);
});

test("makes a link only for a web address", () => {
  assert.deepEqual(tree("[site](https://example.com/a?b=1) and http://example.org"), [
    {
      tag: "p",
      children: [
        { tag: "a", href: "https://example.com/a?b=1", children: ["site"] },
        " and ",
        { tag: "a", href: "http://example.org", children: ["http://example.org"] },
      ],
    },
  ]);
  for (const address of [
    "javascript:alert(1)",
    "data:text/html,x",
    "file:///C:/x",
    "mailto:a@b.c",
    "/relative",
    "vbscript:x",
  ]) {
    assert.deepEqual(tree(`[text](${address})`), [{ tag: "p", children: ["text"] }], address);
    assert.equal(linkAddress(address), "", address);
  }
  assert.equal(linkAddress(" HTTPS://Example.com/x "), "HTTPS://Example.com/x");
  assert.equal(linkAddress('https://example.com/"x'), "");
  assert.equal(linkAddress("https://example.com/a b"), "");
  assert.equal(linkAddress(`https://example.com/${"a".repeat(2000)}`), "");
  assert.equal(linkAddress(null), "");
});

test("does not load a picture", () => {
  assert.deepEqual(tree("![a cat](https://example.com/cat.png)"), [
    { tag: "p", children: [{ tag: "a", href: "https://example.com/cat.png", children: ["a cat"] }] },
  ]);
  assert.deepEqual(tree("![a cat](data:image/png;base64,AAAA)"), [
    { tag: "p", children: ["a cat"] },
  ]);
});

test("shows the plain text when the parser fails, and the raw text of a new token", () => {
  // A second sandbox, with a parser that the test controls.
  const other = { marked: {} };
  vm.runInNewContext(`${read("markdown.js")}; this.markdownTree = markdownTree;`, other);
  const result = (text) => JSON.parse(JSON.stringify(other.markdownTree(text)));
  other.marked.lexer = () => {
    throw new Error("broken");
  };
  assert.deepEqual(result("**text**"), [{ tag: "p", plain: true, children: ["**text**"] }]);
  other.marked.lexer = () => [
    { type: "later", raw: "block of a later version\n" },
    { type: "paragraph", tokens: [{ type: "later", raw: "inline" }] },
  ];
  assert.deepEqual(result("x"), [
    { tag: "p", children: ["block of a later version"] },
    { tag: "p", children: ["inline"] },
  ]);
});

test("makes only elements from the fixed list, with no address and no HTML", () => {
  const document = stubDocument();
  const answer = [
    "# Head",
    "Text with **bold**, `code`, [a link](https://example.com) and <b onclick=x>html</b>.",
    "[bad](javascript:alert(1)) ![pic](https://example.com/p.png)",
    "- item\n  1. inner",
    "> quote",
    "| a | b |\n|:-:|--:|\n| 1 | 2 |",
    "```html\n<script>alert(1)</script>\n```",
    "<iframe src=https://example.com></iframe>",
  ].join("\n\n");
  const elements = markdownElements(answer, document);
  const allowed = "p h1 strong code a ul ol li blockquote table thead tbody tr th td div button pre";
  for (const node of document.made) {
    assert.ok(allowed.split(" ").includes(node.tag), node.tag);
    for (const name of Object.keys(node.attributes)) {
      assert.ok(["role", "tabindex", "data-href", "start"].includes(name), name);
    }
  }
  const made = (tag) => document.made.filter((node) => node.tag === tag);
  // The links: no "href", and the address is for the click only.
  assert.deepEqual(
    made("a").map((node) => [node.attributes["data-href"], node.attributes.role, node.title]),
    [
      ["https://example.com", "link", "https://example.com"],
      ["https://example.com/p.png", "link", "https://example.com/p.png"],
    ]
  );
  // The code block: a copy button and the text as it is.
  const box = elements.find((node) => node.className === "code");
  assert.deepEqual(
    box.children.map((node) => node.tag),
    ["button", "pre"]
  );
  assert.equal(box.children[0].textContent, "Copy");
  assert.equal(textOf(box.children[1]), "<script>alert(1)</script>");
  // The table: a box of its own, and the align as a class.
  const table = elements.find((node) => node.className === "table");
  assert.equal(table.children[0].tag, "table");
  assert.deepEqual(
    made("td").map((node) => node.className),
    ["center", "right"]
  );
  // HTML is text.
  const all = elements.map(textOf).join("\n");
  assert.ok(all.includes("<b onclick=x>html</b>"));
  assert.ok(all.includes("<iframe src=https://example.com></iframe>"));
});

test("an element that is not in the list becomes a span", () => {
  const document = stubDocument();
  sandbox.extra = { tag: "script", children: ["x"] };
  vm.runInNewContext("this.out = markdownElement(extra, doc)", Object.assign(sandbox, { doc: document }));
  assert.equal(sandbox.out.tag, "span");
});

test("keeps a line break of the answer", () => {
  assert.deepEqual(tree("file one\nfile two"), [
    { tag: "p", children: ["file one", { tag: "br" }, "file two"] },
  ]);
});

test("a link text that is an address shows the address that opens", () => {
  const shown = (text) => tree(text)[0].children[0];
  assert.deepEqual(shown("[https://good.example/login](https://bad.example/login)"), {
    tag: "a",
    href: "https://bad.example/login",
    children: ["https://bad.example/login"],
  });
  assert.deepEqual(shown("[**www.good.example**](https://bad.example)").children, [
    "https://bad.example",
  ]);
  // A text that is the address, or that is not an address, stays.
  assert.deepEqual(shown("[https://a.example](https://a.example)").children, ["https://a.example"]);
  assert.deepEqual(shown("[the *site*](https://a.example)").children, [
    "the ",
    { tag: "em", children: ["site"] },
  ]);
  assert.equal(shown("[x](https://a.example/?a=1&amp;b=2)").href, "https://a.example/?a=1&b=2");
});

test("gives the blocks of an answer with their text", () => {
  const { defs, parts } = markdownParts("One\n\n- a\n- b\n\n[x]: https://a.example\n");
  assert.equal(defs, 1);
  assert.deepEqual(
    Array.from(parts, (part) => [part.raw.trim(), part.node.tag]),
    [
      ["One", "p"],
      ["- a\n- b", "ul"],
    ]
  );
});

test("keeps the elements that did not change", () => {
  let made = 0;
  const make = () => `element ${++made}`;
  const first = keepElements([], [{ id: "a", key: 1 }, { id: "b", key: 1 }], make);
  assert.deepEqual(Array.from(first, (entry) => entry.element), ["element 1", "element 2"]);
  // The same list: nothing is made. A new key or a new id: only that one is made.
  assert.deepEqual(keepElements(first, [{ id: "a", key: 1 }, { id: "b", key: 1 }], make), first);
  const second = keepElements(first, [{ id: "b", key: 1 }, { id: "a", key: 2 }, { id: "c", key: 1 }], make);
  assert.deepEqual(Array.from(second, (entry) => entry.element), ["element 2", "element 3", "element 4"]);
  // The same id two times: the second one is a new element.
  const twice = keepElements(second, [{ id: "b", key: 1 }, { id: "b", key: 1 }], make);
  assert.deepEqual(Array.from(twice, (entry) => entry.element), ["element 2", "element 5"]);
  assert.deepEqual(Array.from(keepElements(twice, [], make)), []);
  assert.equal(made, 5);
});

// A parent that counts each element that goes in or out.
function stubParent(children = []) {
  const parent = { children: [...children], moves: 0 };
  parent.insertBefore = (element, before) => {
    parent.moves += 1;
    parents.set(element, parent);
    const old = parent.children.indexOf(element);
    if (old >= 0) parent.children.splice(old, 1);
    const at = before ? parent.children.indexOf(before) : parent.children.length;
    parent.children.splice(at, 0, element);
  };
  return parent;
}
const child = (name, parent) => {
  const element = { name, remove: () => parent().children.splice(parent().children.indexOf(element), 1) };
  return element;
};

test("places the elements and does not move one that is at its place", () => {
  let parent;
  const [a, b, c, status] = ["a", "b", "c", "status"].map((name) => child(name, () => parent));
  parent = stubParent([a, b, status]);
  placeElements(parent, [a, b, c]);
  assert.deepEqual(parent.children, [a, b, c]);
  assert.equal(parent.moves, 1);
  placeElements(parent, [a, b, c]);
  assert.equal(parent.moves, 1);
  placeElements(parent, [b, c]);
  assert.deepEqual(parent.children, [b, c]);
  assert.equal(parent.moves, 1);
  placeElements(parent, []);
  assert.deepEqual(parent.children, []);
});

test("an answer that grows keeps the blocks that did not change", () => {
  const document = stubDocument();
  const item = stubParent();
  const state = { text: null, defs: 0, blocks: [] };
  renderAnswer(item, state, "First\n\n```\nline 1", document);
  const [first, code] = item.children;
  assert.deepEqual([first.tag, code.className], ["p", "code"]);
  renderAnswer(item, state, "First\n\n```\nline 1\nline 2\n```\n\nLast [x]", document);
  assert.equal(item.children[0], first);
  assert.notEqual(item.children[1], code);
  assert.equal(item.children.length, 3);
  const [, grown, last] = item.children;
  // The same text: nothing is made.
  const count = document.made.length;
  renderAnswer(item, state, state.text, document);
  assert.equal(document.made.length, count);
  // A link definition can change each block, so all blocks are made again.
  renderAnswer(item, state, `${state.text}\n\n[x]: https://a.example`, document);
  assert.notEqual(item.children[0], first);
  assert.notEqual(item.children[1], grown);
  assert.notEqual(item.children[2], last);
  assert.equal(textOf(item.children[2]), "Last x");
});
