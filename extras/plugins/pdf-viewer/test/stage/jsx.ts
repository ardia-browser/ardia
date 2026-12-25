const NAME = /[A-Za-z0-9_$.]/;
const BEFORE_WORDS = new Set(["return", "default", "case"]);

export function compileJsx(source: string): string {
  let at = 0;
  let out = "";

  const fail = (what: string): never => {
    throw new Error(`${what} on line ${source.slice(0, at).split("\n").length}`);
  };
  const space = () => {
    while (/\s/.test(source[at] ?? "")) at++;
  };
  const word = () => {
    const from = at;
    while (NAME.test(source[at] ?? "") || source[at] === "-") at++;
    return source.slice(from, at);
  };
  const startsValue = (code: string) => {
    const text = code.trimEnd();
    if (!text) return true;
    const last = text[text.length - 1];
    if (last === ">") return text.endsWith("=>");
    if ("(,=:[!&|?{};".includes(last)) return true;
    return BEFORE_WORDS.has(/[A-Za-z_$]+$/.exec(text)?.[0] ?? "");
  };
  const quoted = (mark: string) => {
    let text = mark;
    at++;
    while (source[at] !== mark) {
      if (at >= source.length) fail("Unclosed string");
      if (source[at] === "\\") text += source[at++];
      text += source[at++];
    }
    at++;
    return text + mark;
  };
  const template = () => {
    let text = "`";
    at++;
    while (source[at] !== "`") {
      if (at >= source.length) fail("Unclosed template");
      if (source[at] === "\\") {
        text += source[at++] + source[at++];
      } else if (source[at] === "$" && source[at + 1] === "{") {
        at += 2;
        text += `\${${code("}")}}`;
      } else text += source[at++];
    }
    at++;
    return `${text}\``;
  };
  const pattern = () => {
    let text = "/";
    let inside = false;
    at++;
    while (inside || source[at] !== "/") {
      if (source[at] === "\n") fail("Unclosed pattern");
      if (source[at] === "\\") text += source[at++];
      else if (source[at] === "[") inside = true;
      else if (source[at] === "]") inside = false;
      text += source[at++];
    }
    at++;
    return `${text}/`;
  };
  const code = (close: string): string => {
    let text = "";
    let depth = 0;
    while (at < source.length) {
      const char = source[at];
      if (!depth && char === close) {
        at++;
        return text;
      }
      if (char === '"' || char === "'") text += quoted(char);
      else if (char === "`") text += template();
      else if (char === "/" && startsValue(text)) text += pattern();
      else if (char === "<" && /[A-Za-z>]/.test(source[at + 1] ?? "") && startsValue(text)) text += element();
      else {
        if ("({[".includes(char)) depth++;
        if (")}]".includes(char)) depth--;
        text += char;
        at++;
      }
    }
    if (close) fail(`Missing ${close}`);
    return text;
  };
  const words = (raw: string) => {
    const lines = raw.split("\n");
    return lines
      .map((line, index) => (index ? line.trimStart() : line))
      .map((line, index) => (index < lines.length - 1 ? line.trimEnd() : line))
      .filter(Boolean)
      .join(" ");
  };
  const element = (): string => {
    at++;
    const name = word();
    const props: string[] = [];
    let key = "undefined";
    for (space(); source[at] !== ">" && source[at] !== "/"; space()) {
      if (source[at] === "{") {
        at++;
        props.push(code("}"));
        continue;
      }
      const prop = word();
      if (!prop) fail(`Unexpected ${source[at]}`);
      let value = "true";
      if (source[at] === "=") {
        at++;
        if (source[at] === "{") {
          at++;
          value = `(${code("}")})`;
        } else value = quoted(source[at]);
      }
      if (prop === "key") key = value;
      else props.push(`${JSON.stringify(prop)}: ${value}`);
    }
    const type = !name ? "Fragment" : /^[a-z]/.test(name) ? JSON.stringify(name) : name;
    const children: string[] = [];
    if (source[at] === "/") at += 2;
    else {
      at++;
      for (;;) {
        if (at >= source.length) fail(`Unclosed <${name}>`);
        if (source.startsWith("</", at)) {
          at += 2;
          const closing = word();
          if (closing !== name) fail(`<${name}> closed by </${closing}>`);
          at++;
          break;
        }
        if (source[at] === "<") children.push(element());
        else if (source[at] === "{") {
          at++;
          children.push(`(${code("}")})`);
        } else {
          const from = at;
          while (at < source.length && source[at] !== "<" && source[at] !== "{") at++;
          const text = words(source.slice(from, at));
          if (text) children.push(JSON.stringify(text));
        }
      }
    }
    if (children.length) props.push(`"children": ${children.length === 1 ? children[0] : `[${children.join(", ")}]`}`);
    return `jsx(${type}, { ${props.join(", ")} }, ${key})`;
  };
  out = code("");
  return `import { jsx, Fragment } from "ardia/ui/jsx-runtime";\n${out}`;
}
