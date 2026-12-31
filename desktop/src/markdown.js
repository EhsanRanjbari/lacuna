// Shows the Markdown of an agent answer. The text of an answer is not safe, so it never
// becomes HTML: the parser gives tokens, and this file makes each element itself.

const LINK_LIMIT = 2000;
const ENTITIES = { "&amp;": "&", "&lt;": "<", "&gt;": ">", "&quot;": '"', "&#39;": "'" };
// The only elements that an answer can make.
const MARKDOWN_TAGS = new Set(
  "p h1 h2 h3 h4 h5 h6 strong em del code pre ul ol li blockquote hr br a".split(" ")
);
const TABLE_TAGS = new Set("table thead tbody tr th td".split(" "));

// The address of a link, or "" if a click must not open it. Only web addresses open.
function linkAddress(href) {
  const address = String(href || "").trim();
  return address.length <= LINK_LIMIT && /^https?:\/\/[^\s"<>]+$/i.test(address) ? address : "";
}

function decodeEntities(text) {
  return String(text ?? "").replace(/&(?:amp|lt|gt|quot|#39);/g, (entity) => ENTITIES[entity]);
}

function checkbox(token) {
  return token.checked ? "☑ " : "☐ ";
}

// All text of a list of nodes.
function nodesText(nodes) {
  return nodes
    .map((node) => (typeof node === "string" ? node : nodesText(node.children || [])))
    .join("");
}

function link(href, children) {
  const address = linkAddress(decodeEntities(href));
  // A link that cannot open shows as its text.
  if (!address) return children;
  // A text that is an address must be the address that opens: an answer must not show one
  // address and open a different one.
  const shown = nodesText(children).trim();
  const named = linkAddress(shown) || /^www\./i.test(shown);
  return [{ tag: "a", href: address, children: named && shown !== address ? [address] : children }];
}

// The parts of a line: text, bold, code, links.
function inlineNodes(tokens) {
  return (tokens || []).flatMap((token) => {
    switch (token.type) {
      case "text":
        return token.tokens ? inlineNodes(token.tokens) : [decodeEntities(token.text)];
      case "escape":
        return [String(token.text ?? "")];
      case "strong":
      case "em":
      case "del":
        return [{ tag: token.type, children: inlineNodes(token.tokens) }];
      case "codespan":
        return [{ tag: "code", children: [String(token.text ?? "")] }];
      case "br":
        return [{ tag: "br" }];
      case "link":
        return link(token.href, inlineNodes(token.tokens));
      case "image":
        // No picture is loaded. Its text shows as a link to it.
        return link(token.href, [decodeEntities(token.text) || String(token.href ?? "")]);
      case "checkbox":
        return [checkbox(token)];
      default:
        // HTML and each token that is not in this list show as the text that the agent wrote.
        return [String(token.raw ?? token.text ?? "")];
    }
  });
}

function cells(tag, row, align) {
  const children = row.map((cell, column) => ({
    tag,
    align: align[column] || "",
    children: inlineNodes(cell.tokens),
  }));
  return { tag: "tr", children };
}

// The blocks of a text: paragraphs, lists, code, tables.
function blockNodes(tokens) {
  return (tokens || []).flatMap((token) => {
    switch (token.type) {
      case "space":
      case "def":
        return [];
      case "heading": {
        const depth = Math.min(Math.max(Number(token.depth) || 1, 1), 6);
        return [{ tag: `h${depth}`, children: inlineNodes(token.tokens) }];
      }
      case "paragraph":
        return [{ tag: "p", children: inlineNodes(token.tokens) }];
      case "text":
        // The text of a list item that has no empty lines.
        return token.tokens ? inlineNodes(token.tokens) : [decodeEntities(token.text)];
      case "code":
        return [{ tag: "pre", text: String(token.text ?? "") }];
      case "blockquote":
        return [{ tag: "blockquote", children: blockNodes(token.tokens) }];
      case "list": {
        const items = (token.items || []).map((item) => ({
          tag: "li",
          task: Boolean(item.task),
          children: blockNodes(item.tokens),
        }));
        const start = Number.isInteger(token.start) && token.start !== 1 ? token.start : null;
        return [{ tag: token.ordered ? "ol" : "ul", start, children: items }];
      }
      case "checkbox":
        return [checkbox(token)];
      case "table": {
        const align = token.align || [];
        const head = { tag: "thead", children: [cells("th", token.header || [], align)] };
        const rows = (token.rows || []).map((row) => cells("td", row, align));
        return [{ tag: "table", children: [head, { tag: "tbody", children: rows }] }];
      }
      case "hr":
        return [{ tag: "hr" }];
      default: {
        // HTML and each token that is not in this list show as the text that the agent wrote.
        const raw = String(token.raw ?? token.text ?? "").trim();
        return raw ? [{ tag: "p", children: [raw] }] : [];
      }
    }
  });
}

// The answer as its blocks: { raw, node } for each one, where `raw` is the text of the block
// and `node` is a plain node { tag, children } with a tag from the fixed lists. `defs` is the
// number of link definitions: a new one can change each block. A line break in the answer
// stays a line break. If the parser fails, the answer shows as plain text.
function markdownParts(text) {
  try {
    const tokens = marked.lexer(String(text), { gfm: true, breaks: true });
    const parts = [];
    for (const token of tokens) {
      const nodes = blockNodes([token]);
      if (nodes.length === 0) continue;
      const block = nodes.length === 1 && typeof nodes[0] !== "string";
      parts.push({ raw: String(token.raw ?? ""), node: block ? nodes[0] : { tag: "p", children: nodes } });
    }
    return { defs: tokens.filter((token) => token.type === "def").length, parts };
  } catch {
    const plain = String(text);
    return { defs: 0, parts: [{ raw: plain, node: { tag: "p", plain: true, children: [plain] } }] };
  }
}

function markdownTree(text) {
  return markdownParts(text).parts.map((part) => part.node);
}

// Keeps the elements that did not change. `old` is the list of the last time and `wanted`
// is the new list, each with { id, key }. An entry with the same id and the same key keeps
// its element; `make(index)` gives the element of each other entry.
function keepElements(old, wanted, make) {
  const before = new Map();
  for (const entry of old) {
    if (!before.has(entry.id)) before.set(entry.id, entry);
  }
  return wanted.map(({ id, key }, index) => {
    const entry = before.get(id);
    // An id is used one time only.
    before.delete(id);
    if (entry && entry.key === key) return entry;
    return { id, key, element: make(index) };
  });
}

// Puts the elements into the parent in their order. An element that is at its place is not
// moved: a move would drop its text selection and the scroll of its boxes.
function placeElements(parent, elements) {
  const keep = new Set(elements);
  for (const child of [...parent.children]) {
    if (!keep.has(child)) child.remove();
  }
  elements.forEach((element, index) => {
    const at = parent.children[index];
    if (at !== element) parent.insertBefore(element, at || null);
  });
}

function markdownElement(node, document) {
  if (typeof node === "string") return document.createTextNode(node);
  if (node.tag === "pre") {
    // A code block has a button that copies it, and a scroll of its own.
    const box = document.createElement("div");
    box.className = "code";
    const copy = document.createElement("button");
    copy.type = "button";
    copy.className = "copy";
    copy.textContent = "Copy";
    const pre = document.createElement("pre");
    const code = document.createElement("code");
    code.textContent = node.text;
    pre.append(code);
    box.append(copy, pre);
    return box;
  }
  const known = MARKDOWN_TAGS.has(node.tag) || TABLE_TAGS.has(node.tag);
  const element = document.createElement(known ? node.tag : "span");
  if (node.tag === "a") {
    // The link has no "href": the page must never go to an address. A click asks the
    // backend to open the browser.
    element.setAttribute("role", "link");
    element.setAttribute("tabindex", "0");
    element.setAttribute("data-href", node.href);
    element.title = node.href;
  }
  if (node.plain) element.className = "plain";
  if (node.task) element.className = "task";
  if (node.align === "center" || node.align === "right") element.className = node.align;
  if (node.start !== null && node.start !== undefined) {
    element.setAttribute("start", String(node.start));
  }
  for (const child of node.children || []) element.append(markdownElement(child, document));
  if (node.tag === "table") {
    // A wide table has a scroll of its own.
    const box = document.createElement("div");
    box.className = "table";
    box.append(element);
    return box;
  }
  return element;
}

// The elements of an answer, to put into the message.
function markdownElements(text, document) {
  return markdownTree(text).map((node) => markdownElement(node, document));
}

// Shows an answer in its message. `state` is { text, defs, blocks } of the last time. While
// the answer grows, only the blocks that changed are made again.
function renderAnswer(item, state, text, document) {
  if (state.text === text) return;
  const { defs, parts } = markdownParts(text);
  const old = state.defs === defs ? state.blocks : [];
  const wanted = parts.map((part, index) => ({ id: index, key: part.raw }));
  state.blocks = keepElements(old, wanted, (index) => markdownElement(parts[index].node, document));
  state.text = text;
  state.defs = defs;
  placeElements(
    item,
    state.blocks.map((block) => block.element)
  );
}
