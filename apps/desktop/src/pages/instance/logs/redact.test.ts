import { describe, expect, it } from "vitest";
import { redact } from "./redact";

describe("share-safe logs", () => {
  it("removes names, addresses and tokens", () => {
    const out = redact(
      [
        "Setting user: Alexandra",
        "C:\\Users\\Jane Doe\\AppData\\x",
        "/home/marta/.minecraft",
        "Connecting to play.example.org, 25565",
        "--accessToken abc123 --uuid 069a79f4",
        "from 81.2.69.142:5000 and 127.0.0.1",
        "2001:db8:85a3::8a2e:370:7334",
        "UUID of player Alexandra is 069a79f4-44e9-4726-a5be-fca90e38aaf5",
        "Alexandra joined, write to jane@example.org",
        "Bearer abcdefghijkl",
      ].join("\n"),
    );
    for (const s of ["Alexandra", "Jane Doe", "marta", "play.example.org", "abc123", "81.2.69.142", "2001:db8", "069a79f4", "jane@", "abcdefghijkl"]) expect(out).not.toContain(s);
    expect(out).toContain("127.0.0.1");
  });
  it("leaves versions, times and class names alone", () => {
    const line = "[21:14:03] [main/INFO]: Loading sodium 0.8.15+mc1.21.11 net.minecraft.class_310::<init> 1.2.3.4-beta";
    expect(redact(line)).toBe(line);
  });
});
