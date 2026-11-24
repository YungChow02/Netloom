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

// ---------------------------------------------------------------- laboratorios (Fase 4)

const objective = (id, description, points, check) => ({ id, description, points, check });

// Dos PC y un switch sin cables ni direcciones: el alumno monta la red y hace ping.
function labLan() {
  const { p, add } = base("Laboratorio: LAN básica", "p-lab-lan", "1ab001");
  add("pc", "pc1", -220, 80);
  add("switch-l2", "sw1", 0, -40);
  add("pc", "pc2", 220, 80);
  p.lab = {
    title: "LAN básica",
    instructions:
      "Conecta PC1 y PC2 al switch SW1 con cables de cobre.\n\nDa a PC1 la dirección 192.168.1.10 y a PC2 la 192.168.1.20, las dos con máscara 255.255.255.0.\n\nCuando termines, pulsa Comprobar. Puedes comprobar tantas veces como quieras.",
    objectives: [
      objective("cable-pc1", "PC1 está conectado a SW1", 10, {
        type: "linked",
        a: "PC1",
        b: "SW1",
      }),
      objective("cable-pc2", "PC2 está conectado a SW1", 10, {
        type: "linked",
        a: "PC2",
        b: "SW1",
      }),
      objective("ip-pc1", "PC1 tiene la IP 192.168.1.10/24", 20, {
        type: "interface-ip",
        device: "PC1",
        port: "eth0",
        address: "192.168.1.10/24",
      }),
      objective("ip-pc2", "PC2 tiene la IP 192.168.1.20/24", 20, {
        type: "interface-ip",
        device: "PC2",
        port: "eth0",
        address: "192.168.1.20/24",
      }),
      objective("ping", "PC1 recibe respuesta a un ping hacia PC2", 40, {
        type: "ping",
        from: "PC1",
        to: "PC2",
      }),
    ],
  };
  return p;
}

// El triángulo OSPF ya cableado y con direcciones, pero sin enrutamiento dinámico.
function labOspf() {
  const p = ospfTriangle();
  p.meta = { ...p.meta, id: "p-lab-ospf", title: "Laboratorio: OSPF de área única" };
  p.sim.seed = "1ab002";
  for (const r of ["r1", "r2", "r3"]) delete p.devices[r].config.ospf;
  p.lab = {
    title: "OSPF de área única",
    instructions:
      "Los tres routers ya tienen direcciones, pero PC1 no llega a PC2 porque nadie anuncia las redes.\n\nActiva OSPF en R1, R2 y R3 (área 0) e incluye todas sus redes. Puedes hacerlo desde el inspector o con la consola: router ospf 1 y network <red> <comodín> area 0.\n\nPista: un comodín 0.0.0.255 cubre una red /24 y también las /30 de los enlaces entre routers.",
    objectives: [
      objective("r1-full", "R1 tiene dos vecinos OSPF en estado FULL", 20, {
        type: "ospf-neighbors",
        device: "R1",
        min: 2,
      }),
      objective("r2-full", "R2 tiene dos vecinos OSPF en estado FULL", 10, {
        type: "ospf-neighbors",
        device: "R2",
        min: 2,
      }),
      objective("r3-full", "R3 tiene dos vecinos OSPF en estado FULL", 10, {
        type: "ospf-neighbors",
        device: "R3",
        min: 2,
      }),
      objective("route", "R2 aprende por OSPF la red 192.168.2.0/24", 20, {
        type: "route",
        device: "R2",
        prefix: "192.168.2.0/24",
        code: "O",
      }),
      objective("ping", "PC1 recibe respuesta a un ping hacia PC2", 40, {
        type: "ping",
        from: "PC1",
        to: "PC2",
      }),
    ],
  };
  return p;
}

// La oficina con PAT pero sin la ACL: el alumno debe impedir que PC2 navegue.
function labAcl() {
  const p = aclNat();
  p.meta = { ...p.meta, id: "p-lab-acl", title: "Laboratorio: ACL extendida" };
  p.sim.seed = "1ab003";
  const r1 = p.devices.r1;
  r1.config.acls = r1.config.acls.filter((a) => a.name !== "110");
  delete r1.config.interfaces["g0/0"].aclIn;
  p.lab = {
    title: "ACL extendida",
    instructions:
      "La oficina ya sale a Internet con PAT. La dirección pide que PC2 (192.168.1.11) no pueda navegar, pero que siga teniendo el resto de la red.\n\nEscribe en R1 una ACL extendida y aplícala a la interfaz que da a la oficina. Recuerda que al final de toda ACL hay un deny implícito.",
    objectives: [
      objective("pc1-web", "PC1 sigue abriendo http://203.0.113.10", 30, {
        type: "web",
        from: "PC1",
        url: "http://203.0.113.10",
        contains: "PAT",
      }),
      objective("pc2-web", "PC2 ya no puede abrir http://203.0.113.10", 40, {
        type: "web-blocked",
        from: "PC2",
        url: "http://203.0.113.10",
      }),
      objective("pc2-ping", "PC2 sigue llegando por ping al servidor", 30, {
        type: "ping",
        from: "PC2",
        to: "203.0.113.10",
      }),
    ],
  };
  return p;
}

// ---------------------------------------------------------------- Fase 5

const v6 = (addresses, extra = {}) => ({
  addresses: addresses.map(([address, prefixLength, eui64 = false]) => ({
    address,
    prefixLength,
    eui64,
  })),
  autoconfig: false,
  ...extra,
});
const slaac = () => ({ addresses: [], autoconfig: true });

// PC1 — R1 (área 1) — R2 (ABR) — R3 (área 0) — PC2, en doble pila: OSPFv2 y OSPFv3 con
// las mismas áreas; los PC se autoconfiguran con SLAAC.
function ipv6MultiArea() {
  const { p, add, link } = base("Fase 5: IPv6 y OSPF multiárea", "p-ipv6", "5eed51");
  p.appVersion = "0.5.0";
  const r1 = add("router", "r1", -200, -60);
  const r2 = add("router", "r2", 0, -140);
  const r3 = add("router", "r3", 200, -60);
  const pc1 = add("pc", "pc1", -320, 100);
  const pc2 = add("pc", "pc2", 320, 100);
  const iface = (addr, len, v6cfg) => ({ ...up(addr, len), ipv6: v6cfg });
  r1.config.interfaces["g0/0"] = iface("10.0.12.1", 30, v6([], { ospfArea: 1 }));
  r1.config.interfaces["g0/2"] = iface(
    "192.168.1.1",
    24,
    v6([["2001:db8:1::1", 64]], { ospfArea: 1 }),
  );
  r2.config.interfaces["g0/0"] = iface("10.0.12.2", 30, v6([], { ospfArea: 1 }));
  r2.config.interfaces["g0/1"] = iface("10.0.23.1", 30, v6([], { ospfArea: 0 }));
  r3.config.interfaces["g0/0"] = iface("10.0.23.2", 30, v6([], { ospfArea: 0 }));
  r3.config.interfaces["g0/2"] = iface(
    "192.168.3.1",
    24,
    v6([["2001:db8:3::1", 64]], { ospfArea: 0 }),
  );
  const ospf = (rid, nets) => ({
    processId: 1,
    routerId: rid,
    networks: nets.map(([address, wildcard, area]) => ({ address, wildcard, area })),
    passiveInterfaces: [],
  });
  r1.config.ospf = ospf("1.1.1.1", [
    ["10.0.12.0", "0.0.0.3", 1],
    ["192.168.1.0", "0.0.0.255", 1],
  ]);
  r2.config.ospf = ospf("2.2.2.2", [
    ["10.0.12.0", "0.0.0.3", 1],
    ["10.0.23.0", "0.0.0.3", 0],
  ]);
  r3.config.ospf = ospf("3.3.3.3", [
    ["10.0.23.0", "0.0.0.3", 0],
    ["192.168.3.0", "0.0.0.255", 0],
  ]);
  for (const r of [r1, r2, r3]) {
    r.config.ipv6Routing = true;
    r.config.ospfv3 = { processId: 1, passiveInterfaces: [] };
  }
  pc1.config.interfaces.eth0 = { ...up("192.168.1.10"), ipv6: slaac() };
  pc1.config.defaultGateway = "192.168.1.1";
  pc2.config.interfaces.eth0 = { ...up("192.168.3.10"), ipv6: v6([["2001:db8:3::10", 64]]) };
  pc2.config.defaultGateway = "192.168.3.1";
  pc2.config.ipv6Gateway = "2001:db8:3::1";
  link("l1", "r1", "g0/0", "r2", "g0/0", "copper-cross");
  link("l2", "r2", "g0/1", "r3", "g0/0", "copper-cross");
  link("l3", "pc1", "eth0", "r1", "g0/2", "copper-cross");
  link("l4", "pc2", "eth0", "r3", "g0/2", "copper-cross");
  return p;
}

// Dos switches unidos por dos cables en un EtherChannel con LACP: el árbol de expansión ve
// un solo enlace y no bloquea ninguno; si cae un cable, el otro sigue.
function etherChannel() {
  const { p, add, link } = base("Fase 5: EtherChannel con LACP", "p-lacp", "5eed52");
  p.appVersion = "0.5.0";
  const sw1 = add("switch-l2", "sw1", -120, -60);
  const sw2 = add("switch-l2", "sw2", 120, -60);
  const pc1 = add("pc", "pc1", -240, 100);
  const pc2 = add("pc", "pc2", 240, 100);
  sw1.config.stp = { mode: "rstp", priority: 4096 };
  for (const [sw, mode] of [
    [sw1, "active"],
    [sw2, "passive"],
  ]) {
    for (const port of ["f0/23", "f0/24"]) {
      sw.config.interfaces[port] = { shutdown: false, channelGroup: { group: 1, mode } };
    }
  }
  pc1.config.interfaces.eth0 = up("10.0.0.11");
  pc2.config.interfaces.eth0 = up("10.0.0.12");
  link("l1", "sw1", "f0/23", "sw2", "f0/23", "copper-cross");
  link("l2", "sw1", "f0/24", "sw2", "f0/24", "copper-cross");
  link("l3", "pc1", "eth0", "sw1", "f0/1", "copper-straight");
  link("l4", "pc2", "eth0", "sw2", "f0/1", "copper-straight");
  return p;
}

// Un punto de acceso WPA2 en la LAN de un router con DHCP. Un portátil tiene la clave
// buena y se asocia; el otro tiene una clave equivocada y se queda fuera.
function wifi() {
  const { p, add, link } = base("Fase 5: red inalámbrica WPA2", "p-wifi", "5eed53");
  p.appVersion = "0.5.0";
  const r1 = add("router", "r1", 0, -150);
  add("switch-l2", "sw1", 0, -70);
  const ap = add("ap", "ap1", -140, 10);
  const nb1 = add("laptop", "nb1", -250, 90);
  const nb2 = add("laptop", "nb2", -50, 100);
  const srv = add("server", "srv1", 150, 10);
  r1.config.interfaces["g0/0"] = up("192.168.10.1");
  r1.config.dhcpExcluded = [{ start: "192.168.10.1", end: "192.168.10.20" }];
  r1.config.dhcpPools = [
    { name: "WIFI", network: "192.168.10.0/24", defaultRouter: "192.168.10.1" },
  ];
  ap.config.wireless = { ssid: "Aula", security: "wpa2-psk", passphrase: "netloom-aula" };
  for (const [nb, key] of [
    [nb1, "netloom-aula"],
    [nb2, "clave-equivocada"],
  ]) {
    nb.config.wireless = { ssid: "Aula", security: "wpa2-psk", passphrase: key };
    nb.config.interfaces.wlan0 = { shutdown: false, ipv4: { mode: "dhcp" } };
  }
  srv.config.interfaces.eth0 = up("192.168.10.5");
  srv.config.defaultGateway = "192.168.10.1";
  link("l1", "r1", "g0/0", "sw1", "f0/1", "copper-straight");
  link("l2", "ap1", "eth0", "sw1", "f0/2", "copper-straight");
  link("l3", "srv1", "eth0", "sw1", "f0/3", "copper-straight");
  return p;
}

// Dos routers con IPv4 funcionando; R2 y PC2 ya tienen IPv6 y OSPFv3. El alumno activa IPv6
// y OSPFv3 en R1 para que PC1 se autoconfigure con SLAAC y llegue hasta PC2.
function labIpv6() {
  const { p, add, link } = base("Laboratorio: IPv6 con SLAAC", "p-lab-ipv6", "5eed54");
  p.appVersion = "0.5.0";
  const r1 = add("router", "r1", -140, -80);
  const r2 = add("router", "r2", 140, -80);
  const pc1 = add("pc", "pc1", -260, 80);
  const pc2 = add("pc", "pc2", 260, 80);
  r1.config.interfaces["g0/0"] = up("10.0.0.1", 30);
  r1.config.interfaces["g0/2"] = up("192.168.1.1");
  r2.config.interfaces["g0/0"] = { ...up("10.0.0.2", 30), ipv6: v6([], { ospfArea: 0 }) };
  r2.config.interfaces["g0/2"] = {
    ...up("192.168.2.1"),
    ipv6: v6([["2001:db8:2::1", 64]], { ospfArea: 0 }),
  };
  r2.config.ipv6Routing = true;
  r2.config.ospfv3 = { processId: 1, passiveInterfaces: [] };
  pc1.config.interfaces.eth0 = { ...up("192.168.1.10"), ipv6: slaac() };
  pc1.config.defaultGateway = "192.168.1.1";
  pc2.config.interfaces.eth0 = { ...up("192.168.2.10"), ipv6: v6([["2001:db8:2::10", 64]]) };
  pc2.config.defaultGateway = "192.168.2.1";
  pc2.config.ipv6Gateway = "2001:db8:2::1";
  link("l1", "r1", "g0/0", "r2", "g0/0", "copper-cross");
  link("l2", "pc1", "eth0", "r1", "g0/2", "copper-cross");
  link("l3", "pc2", "eth0", "r2", "g0/2", "copper-cross");
  p.lab = {
    title: "IPv6 con SLAAC",
    instructions:
      "PC2 y R2 ya tienen IPv6, y R2 anuncia sus redes con OSPFv3 (proceso 1, área 0). Activa IPv6 en R1: ipv6 unicast-routing, la dirección 2001:db8:1::1/64 en g0/2 y OSPFv3 en sus dos interfaces. PC1 tiene SLAAC activado y se autoconfigurará en cuanto R1 anuncie el prefijo.\n\nPista: entre R1 y R2 basta con «ipv6 enable»; los routers se hablan con sus direcciones de enlace local.",
    objectives: [
      objective("o1", "PC1 obtiene una dirección en 2001:db8:1::/64", 30, {
        type: "interface-ipv6",
        device: "PC1",
        port: "eth0",
        prefix: "2001:db8:1::/64",
      }),
      objective("o2", "R1 tiene IPv6 en su LAN", 20, {
        type: "interface-ipv6",
        device: "R1",
        port: "g0/2",
        prefix: "2001:db8:1::/64",
      }),
      objective("o3", "PC1 hace ping a PC2 por IPv6", 50, {
        type: "ping",
        from: "PC1",
        to: "2001:db8:2::10",
      }),
    ],
  };
  return p;
}

const examples = {
  "fase2-campus.nlt": campus(),
  "fase3-stp.nlt": stpTriangle(),
  "fase3-ospf.nlt": ospfTriangle(),
  "fase3-acl-nat.nlt": aclNat(),
  "lab-lan.nlt": labLan(),
  "lab-ospf.nlt": labOspf(),
  "lab-acl.nlt": labAcl(),
  "fase5-ipv6.nlt": ipv6MultiArea(),
  "fase5-etherchannel.nlt": etherChannel(),
  "fase5-wifi.nlt": wifi(),
  "lab-ipv6.nlt": labIpv6(),
};
for (const [name, proj] of Object.entries(examples)) {
  writeFileSync(
    new URL(`../examples/${name}`, import.meta.url),
    `${JSON.stringify(proj, null, 2)}
`,
  );
  console.log(`examples/${name}`);
}
