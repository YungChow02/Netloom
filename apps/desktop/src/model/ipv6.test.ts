import { describe, expect, it } from "vitest";
import { parseIpv6, parseIpv6Cidr } from "./ipv6.ts";

describe("parseIpv6", () => {
  it("expande :: y acepta mayúsculas", () => {
    expect(parseIpv6("2001:DB8::1")).toEqual([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1]);
    expect(parseIpv6("::")).toEqual([0, 0, 0, 0, 0, 0, 0, 0]);
    expect(parseIpv6("fe80::")).toEqual([0xfe80, 0, 0, 0, 0, 0, 0, 0]);
    expect(parseIpv6("1:2:3:4:5:6:7:8")).toEqual([1, 2, 3, 4, 5, 6, 7, 8]);
  });

  it("rechaza lo que no es IPv6", () => {
    for (const s of [
      "",
      "1:2:3",
      "1::2::3",
      "1:::2",
      "12345::",
      "g::1",
      "1:2:3:4:5:6:7:8:9",
      "1:2:3:4:5:6:7::8",
    ]) {
      expect(parseIpv6(s), s).toBeNull();
    }
  });
});

describe("parseIpv6Cidr", () => {
  it("separa dirección y prefijo", () => {
    expect(parseIpv6Cidr(" 2001:db8:1::1/64 ")).toEqual({
      ok: true,
      address: "2001:db8:1::1",
      len: 64,
    });
  });

  it("explica el motivo del rechazo", () => {
    expect(parseIpv6Cidr("2001:db8::1")).toEqual({ ok: false, error: "bad-prefix" });
    expect(parseIpv6Cidr("2001:db8::1/129")).toEqual({ ok: false, error: "bad-prefix" });
    expect(parseIpv6Cidr("2001:db8::1/64/1")).toEqual({ ok: false, error: "bad-prefix" });
    expect(parseIpv6Cidr("2001:zz8::1/64")).toEqual({ ok: false, error: "bad-ipv6" });
    expect(parseIpv6Cidr("fe80::1/64")).toEqual({ ok: false, error: "link-local" });
    expect(parseIpv6Cidr("ff02::1/64")).toEqual({ ok: false, error: "multicast" });
  });
});
