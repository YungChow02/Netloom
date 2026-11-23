import { describe, expect, it } from "vitest";
import {
  formatIpv4,
  lenToMask,
  maskToLen,
  networkOf,
  parseIpv4,
  sameSubnet,
  validateHostAddress,
} from "./ipv4.ts";

describe("ipv4", () => {
  it("parsea y formatea", () => {
    expect(parseIpv4("192.168.1.10")).toBe(0xc0a8010a);
    expect(formatIpv4(0xc0a8010a)).toBe("192.168.1.10");
    for (const bad of ["1.2.3", "1.2.3.4.5", "256.0.0.1", "01.2.3.4", "a.b.c.d", ""]) {
      expect(parseIpv4(bad), bad).toBeNull();
    }
  });

  it("máscaras", () => {
    expect(maskToLen("255.255.255.0")).toBe(24);
    expect(maskToLen("0.0.0.0")).toBe(0);
    expect(maskToLen("255.255.255.255")).toBe(32);
    expect(maskToLen("255.0.255.0")).toBeNull();
    expect(formatIpv4(lenToMask(20))).toBe("255.255.240.0");
    expect(lenToMask(0)).toBe(0);
  });

  it("redes", () => {
    const a = parseIpv4("10.1.2.3") ?? 0;
    const b = parseIpv4("10.1.9.9") ?? 0;
    expect(formatIpv4(networkOf(a, 16))).toBe("10.1.0.0");
    expect(sameSubnet(a, b, 16)).toBe(true);
    expect(sameSubnet(a, b, 24)).toBe(false);
  });

  it("valida direcciones de host", () => {
    expect(validateHostAddress("10.0.0.1", "255.255.255.0")).toMatchObject({ ok: true, len: 24 });
    expect(validateHostAddress("10.0.0.0", "255.255.255.0")).toEqual({
      ok: false,
      error: "not-host",
    });
    expect(validateHostAddress("10.0.0.255", "255.255.255.0")).toEqual({
      ok: false,
      error: "not-host",
    });
    expect(validateHostAddress("10.0.0.0", "255.255.255.254")).toMatchObject({ ok: true });
    expect(validateHostAddress("10.0.0.1", "255.255.255.255")).toEqual({
      ok: false,
      error: "not-host",
    });
    expect(validateHostAddress("10.0.0", "255.0.0.0")).toEqual({ ok: false, error: "bad-ip" });
    expect(validateHostAddress("10.0.0.1", "255.0.255.0")).toEqual({
      ok: false,
      error: "bad-mask",
    });
  });
});
