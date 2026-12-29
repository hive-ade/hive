// Which component wrote the element at the end of `ask.path`, and its file, as the framework's
// development build says (38.14): run in the page's own world, the only one that sees these
// fields. All of it is the page's word, so it is a hint: it can only name something wrong, and
// the service keeps a file only when the worktree has it.
//
// Private fields, which any release may change: whatever is missing gives nothing. A property is
// read from its descriptor, so no getter of the page runs, and Hive asks without a user gesture,
// so what else of the page's might run (a proxy, a replaced built-in) cannot use one. What it
// answers is measured with the language's own operators, which no page can replace, before
// WebKit copies it: a page's own `JSON.stringify` may give gigabytes, or throw them.
(ask) => {
  const own = (of, name) => {
    if (of === null || (typeof of !== "object" && typeof of !== "function")) return undefined;
    return Object.getOwnPropertyDescriptor(of, name)?.value;
  };
  const text = (value, most) =>
    typeof value === "string" && value !== "" && value.length <= most ? value : null;
  const line = (value) => (Number.isSafeInteger(value) && value > 0 ? value : null);
  const hint = (component, file, at, used) => {
    const out = JSON.stringify({
      component: text(component, 80),
      file: text(file, 4096),
      line: text(file, 4096) && line(at),
      used,
    });
    return typeof out === "string" && out.length <= 16384 ? out : "";
  };
  const nameOf = (type) => own(type, "displayName") ?? own(type, "name");

  // The file a stack's first frame of the page's own code was served from: the module's path,
  // never its line, which is the served module's and not the file's.
  const served = (stack) => {
    if (typeof stack !== "string") return null;
    for (const at of stack.slice(0, 20000).split("\n")) {
      const url = /https?:\/\/[^\s()]+/.exec(at)?.[0];
      if (!url?.startsWith(`${location.origin}/`)) continue;
      const path = url.slice(location.origin.length).replace(/(:\d+){1,2}$/, "").split(/[?#]/)[0];
      if (path.includes("/node_modules/") || path.startsWith("/@react-refresh")) continue;
      return decodeURIComponent(path.replace(/^\/@fs\//, "/"));
    }
    return null;
  };

  try {
    let at = document.documentElement;
    for (const place of ask.path) at = at?.children[place];
    if (!at) return hint(null, null, null, false);

    // Svelte 5 says where each element is written.
    const loc = own(own(at, "__svelte_meta"), "loc");
    if (loc) return hint(null, own(loc, "file"), own(loc, "line"), false);

    // Vue 3 says which file its component is.
    const vue = own(own(at, "__vueParentComponent"), "type");
    if (vue) return hint(own(vue, "name") ?? own(vue, "__name"), own(vue, "__file"), null, false);

    // React: the component that made the element, its file by the element's own stack; else
    // where that component is used, by the component's.
    const key = Object.getOwnPropertyNames(at).find((name) => name.startsWith("__reactFiber$"));
    const fiber = key && own(at, key);
    if (!fiber) return hint(null, null, null, false);
    const owner = own(fiber, "_debugOwner");
    // Itself, or what `memo` and `forwardRef` wrap; a server component has only its name.
    const type = own(owner, "type");
    const component =
      nameOf(type) ?? nameOf(own(type, "type")) ?? nameOf(own(type, "render")) ?? own(owner, "name");
    // React 18 kept the source itself.
    const source = own(fiber, "_debugSource");
    if (source) return hint(component, own(source, "fileName"), own(source, "lineNumber"), false);
    const written = served(own(own(fiber, "_debugStack"), "stack"));
    if (written) return hint(component, written, null, false);
    return hint(component, served(own(own(owner, "_debugStack"), "stack")), null, true);
  } catch {
    return "";
  }
}
