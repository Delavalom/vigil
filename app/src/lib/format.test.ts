import { describe, expect, it } from "vitest";
import { ago, bytes, cpuTime, hoursMinutes, uptime } from "./format";

describe("bytes", () => {
  it("matches Activity Monitor style", () => {
    expect(bytes(512)).toBe("512 bytes");
    expect(bytes(12 * 1024)).toBe("12.0 KB");
    expect(bytes(456.7 * 1024 * 1024)).toBe("456.7 MB");
    expect(bytes(1.234 * 1024 ** 3)).toBe("1.23 GB");
    expect(bytes(null)).toBe("–");
  });
});

describe("cpuTime", () => {
  it("formats seconds, minutes and hours", () => {
    expect(cpuTime(4.213)).toBe("4.21");
    expect(cpuTime(62.33)).toBe("1:02.33");
    expect(cpuTime(3 * 3600 + 4 * 60 + 5.67)).toBe("3:04:05.67");
  });
});

describe("time words", () => {
  it("says how long ago", () => {
    expect(ago(1000, 1030)).toBe("just now");
    expect(ago(1000, 1000 + 300)).toBe("5 min ago");
    expect(ago(1000, 1000 + 7200)).toBe("2 hr ago");
  });
  it("formats battery and uptime", () => {
    expect(hoursMinutes(205)).toBe("3:25");
    expect(hoursMinutes(null)).toBe("Calculating…");
    expect(uptime(2 * 86400 + 3 * 3600 + 4 * 60)).toBe("2 days, 3:04");
    expect(uptime(3600)).toBe("1:00");
  });
});
