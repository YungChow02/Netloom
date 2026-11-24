import { describe, expect, it } from "vitest";
import { aclAddressText, aclKindOf, entryText, parseAclAddress, validAclName } from "./phase3.tsx";

describe("ayudantes de ACL del inspector", () => {
  it.each([
    ["1", "standard"],
    ["99", "standard"],
    ["100", "extended"],
    ["199", "extended"],
    ["200", null],
    ["WEB", null],
  ] as const)("el número %s es de tipo %s", (name, kind) => {
    expect(aclKindOf(name)).toBe(kind);
  });

  it("acepta números y nombres, no basura", () => {
    expect(validAclName("10")).toBe(true);
    expect(validAclName("BLOQUEO-WEB")).toBe(true);
    expect(validAclName("1nombre")).toBe(false);
    expect(validAclName("")).toBe(false);
  });

  it("interpreta any, host y red con comodín", () => {
    expect(parseAclAddress("", "")).toEqual({ address: "0.0.0.0", wildcard: "255.255.255.255" });
    expect(parseAclAddress("any", "")).toEqual({
      address: "0.0.0.0",
      wildcard: "255.255.255.255",
    });
    expect(parseAclAddress("10.0.0.5", "")).toEqual({ address: "10.0.0.5", wildcard: "0.0.0.0" });
    expect(parseAclAddress("10.0.0.0", "0.0.0.255")).toEqual({
      address: "10.0.0.0",
      wildcard: "0.0.0.255",
    });
    expect(parseAclAddress("10.0.0", "")).toBeNull();
    expect(parseAclAddress("any", "0.0.0.255")).toBeNull();
  });

  it("escribe las entradas como la consola", () => {
    const any = { address: "0.0.0.0", wildcard: "255.255.255.255" };
    expect(aclAddressText(any)).toBe("any");
    expect(
      entryText({
        action: "deny",
        protocol: "tcp",
        source: { address: "10.0.0.0", wildcard: "0.0.0.255" },
        destination: { address: "192.168.1.10", wildcard: "0.0.0.0" },
        destinationPort: { op: "eq", port: 80 },
      }),
    ).toBe("deny tcp 10.0.0.0 0.0.0.255 host 192.168.1.10 eq 80");
    expect(entryText({ action: "permit", protocol: "ip", source: any })).toBe("permit any");
  });
});
