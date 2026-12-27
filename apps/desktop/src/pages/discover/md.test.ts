import { describe, expect, it } from "vitest";
import { markdown } from "./md";

const flat = (s: string) => markdown(s).replace(/\n/g, "");

describe("markdown", () => {
  it("reads blocks", () => {
    expect(flat("# Hi\n\nOne\ntwo  \nthree")).toBe("<h1>Hi</h1><p>Onetwo<br>three</p>");
    expect(flat("Title\n=====\n\n---\n\n> quoted\n> text")).toBe("<h1>Title</h1><hr><blockquote><p>quotedtext</p></blockquote>");
    expect(flat("```java\nif (a < b) {}\n```")).toBe("<pre><code>if (a &lt; b) {}</code></pre>");
    expect(flat("a | b\n--|:-:\n1 | 2")).toBe('<table><thead><tr><th>a</th><th align="center">b</th></tr></thead><tbody><tr><td>1</td><td align="center">2</td></tr></tbody></table>');
  });

  it("reads lists", () => {
    expect(flat("- a\n- b\n  - c\n- d")).toBe("<ul><li>a</li><li>b<ul><li>c</li></ul></li><li>d</li></ul>");
    expect(flat("3. x\n4. y")).toBe('<ol start="3"><li>x</li><li>y</li></ol>');
    expect(flat("- [x] done\n- [ ] not")).toBe("<ul><li>☑ done</li><li>☐ not</li></ul>");
    expect(flat("* one\n* two\n\nAfter")).toBe("<ul><li>one</li><li>two</li></ul><p>After</p>");
  });

  it("reads text", () => {
    expect(flat("**a** *b* `c*d*` ~~e~~ snake_case_name")).toBe("<p><strong>a</strong> <em>b</em> <code>c*d*</code> <del>e</del> snake_case_name</p>");
    expect(flat("[Wiki](https://a.b/c_(d)) and https://x.y/z_1.")).toBe('<p><a href="https://a.b/c_(d)">Wiki</a> and <a href="https://x.y/z_1">https://x.y/z_1</a>.</p>');
    expect(flat("[![alt](https://i/a.png)](https://l)")).toBe('<p><a href="https://l"><img src="https://i/a.png" alt="alt"></a></p>');
    expect(flat("[home][h]\n\n[h]: https://h.com")).toBe('<p><a href="https://h.com">home</a></p>');
    expect(flat("1 < 2 & \\*no\\*")).toBe("<p>1 &lt; 2 & *no*</p>");
  });

  it("lets HTML through for the sanitiser", () => {
    expect(flat("<center>\n\n## Big\n\n</center>")).toBe("<center><h2>Big</h2></center>");
    expect(flat('<p align="center"><img src="https://i/a_b_c.png"></p>')).toBe('<p align="center"><img src="https://i/a_b_c.png"></p>');
  });

  it("survives long and odd input", () => {
    const t = Date.now();
    markdown(`${"*a ".repeat(4000)}\n${"[".repeat(3000)}\n${"> ".repeat(200)}x\n${"`".repeat(3001)}`);
    expect(Date.now() - t).toBeLessThan(1500);
  });
});
