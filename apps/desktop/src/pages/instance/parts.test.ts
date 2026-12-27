import { expect, test, vi } from "vitest";
vi.mock("../../ui/kit", () => ({ Icon: () => null }));
import { newer, range, shortVersion } from "./parts";

const words = { newer: (v: string) => `${v} or newer`, older: (v: string) => `${v} or older`, before: (v: string) => `before ${v}`, until: (a: string, b: string) => `${a} until ${b}`, between: (a: string, b: string) => `${a} to ${b}` };

test("version limits read as words", () => {
  expect(range([">=0.12"], words)).toBe("0.12 or newer");
  expect(range(["[21.1.219,)"], words)).toBe("21.1.219 or newer");
  expect(range(["(,2.0]"], words)).toBe("2.0 or older");
  expect(range(["[1.21, 1.21.1)"], words)).toBe("1.21 until 1.21.1");
  expect(range(["[1.0,2.0]"], words)).toBe("1.0 to 2.0");
  expect(range(["<2.0"], words)).toBe("before 2.0");
  expect(range(["[1.20.1]"], words)).toBe("1.20.1");
  expect(range(["~1.20.1"], words)).toBe("1.20.1");
});
test("versions lose the parts that repeat the game", () => {
  expect(shortVersion("3.0.8+mc1.21.11", "1.21.11")).toBe("3.0.8");
  expect(shortVersion("1.21.11", "1.21.11")).toBe("1.21.11");
  expect(newer("21.1.262", "21.1.66")).toBeGreaterThan(0);
});
