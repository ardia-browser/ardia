import { describe, expect, test } from "bun:test";
import { rawText } from "../../src/browse/read/fastpath.ts";
import { extractHtml, postProcess } from "../../src/browse/read/readurl.ts";
import { contentOf } from "../../src/browse/read/tabfetch.ts";

const BLOCKS = [
  "address", "article", "aside", "blockquote", "caption", "center", "dd", "details", "dialog", "dir", "div", "dl", "dt", "fieldset", "figcaption", "figure",
  "footer", "form", "header", "hgroup", "legend", "listing", "main", "menu", "nav", "ol", "optgroup", "option", "p", "search", "section", "summary", "ul", "xmp",
];
const INLINE = ["a", "b", "button", "code", "em", "label", "output", "span", "strong"];
const NESTED = [["details", "summary"], ["fieldset", "legend"], ["figure", "figcaption"], ["select", "option"]] as const;

const readable = (html: string) => extractHtml(html, true, true).content;

describe("text read from HTML without a browser", () => {
  test.each(BLOCKS)("<%s> starts and ends a line", (tag) => {
    const html = `before<${tag}>inside</${tag}>after`;
    expect(readable(html)).toBe("before\ninside\nafter");
    expect(rawText(html)).toBe("before\ninside\nafter");
  });

  test.each(INLINE)("<%s> stays in its line", (tag) => {
    const html = `before<${tag}>inside</${tag}>after`;
    expect(readable(html)).toBe("beforeinsideafter");
    expect(rawText(html)).toBe("beforeinsideafter");
  });

  test.each(NESTED)("<%s> keeps its <%s> apart from what follows", (outer, inner) => {
    const html = `<${outer}><${inner}>head</${inner}><${inner}>body</${inner}></${outer}>after`;
    expect(readable(html)).toBe("head\nbody\nafter");
    expect(rawText(html)).toBe("head\nbody\nafter");
  });

  test("details and figure text stays apart, in one page and in several", () => {
    const html = "<details><summary>Show the install steps</summary>Run the installer.</details><figure><figcaption>Figure 1</figcaption></figure>";
    expect(readable(html)).toBe("Show the install steps\nRun the installer.\nFigure 1");
    expect(contentOf(html, "text/html").content).toBe("Show the install steps\nRun the installer.\nFigure 1");
  });

  test("a block in a table cell or a link becomes a space", () => {
    expect(readable("<table><tr><td>a<figure>b<figcaption>c</figcaption></figure></td><td>d</td></tr></table>")).toBe("a b c | d");
    expect(readable('<a href="https://a.test/"><figure>Chart<figcaption>Sales</figcaption></figure></a>')).toBe("[Chart Sales](https://a.test/)");
  });

  test.each(["aside", "center", "figcaption", "summary"])("a heading keeps its level around <%s>", (tag) => {
    const html = `<h2><${tag}>Title</${tag}></h2><p>Body</p>`;
    expect(readable(html)).toBe("## Title\n\nBody");
    expect(postProcess(readable(html), { outline: true })).toBe("  Title");
    expect(postProcess(readable(html), { filter: "title" })).toBe("## Title\n\nBody");
    expect(readable(`<h2>One<${tag}>two</${tag}>three</h2>`)).toBe("## One two three");
    expect(readable(`<h2><a href="https://a.test/">One<${tag}>two</${tag}></a></h2>`)).toBe("## [One two](https://a.test/)");
    expect(readable(`<${tag}><h2>Title</h2>Body</${tag}>`)).toBe("## Title\n\nBody");
  });

  test.each(["div", "figure", "p"])("a <%s> in hidden content never splits the text around it", (tag) => {
    for (const hidden of ["noscript", "svg", "template"]) {
      const html = `<p>up<${hidden}><${tag}>x</${tag}></${hidden}>date</p>`;
      expect(readable(html)).toBe("update");
      expect(rawText(html)).toBe("update");
    }
  });

  test("a nav or footer left out of the page stays out", () => {
    expect(extractHtml("before<nav>menu</nav><footer>legal</footer>after", true).content).toBe("beforeafter");
  });
});

describe("a list item that starts with a block", () => {
  test.each(["address", "aside", "details", "div", "figure", "p"])("<li><%s> keeps its marker", (tag) => {
    expect(readable(`<ul><li><${tag}>One</${tag}></li><li><${tag}>Two</${tag}>more</li></ul>`)).toBe("- One\n- Two\nmore");
  });

  test("the marker goes to the first text, however deep it is", () => {
    expect(readable("<ul><li><figure><figcaption>Chart</figcaption></figure></li></ul>")).toBe("- Chart");
    expect(readable("<ul><li>\n <details>\n <summary>More</summary>Text</details></li></ul>")).toBe("- More\nText");
    expect(readable('<ul><li><div><a href="https://a.test/"><p>Docs</p></a></div></li></ul>')).toBe("- [Docs](https://a.test/)");
  });

  test("an empty item never lends its marker to what follows", () => {
    expect(readable("<ul><li></li><li>x</li></ul>")).toBe("-\n- x");
    for (const list of ["dir", "menu", "ol", "ul"]) expect(readable(`<${list}><li><p></p></${list}><p>after</p>`)).toBe("-\nafter");
    expect(readable("<ul><li><ul><li>x</li></ul></li></ul>")).toBe("-\n- x");
    expect(readable("<p>before</p><li><div></div>")).toBe("before\n-");
  });

  test("headings, code and table rows still start their own line", () => {
    expect(readable("<ul><li><h3>T</h3>b</li></ul>")).toBe("-\n\n### T\n\nb");
    expect(readable("<ul><li><pre>x</pre></li></ul>")).toBe("-\n```\nx\n```");
    expect(readable("<ul><li><table><tr><td>a</td><td>b</td></tr></table></li></ul>")).toBe("-\na | b");
  });
});
