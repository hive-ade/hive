// The element of the previewed page the user points at (38.14): run in the preview's frame, in
// Hive's own content world, which shares the page's document but none of its objects. `ask` is
// `{x, y}`, a point of the frame, or `{path, step}`, the element at the end of `path` (each its
// place among its parent's children, from the root) or its parent, child or sibling.
//
// The document is still the page's, so an element's own properties cannot be read plainly: a form
// with a field named `tagName` hides its own. Every read goes through the prototypes' getters. It
// changes nothing, reads no form field's value and keeps nothing behind.
(ask) => {
  const get = (type, name) => Object.getOwnPropertyDescriptor(type.prototype, name).get;
  const read = (type, name) => {
    const getter = get(type, name);
    return (at) => getter.call(at);
  };
  const parentOf = read(Node, "parentElement");
  const childrenOf = read(Element, "children");
  const nameOf = read(Element, "localName");
  const kindOf = read(Node, "nodeType");
  const previousOf = read(Element, "previousElementSibling");
  const nextOf = read(Element, "nextElementSibling");
  const attribute = (at, name) => Element.prototype.getAttribute.call(at, name);
  const item = (list, at) => HTMLCollection.prototype.item.call(list, at);
  const count = read(HTMLCollection, "length");

  const root = get(Document, "documentElement").call(document);
  const first = read(Element, "firstElementChild");
  // The root's first child is its head, where nothing shows.
  const childOf = (at) => (at === root && get(Document, "body").call(document)) || first(at);
  const found = () => {
    if (!ask.path) return Document.prototype.elementFromPoint.call(document, ask.x, ask.y);
    let at = root;
    for (const place of ask.path) at = at && item(childrenOf(at), place);
    if (!at) return null;
    const to = {
      parent: parentOf,
      child: childOf,
      next: nextOf,
      previous: previousOf,
    }[ask.step];
    return (to && to(at)) || at;
  };
  const element = found();
  const answer = { origin: location.origin, page: location.pathname.slice(0, 1024), element: null };
  // An answer about nothing: outside the page, or a page with no element yet.
  if (!element) return JSON.stringify(answer);

  // From the root down to the element, at most 512 deep: a deeper one is not found.
  const line = [];
  for (let at = element; at && line.length <= 512; at = parentOf(at)) line.unshift(at);
  if (line[0] !== root || line.length > 512) return JSON.stringify(answer);
  const path = [];
  for (const at of line.slice(1)) {
    let place = 0;
    for (let before = previousOf(at); before; before = previousOf(before)) place++;
    path.push(place);
  }

  // The selector climbs to the nearest id: at most three classes a step, and each step's place
  // among its kind when the plain one matches more than this element.
  const short = (name) => name && name.length <= 64;
  const plain = (at) => {
    const classes = new Set((attribute(at, "class") ?? "").split(/\s+/).filter(short));
    const few = [...classes].slice(0, 3).map((name) => `.${CSS.escape(name)}`);
    return CSS.escape(nameOf(at)) + few.join("");
  };
  const placed = (at) => {
    let place = 1;
    for (let before = previousOf(at); before; before = previousOf(before)) {
      if (nameOf(before) === nameOf(at)) place++;
    }
    return `${CSS.escape(nameOf(at))}:nth-of-type(${place})`;
  };
  const selector = (step) => {
    const steps = [];
    for (let at = element; at; at = parentOf(at)) {
      const id = attribute(at, "id");
      if (short(id)) {
        steps.unshift(`${CSS.escape(nameOf(at))}#${CSS.escape(id)}`);
        break;
      }
      steps.unshift(step(at));
    }
    // Too long to paste: its end still finds the element, among others.
    while (steps.length > 1 && steps.join(" > ").length > 512) steps.shift();
    return steps.join(" > ").slice(0, 512);
  };
  const matches = (text) => {
    try {
      return get(NodeList, "length").call(Document.prototype.querySelectorAll.call(document, text));
    } catch {
      return 0;
    }
  };
  let best = selector(plain);
  let many = matches(best);
  if (many !== 1) {
    const exact = selector(placed);
    const fewer = matches(exact);
    if (fewer > 0 && (many === 0 || fewer < many)) [best, many] = [exact, fewer];
  }

  // The text it shows: no script, no style, and nothing of a field, whose text is the user's.
  const unread = ["script", "style", "noscript", "template", "textarea"];
  const kept = (node) =>
    kindOf(node) === 1 && unread.includes(nameOf(node))
      ? NodeFilter.FILTER_REJECT
      : NodeFilter.FILTER_ACCEPT;
  let text = "";
  if (!unread.includes(nameOf(element))) {
    const nodes = NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT;
    const walker = Document.prototype.createTreeWalker.call(document, element, nodes, kept);
    for (let seen = 0; seen < 2000 && text.length <= 200; seen++) {
      const node = walker.nextNode();
      if (!node) break;
      // Elements apart are words apart.
      if (kindOf(node) !== 3) text += " ";
      else text += get(CharacterData, "data").call(node).slice(0, 1000);
      text = text.replace(/\s+/g, " ").replace(/^ /, "");
    }
  }

  const box = Element.prototype.getBoundingClientRect.call(element);
  answer.element = {
    path,
    tag: nameOf(element).slice(0, 80),
    selector: best,
    matches: many,
    text: Array.from(text.trimEnd()).slice(0, 200).join(""),
    box: [box.x, box.y, box.width, box.height],
  };
  return JSON.stringify(answer);
}
