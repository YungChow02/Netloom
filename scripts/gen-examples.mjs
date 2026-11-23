// Genera los proyectos de ejemplo de examples/ a partir del catálogo real de la app,
// para que los puertos, MAC y valores por defecto coincidan con los de Netloom.
// Uso: node scripts/gen-examples.mjs
import { writeFileSync } from "node:fs";
import { createDevice, newProject } from "../apps/desktop/src/model/catalog.ts";

const STAMP = "2026-11-23T00:00:00.000Z";

function campus() {
  const p = newProject("es", "Fase 2: campus con DHCP, DNS y web", "0.2.0");
  p.meta = { ...p.meta, id: "p-campus", createdAt: STAMP, updatedAt: STAMP };
  p.sim.seed = "c0ffee";
  const names = [];
  const add = (kind, id, x, y) => {
    const d = createDevice(kind, id, { x, y }, names);
    names.push(d.name);
    p.devices[id] = d;
    return d;
  };
  const pc = add("pc", "pc1", -200, 60);
  const nb = add("laptop", "nb1", -60, 90);
  const srv = add("server", "srv1", 80, 60);
  const sw = add("switch-l2", "sw1", -60, -40);
  const mls = add("switch-l3", "mls1", 80, -110);

  for (const h of [pc, nb]) h.config.interfaces.eth0 = { shutdown: false, ipv4: { mode: "dhcp" } };

  srv.config.interfaces.eth0 = {
    shutdown: false,
    ipv4: { mode: "static", address: "192.168.20.10", prefixLength: 24 },
  };
  srv.config.defaultGateway = "192.168.20.1";
  srv.config.dnsServer = "192.168.20.10";
  srv.config.dhcpPools = [
    {
      name: "OFICINA",
      network: "192.168.10.0/24",
      defaultRouter: "192.168.10.1",
      dnsServer: "192.168.20.10",
    },
  ];
  srv.config.dhcpExcluded = [{ start: "192.168.10.1", end: "192.168.10.9" }];
  srv.config.dnsRecords = [{ name: "web.lab", address: "192.168.20.10" }];
  srv.config.httpPages = [
    {
      path: "/",
      content:
        "Bienvenido a web.lab\nEsta página llega desde Server1 (VLAN 20).\nTu PC obtuvo su dirección por DHCP a través del relay del switch L3\ny resolvió web.lab con el DNS del mismo servidor.",
    },
    { path: "/estado", content: "Estado\nTodo funciona." },
  ];

  const vlans = [
    { id: 10, name: "OFICINA" },
    { id: 20, name: "SERVIDORES" },
  ];
  const access = (vlan) => ({ mode: "access", accessVlan: vlan, nativeVlan: 1, allowedVlans: [] });
  const trunk = { mode: "trunk", accessVlan: 1, nativeVlan: 1, allowedVlans: [10, 20] };
  sw.config.vlans = vlans;
  sw.config.interfaces["f0/1"] = { shutdown: false, switchport: access(10) };
  sw.config.interfaces["f0/2"] = { shutdown: false, switchport: access(10) };
  sw.config.interfaces["f0/3"] = { shutdown: false, switchport: access(20) };
  sw.config.interfaces["g0/1"] = { shutdown: false, switchport: trunk };

  mls.config.vlans = vlans;
  mls.config.ipRouting = true;
  mls.config.interfaces["g0/1"] = { shutdown: false, switchport: trunk };
  mls.config.vlanInterfaces = [
    {
      vlan: 10,
      shutdown: false,
      ipv4: { mode: "static", address: "192.168.10.1", prefixLength: 24 },
      helperAddress: "192.168.20.10",
    },
    {
      vlan: 20,
      shutdown: false,
      ipv4: { mode: "static", address: "192.168.20.1", prefixLength: 24 },
    },
  ];

  const link = (id, a, pa, b, pb, cable) => {
    p.links[id] = { id, a: { device: a, port: pa }, b: { device: b, port: pb }, cable };
  };
  link("l1", "pc1", "eth0", "sw1", "f0/1", "copper-straight");
  link("l2", "nb1", "eth0", "sw1", "f0/2", "copper-straight");
  link("l3", "srv1", "eth0", "sw1", "f0/3", "copper-straight");
  link("l4", "sw1", "g0/1", "mls1", "g0/1", "fiber");
  return p;
}

writeFileSync(
  new URL("../examples/fase2-campus.nlt", import.meta.url),
  `${JSON.stringify(campus(), null, 2)}\n`,
);
console.log("examples/fase2-campus.nlt");
