import { expect, it } from "vitest";
import { anonymous, reportUrl } from "./report";

it("leaves the name of the person out of reports", () => {
  expect(anonymous(String.raw`error: C:\Users\Alex\AppData\x.rs /home/alex/y /Users/alex/z`)).toBe(String.raw`error: C:\Users\…\AppData\x.rs /home/…/y /Users/…/z`);
});

it("points reports at the right place", () => {
  const m = { name: "Zoom", version: "1", details: "no", source: "https://github.com/a/b.git" };
  expect(reportUrl(m, "0342a42")).toMatch(/^https:\/\/github\.com\/a\/b\/issues\/new\?title=Zoom\+1/);
  expect(reportUrl({ ...m, source: "https://example.org/x" }, "1")).toBe("https://example.org/x");
  expect(reportUrl({ ...m, source: null }, "1")).toBeUndefined();
});
