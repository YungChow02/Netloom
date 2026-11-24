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

function base(title, id, seed) {
  const p = newProject("es", title, "0.3.0");
  p.meta = { ...p.meta, id, createdAt: STAMP, updatedAt: STAMP };
  p.sim.seed = seed;
  const names = [];
  const add = (kind, did, x, y) => {
    const d = createDevice(kind, did, { x, y }, names);
    names.push(d.name);
    p.devices[did] = d;
    return d;
  };
  const link = (lid, a, pa, b, pb, cable) => {
    p.links[lid] = { id: lid, a: { device: a, port: pa }, b: { device: b, port: pb }, cable };
  };
  return { p, add, link };
}

const ip = (address, prefixLength = 24) => ({ mode: "static", address, prefixLength });
const up = (address, prefixLength) => ({ shutdown: false, ipv4: ip(address, prefixLength) });

// Tres switches en triángulo: el árbol de expansión bloquea un puerto y lo abre si cae un cable.
function stpTriangle() {
  const { p, add, link } = base("Fase 3: triángulo de switches con RSTP", "p-stp", "5eed03");
  const s1 = add("switch-l2", "sw1", 0, -140);
  add("switch-l2", "sw2", -160, 40);
  add("switch-l2", "sw3", 160, 40);
  const pc1 = add("pc", "pc1", -260, 160);
  const pc2 = add("pc", "pc2", 260, 160);
  s1.config.stp = { mode: "rstp", priority: 4096 };
  pc1.config.interfaces.eth0 = up("10.0.0.11");
  pc2.config.interfaces.eth0 = up("10.0.0.12");
  link("l1", "sw1", "g0/1", "sw2", "g0/1", "fiber");
  link("l2", "sw1", "g0/2", "sw3", "g0/1", "fiber");
  link("l3", "sw2", "g0/2", "sw3", "g0/2", "fiber");
  link("l4", "pc1", "eth0", "sw2", "f0/1", "copper-straight");
  link("l5", "pc2", "eth0", "sw3", "f0/1", "copper-straight");
  return p;
}

// Tres routers OSPF en triángulo con una red de PC en cada extremo.
function ospfTriangle() {
  const { p, add, link } = base("Fase 3: triángulo OSPF", "p-ospf", "5eed04");
  const r1 = add("router", "r1", 0, -140);
  const r2 = add("router", "r2", -180, 40);
  const r3 = add("router", "r3", 180, 40);
  const pc1 = add("pc", "pc1", -300, 180);
  const pc2 = add("pc", "pc2", 300, 180);
  r1.config.interfaces["g0/0"] = up("10.0.12.1", 30);
  r1.config.interfaces["g0/1"] = up("10.0.13.1", 30);
  r2.config.interfaces["g0/0"] = up("10.0.12.2", 30);
  r2.config.interfaces["g0/1"] = up("10.0.23.1", 30);
  r2.config.interfaces["g0/2"] = up("192.168.1.1");
  r3.config.interfaces["g0/0"] = up("10.0.13.2", 30);
  r3.config.interfaces["g0/1"] = up("10.0.23.2", 30);
  r3.config.interfaces["g0/2"] = up("192.168.2.1");
  const ospf = (rid, nets) => ({
    processId: 1,
    routerId: rid,
    networks: nets.map((address) => ({ address, wildcard: "0.0.0.255", area: 0 })),
    passiveInterfaces: [],
  });
  r1.config.ospf = ospf("1.1.1.1", ["10.0.12.0", "10.0.13.0"]);
  r2.config.ospf = ospf("2.2.2.2", ["10.0.12.0", "10.0.23.0", "192.168.1.0"]);
  r3.config.ospf = ospf("3.3.3.3", ["10.0.13.0", "10.0.23.0", "192.168.2.0"]);
  pc1.config.interfaces.eth0 = up("192.168.1.10");
  pc1.config.defaultGateway = "192.168.1.1";
  pc2.config.interfaces.eth0 = up("192.168.2.10");
  pc2.config.defaultGateway = "192.168.2.1";
  link("l1", "r1", "g0/0", "r2", "g0/0", "copper-cross");
  link("l2", "r1", "g0/1", "r3", "g0/0", "copper-cross");
  link("l3", "r2", "g0/1", "r3", "g0/1", "copper-cross");
  link("l4", "pc1", "eth0", "r2", "g0/2", "copper-cross");
  link("l5", "pc2", "eth0", "r3", "g0/2", "copper-cross");
  return p;
}

// Una oficina sale a Internet con PAT; una ACL impide que PC2 navegue.
function aclNat() {
  const { p, add, link } = base("Fase 3: ACL y NAT", "p-aclnat", "5eed05");
  const pc1 = add("pc", "pc1", -300, 100);
  const pc2 = add("pc", "pc2", -300, -60);
  add("switch-l2", "sw1", -160, 20);
  const r1 = add("router", "r1", 0, 20);
  const web = add("server", "web1", 180, 20);
  for (const [h, a] of [
    [pc1, "192.168.1.10"],
    [pc2, "192.168.1.11"],
  ]) {
    h.config.interfaces.eth0 = up(a);
    h.config.defaultGateway = "192.168.1.1";
  }
  r1.config.interfaces["g0/0"] = { ...up("192.168.1.1"), nat: "inside", aclIn: "110" };
  r1.config.interfaces["g0/1"] = { ...up("203.0.113.1"), nat: "outside" };
  const any = { address: "0.0.0.0", wildcard: "255.255.255.255" };
  r1.config.acls = [
    {
      name: "1",
      kind: "standard",
      entries: [
        {
          action: "permit",
          protocol: "ip",
          source: { address: "192.168.1.0", wildcard: "0.0.0.255" },
        },
      ],
    },
    {
      name: "110",
      kind: "extended",
      entries: [
        {
          action: "deny",
          protocol: "tcp",
          source: { address: "192.168.1.11", wildcard: "0.0.0.0" },
          destination: any,
          destinationPort: { op: "eq", port: 80 },
        },
        { action: "permit", protocol: "ip", source: any, destination: any },
      ],
    },
  ];
  r1.config.nat = {
    statics: [],
    pools: [],
    dynamics: [{ acl: "1", interface: "g0/1", overload: true }],
  };
  web.config.interfaces.eth0 = up("203.0.113.10");
  web.config.defaultGateway = "203.0.113.1";
  web.config.httpPages = [{ path: "/", content: "Internet\nHas salido a Internet con PAT." }];
  link("l1", "pc1", "eth0", "sw1", "f0/1", "copper-straight");
  link("l2", "pc2", "eth0", "sw1", "f0/2", "copper-straight");
  link("l3", "sw1", "f0/3", "r1", "g0/0", "copper-straight");
  link("l4", "r1", "g0/1", "web1", "eth0", "copper-cross");
  return p;
}

const examples = {
  "fase2-campus.nlt": campus(),
  "fase3-stp.nlt": stpTriangle(),
  "fase3-ospf.nlt": ospfTriangle(),
  "fase3-acl-nat.nlt": aclNat(),
};
for (const [name, proj] of Object.entries(examples)) {
  writeFileSync(
    new URL(`../examples/${name}`, import.meta.url),
    `${JSON.stringify(proj, null, 2)}
`,
  );
  console.log(`examples/${name}`);
}
