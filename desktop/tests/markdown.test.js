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
  `${read("markdown.js")}; this.api = { markdownTree, markdownElements, linkAddress };`,
  sandbox
);
const { markdownTree, markdownElements, linkAddress } = sandbox.api;

// The tree as plain data of this context, so that deepEqual can compare it.
const tree = (text) => JSON.parse(JSON.stringify(markdownTree(text)));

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
