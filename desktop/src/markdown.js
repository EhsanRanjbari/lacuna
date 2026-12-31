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

function link(href, children) {
  const address = linkAddress(href);
  // A link that cannot open shows as its text.
  return address ? [{ tag: "a", href: address, children }] : children;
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

// The answer as a list of plain nodes: a string, or { tag, children } with a tag from the
// fixed lists. If the parser fails, the answer shows as plain text.
function markdownTree(text) {
  try {
    return blockNodes(marked.lexer(String(text), { gfm: true }));
  } catch {
    return [{ tag: "p", plain: true, children: [String(text)] }];
  }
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
