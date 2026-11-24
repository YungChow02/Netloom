/**
 * Secciones del inspector de la Fase 3: árbol de expansión, RIP y OSPF, listas de acceso y
 * NAT. Lo que no cabe en un formulario sencillo sigue disponible desde la consola.
 */
import type {
  AclAddress,
  AclEntry,
  AclKind,
  AclProtocol,
  Device,
  DeviceConfig,
  NatSide,
  StpMode,
} from "@netloom/schema-ts";
import { type FormEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import type { DeviceTables } from "../../engine/types.ts";
import { updateConfig } from "../../model/actions.ts";
import { parseIpv4 } from "../../model/ipv4.ts";
import { Input, Row, Section } from "./sections.tsx";

const ACL_NAME_RE = /^[A-Za-z][A-Za-z0-9_-]{0,31}$/;
const POOL_RE = /^[A-Za-z][A-Za-z0-9_-]{0,31}$/;
const ANY: AclAddress = { address: "0.0.0.0", wildcard: "255.255.255.255" };

/** Tipo de ACL según su número (1-99 estándar, 100-199 extendida), o `null` si es un nombre. */
export function aclKindOf(name: string): AclKind | null {
  if (!/^\d+$/.test(name)) return null;
  const n = Number(name);
  if (n >= 1 && n <= 99) return "standard";
  if (n >= 100 && n <= 199) return "extended";
  return null;
}

export function validAclName(name: string): boolean {
  return aclKindOf(name) !== null || ACL_NAME_RE.test(name);
}

/** "any", una IP sola (host) o "IP comodín". Devuelve `null` si no es válido. */
export function parseAclAddress(addr: string, wildcard: string): AclAddress | null {
  const a = addr.trim();
  const w = wildcard.trim();
  if (a === "" || a.toLowerCase() === "any") return w === "" ? ANY : null;
  if (parseIpv4(a) === null) return null;
  if (w === "") return { address: a, wildcard: "0.0.0.0" };
  return parseIpv4(w) === null ? null : { address: a, wildcard: w };
}

/** Texto de una dirección de ACL como la escribiría la consola. */
export function aclAddressText(a: AclAddress | undefined): string {
  if (!a || a.wildcard === "255.255.255.255") return "any";
  if (a.wildcard === "0.0.0.0") return `host ${a.address}`;
  return `${a.address} ${a.wildcard}`;
}

/** Interfaces de capa 3 que pueden llevar ACL o NAT. */
type L3Target = { key: string; label: string };

function l3Targets(device: Device): L3Target[] {
  const c = device.config;
  const out: L3Target[] = [];
  if (device.kind === "router") {
    for (const p of device.ports) out.push({ key: `if:${p.id}`, label: p.name });
    for (const s of c.subinterfaces) out.push({ key: `sub:${s.id}`, label: s.id });
  }
  for (const s of c.vlanInterfaces) out.push({ key: `svi:${s.vlan}`, label: `vlan${s.vlan}` });
  return out;
}

type L3Fields = { aclIn?: string; aclOut?: string; nat?: NatSide };

/** Ajustes de capa 3 de una interfaz, sea física, subinterfaz o SVI. */
function l3Of(c: DeviceConfig, key: string): L3Fields | undefined {
  const [kind, id] = [key.slice(0, key.indexOf(":")), key.slice(key.indexOf(":") + 1)];
  if (kind === "if") return c.interfaces[id];
  if (kind === "sub") return c.subinterfaces.find((s) => s.id === id);
  return c.vlanInterfaces.find((s) => String(s.vlan) === id);
}

function setL3(c: DeviceConfig, key: string, patch: (f: L3Fields) => void) {
  const f = l3Of(c, key);
  if (f) patch(f);
}

/** Modo y prioridad del árbol de expansión, más el estado de cada puerto. */
export function SpanningTree({ device, tables }: { device: Device; tables: DeviceTables | null }) {
  const { t } = useTranslation();
  const stp = device.config.stp;
  const live = tables?.stp;
  return (
    <Section title={t("p3.stp")} testId="stp">
      <div className="nl-grid-form">
        <label className="nl-field">
          <span className="nl-field__label">{t("p3.stpMode")}</span>
          <select
            className="nl-select"
            value={stp.mode}
            data-testid="stp-mode"
            onChange={(e) =>
              updateConfig(device.id, "history.stp", (c) => {
                c.stp.mode = e.target.value as StpMode;
              })
            }
          >
            <option value="rstp">{t("p3.rstp")}</option>
            <option value="stp">{t("p3.classicStp")}</option>
          </select>
        </label>
        <label className="nl-field">
          <span className="nl-field__label">{t("p3.priority")}</span>
          <select
            className="nl-select"
            value={stp.priority}
            data-testid="stp-priority"
            onChange={(e) =>
              updateConfig(device.id, "history.stp", (c) => {
                c.stp.priority = Number(e.target.value);
              })
            }
          >
            {Array.from({ length: 16 }, (_, i) => i * 4096).map((p) => (
              <option key={p} value={p}>
                {p}
              </option>
            ))}
          </select>
        </label>
      </div>
      {live ? (
        <>
          <p className="nl-inspector__muted" data-testid="stp-root">
            {live.isRoot
              ? t("p3.isRoot", { bridge: live.bridge })
              : t("p3.rootIs", {
                  root: live.root,
                  cost: live.rootCost,
                  port: live.rootPort ?? "—",
                })}
          </p>
          <table className="nl-table" data-testid="stp-table">
            <thead>
              <tr>
                <th>{t("inspector.port")}</th>
                <th>{t("p3.role")}</th>
                <th>{t("p3.state")}</th>
                <th>{t("p3.cost")}</th>
              </tr>
            </thead>
            <tbody>
              {live.ports.map((p) => (
                <tr key={p.port} data-state={p.state}>
                  <td>
                    {p.port}
                    {p.edge ? ` · ${t("p3.edge")}` : ""}
                  </td>
                  <td>{t(`p3.roles.${p.role}`)}</td>
                  <td>{t(`p3.states.${p.state}`)}</td>
                  <td>{p.cost}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      ) : null}
    </Section>
  );
}

/** Redes de RIP v2. */
function RipPanel({ device }: { device: Device }) {
  const { t } = useTranslation();
  const [net, setNet] = useState("");
  const rip = device.config.rip;
  const ok = parseIpv4(net) !== null;
  const add = (e: FormEvent) => {
    e.preventDefault();
    if (!ok) return;
    updateConfig(device.id, "history.rip", (c) => {
      c.rip ??= { networks: [], passiveInterfaces: [] };
      if (!c.rip.networks.includes(net)) c.rip.networks.push(net);
    });
    setNet("");
  };
  return (
    <>
      <label className="nl-switch">
        <input
          type="checkbox"
          checked={!!rip}
          data-testid="rip-enabled"
          onChange={(e) =>
            updateConfig(device.id, "history.rip", (c) => {
              if (e.target.checked) c.rip = { networks: [], passiveInterfaces: [] };
              else delete c.rip;
            })
          }
        />
        <span>{t("p3.ripEnabled")}</span>
      </label>
      {rip ? (
        <>
          <ul className="nl-list">
            {rip.networks.map((n) => (
              <Row
                key={n}
                label={t("inspector.remove")}
                onRemove={() =>
                  updateConfig(device.id, "history.rip", (c) => {
                    if (c.rip) c.rip.networks = c.rip.networks.filter((x) => x !== n);
                  })
                }
              >
                network {n}
              </Row>
            ))}
          </ul>
          <form className="nl-grid-form" onSubmit={add}>
            <Input
              label={t("inspector.network")}
              value={net}
              onChange={setNet}
              placeholder="10.0.0.0"
              invalid={!!net && !ok}
              testId="rip-network"
            />
            <button type="submit" className="nl-button" disabled={!ok} data-testid="rip-add">
              {t("p3.addNetwork")}
            </button>
          </form>
        </>
      ) : null}
    </>
  );
}

/** Proceso OSPF de área única. */
function OspfPanel({ device, tables }: { device: Device; tables: DeviceTables | null }) {
  const { t } = useTranslation();
  const [f, setF] = useState({ net: "", wildcard: "0.0.0.255", area: "0" });
  const ospf = device.config.ospf;
  const [rid, setRid] = useState(ospf?.routerId ?? "");
  const area = /^\d{1,9}$/.test(f.area) ? Number(f.area) : null;
  const ok = parseIpv4(f.net) !== null && parseIpv4(f.wildcard) !== null && area !== null;
  const add = (e: FormEvent) => {
    e.preventDefault();
    if (!ok) return;
    updateConfig(device.id, "history.ospf", (c) => {
      c.ospf ??= { processId: 1, networks: [], passiveInterfaces: [] };
      c.ospf.networks = c.ospf.networks.filter(
        (n) => n.address !== f.net || n.wildcard !== f.wildcard,
      );
      c.ospf.networks.push({ address: f.net, wildcard: f.wildcard, area: area ?? 0 });
    });
    setF({ ...f, net: "" });
  };
  const ridOk = rid === "" || parseIpv4(rid) !== null;
  return (
    <>
      <label className="nl-switch">
        <input
          type="checkbox"
          checked={!!ospf}
          data-testid="ospf-enabled"
          onChange={(e) =>
            updateConfig(device.id, "history.ospf", (c) => {
              if (e.target.checked) c.ospf = { processId: 1, networks: [], passiveInterfaces: [] };
              else delete c.ospf;
            })
          }
        />
        <span>{t("p3.ospfEnabled")}</span>
      </label>
      {ospf ? (
        <>
          <form
            className="nl-grid-form"
            onSubmit={(e) => {
              e.preventDefault();
              if (!ridOk) return;
              updateConfig(device.id, "history.ospf", (c) => {
                if (!c.ospf) return;
                if (rid) c.ospf.routerId = rid;
                else delete c.ospf.routerId;
              });
            }}
          >
            <Input
              label={t("p3.routerId")}
              value={rid}
              onChange={setRid}
              placeholder={tables?.ospf?.routerId ?? "1.1.1.1"}
              invalid={!ridOk}
              testId="ospf-rid"
            />
            <button type="submit" className="nl-button" disabled={!ridOk}>
              {t("inspector.apply")}
            </button>
          </form>
          <ul className="nl-list">
            {ospf.networks.map((n) => (
              <Row
                key={`${n.address}/${n.wildcard}`}
                label={t("inspector.remove")}
                onRemove={() =>
                  updateConfig(device.id, "history.ospf", (c) => {
                    if (c.ospf)
                      c.ospf.networks = c.ospf.networks.filter(
                        (x) => x.address !== n.address || x.wildcard !== n.wildcard,
                      );
                  })
                }
              >
                network {n.address} {n.wildcard} area {n.area}
              </Row>
            ))}
          </ul>
          <form className="nl-grid-form" onSubmit={add}>
            <Input
              label={t("inspector.network")}
              value={f.net}
              onChange={(v) => setF({ ...f, net: v })}
              placeholder="10.0.0.0"
              testId="ospf-network"
            />
            <Input
              label={t("p3.wildcard")}
              value={f.wildcard}
              onChange={(v) => setF({ ...f, wildcard: v })}
              testId="ospf-wildcard"
            />
            <Input
              label={t("p5.area")}
              value={f.area}
              onChange={(v) => setF({ ...f, area: v })}
              invalid={area === null}
              testId="ospf-area"
            />
            <button type="submit" className="nl-button" disabled={!ok} data-testid="ospf-add">
              {t("p3.addNetwork")}
            </button>
          </form>
          {tables?.ospf ? (
            tables.ospf.neighbors.length === 0 ? (
              <p className="nl-inspector__muted">{t("p3.noNeighbors")}</p>
            ) : (
              <table className="nl-table" data-testid="ospf-neighbors">
                <thead>
                  <tr>
                    <th>{t("p3.neighbor")}</th>
                    <th>{t("p5.area")}</th>
                    <th>{t("p3.state")}</th>
                    <th>{t("inspector.port")}</th>
                    <th>{t("p3.dead")}</th>
                  </tr>
                </thead>
                <tbody>
                  {tables.ospf.neighbors.map((n) => (
                    <tr key={`${n.routerId}-${n.iface}`}>
                      <td>{n.routerId}</td>
                      <td>{n.area}</td>
                      <td>
                        {n.state.toUpperCase()}
                        {n.role ? `/${n.role}` : ""}
                      </td>
                      <td>{n.iface}</td>
                      <td>{n.deadS} s</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )
          ) : null}
        </>
      ) : null}
    </>
  );
}

/** RIP y OSPF juntos: comparten la tabla de rutas. */
export function DynamicRouting({
  device,
  tables,
}: {
  device: Device;
  tables: DeviceTables | null;
}) {
  const { t } = useTranslation();
  return (
    <Section title={t("p3.dynamicRouting")} testId="dynamic-routing">
      <RipPanel device={device} />
      <OspfPanel device={device} tables={tables} />
    </Section>
  );
}

const emptyEntry = {
  action: "permit" as "permit" | "deny",
  protocol: "ip" as AclProtocol,
  src: "",
  srcWild: "",
  dst: "",
  dstWild: "",
  port: "",
};

/** Listas de control de acceso, con sus contadores y dónde se aplican. */
export function AccessLists({ device, tables }: { device: Device; tables: DeviceTables | null }) {
  const { t } = useTranslation();
  const acls = device.config.acls;
  const [name, setName] = useState("");
  const [namedKind, setNamedKind] = useState<AclKind>("extended");
  const [e, setE] = useState(emptyEntry);
  const kind = aclKindOf(name) ?? acls.find((a) => a.name === name)?.kind ?? namedKind;
  const src = parseAclAddress(e.src, e.srcWild);
  const dst = parseAclAddress(e.dst, e.dstWild);
  const withPort = kind === "extended" && (e.protocol === "tcp" || e.protocol === "udp");
  const port = e.port === "" ? null : Number(e.port);
  const portOk = !withPort || port === null || (Number.isInteger(port) && port > 0 && port < 65536);
  const ready = validAclName(name) && !!src && (kind === "standard" || !!dst) && portOk;
  const add = (ev: FormEvent) => {
    ev.preventDefault();
    if (!ready || !src) return;
    const entry: AclEntry =
      kind === "standard"
        ? { action: e.action, protocol: "ip", source: src }
        : {
            action: e.action,
            protocol: e.protocol,
            source: src,
            destination: dst ?? ANY,
            ...(withPort && port !== null ? { destinationPort: { op: "eq", port } } : {}),
          };
    updateConfig(device.id, "history.acl", (c) => {
      let acl = c.acls.find((a) => a.name === name);
      if (!acl) {
        acl = { name, kind, entries: [] };
        c.acls.push(acl);
      }
      acl.entries.push(entry);
    });
    setE({ ...emptyEntry, action: e.action, protocol: e.protocol });
  };
  const live = new Map((tables?.acls ?? []).map((a) => [a.name, a]));
  return (
    <Section title={t("p3.acls")} testId="acls">
      {acls.length === 0 ? <p className="nl-inspector__muted">{t("p3.noAcls")}</p> : null}
      {acls.map((a) => {
        const view = live.get(a.name);
        return (
          <div key={a.name} className="nl-acl" data-testid={`acl-${a.name}`}>
            <p className="nl-inspector__muted">
              {a.kind === "standard" ? t("p3.standard") : t("p3.extended")} · {a.name}
            </p>
            <ul className="nl-list">
              {a.entries.map((en, i) => (
                <Row
                  // biome-ignore lint/suspicious/noArrayIndexKey: las entradas no tienen otra identidad que su posición.
                  key={i}
                  label={t("inspector.remove")}
                  onRemove={() =>
                    updateConfig(device.id, "history.acl", (c) => {
                      const x = c.acls.find((y) => y.name === a.name);
                      if (!x) return;
                      x.entries.splice(i, 1);
                      if (x.entries.length === 0) c.acls = c.acls.filter((y) => y !== x);
                    })
                  }
                >
                  {view?.entries[i]?.text ?? entryText(en)}
                  {view ? ` (${t("p3.matches", { count: view.entries[i]?.matches ?? 0 })})` : ""}
                </Row>
              ))}
            </ul>
            {view && view.implicitMatches > 0 ? (
              <p className="nl-inspector__muted">
                {t("p3.implicitDeny", { count: view.implicitMatches })}
              </p>
            ) : null}
          </div>
        );
      })}
      <form className="nl-grid-form" onSubmit={add}>
        <Input
          label={t("p3.aclName")}
          value={name}
          onChange={setName}
          placeholder="101"
          invalid={!!name && !validAclName(name)}
          testId="acl-name"
        />
        {aclKindOf(name) === null && !acls.some((a) => a.name === name) ? (
          <select
            className="nl-select"
            aria-label={t("p3.aclKind")}
            value={namedKind}
            onChange={(ev) => setNamedKind(ev.target.value as AclKind)}
          >
            <option value="standard">{t("p3.standard")}</option>
            <option value="extended">{t("p3.extended")}</option>
          </select>
        ) : null}
        <select
          className="nl-select"
          aria-label={t("p3.action")}
          value={e.action}
          data-testid="acl-action"
          onChange={(ev) => setE({ ...e, action: ev.target.value as "permit" | "deny" })}
        >
          <option value="permit">permit</option>
          <option value="deny">deny</option>
        </select>
        {kind === "extended" ? (
          <select
            className="nl-select"
            aria-label={t("field.protocol")}
            value={e.protocol}
            data-testid="acl-protocol"
            onChange={(ev) => setE({ ...e, protocol: ev.target.value as AclProtocol })}
          >
            {(["ip", "icmp", "tcp", "udp"] as const).map((p) => (
              <option key={p} value={p}>
                {p}
              </option>
            ))}
          </select>
        ) : null}
        <Input
          label={t("p3.source")}
          value={e.src}
          onChange={(v) => setE({ ...e, src: v })}
          placeholder="any"
          invalid={!src}
          testId="acl-src"
        />
        <Input
          label={t("p3.sourceWildcard")}
          value={e.srcWild}
          onChange={(v) => setE({ ...e, srcWild: v })}
          placeholder={t("p3.wildcard")}
          testId="acl-src-wild"
        />
        {kind === "extended" ? (
          <>
            <Input
              label={t("p3.destination")}
              value={e.dst}
              onChange={(v) => setE({ ...e, dst: v })}
              placeholder="any"
              invalid={!dst}
              testId="acl-dst"
            />
            <Input
              label={t("p3.destinationWildcard")}
              value={e.dstWild}
              onChange={(v) => setE({ ...e, dstWild: v })}
              placeholder={t("p3.wildcard")}
              testId="acl-dst-wild"
            />
          </>
        ) : null}
        {withPort ? (
          <Input
            label={t("p3.dstPort")}
            value={e.port}
            onChange={(v) => setE({ ...e, port: v })}
            placeholder="80"
            invalid={!portOk}
            testId="acl-port"
          />
        ) : null}
        <button type="submit" className="nl-button" disabled={!ready} data-testid="acl-add">
          {t("p3.addEntry")}
        </button>
      </form>
      <AclApply device={device} />
    </Section>
  );
}

/** Texto de una entrada antes de que el motor la cuente. */
export function entryText(e: AclEntry): string {
  const parts: string[] = [e.action];
  if (e.destination) parts.push(e.protocol);
  parts.push(aclAddressText(e.source));
  if (e.destination) parts.push(aclAddressText(e.destination));
  if (e.destinationPort) parts.push(`eq ${e.destinationPort.port}`);
  if (e.icmpType) parts.push(e.icmpType);
  return parts.join(" ");
}

/** Qué ACL entra y sale por cada interfaz de capa 3. */
function AclApply({ device }: { device: Device }) {
  const { t } = useTranslation();
  const targets = l3Targets(device);
  if (targets.length === 0) return null;
  const names = device.config.acls.map((a) => a.name);
  const pick = (key: string, dir: "aclIn" | "aclOut", value: string) =>
    updateConfig(device.id, "history.acl", (c) =>
      setL3(c, key, (f) => {
        if (value) f[dir] = value;
        else delete f[dir];
      }),
    );
  return (
    <table className="nl-table" data-testid="acl-apply">
      <thead>
        <tr>
          <th>{t("p3.interface")}</th>
          <th>{t("p3.in")}</th>
          <th>{t("p3.out")}</th>
        </tr>
      </thead>
      <tbody>
        {targets.map((tg) => {
          const f = l3Of(device.config, tg.key);
          return (
            <tr key={tg.key}>
              <td>{tg.label}</td>
              {(["aclIn", "aclOut"] as const).map((dir) => (
                <td key={dir}>
                  <select
                    className="nl-select nl-select--sm"
                    aria-label={`${tg.label} ${dir === "aclIn" ? t("p3.in") : t("p3.out")}`}
                    data-testid={`acl-${dir}-${tg.label}`}
                    value={f?.[dir] ?? ""}
                    onChange={(ev) => pick(tg.key, dir, ev.target.value)}
                  >
                    <option value="">—</option>
                    {[...new Set([...names, ...(f?.[dir] ? [f[dir]] : [])])].map((n) => (
                      <option key={n} value={n}>
                        {n}
                      </option>
                    ))}
                  </select>
                </td>
              ))}
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

/** NAT estática, dinámica y con sobrecarga (PAT). */
export function NatSection({ device, tables }: { device: Device; tables: DeviceTables | null }) {
  const { t } = useTranslation();
  const nat = device.config.nat;
  const targets = l3Targets(device);
  const [st, setSt] = useState({ local: "", global: "" });
  const [pool, setPool] = useState({ name: "", start: "", end: "", len: "24" });
  const [dyn, setDyn] = useState({ acl: "", target: "", overload: true });
  const stOk = parseIpv4(st.local) !== null && parseIpv4(st.global) !== null;
  const lenN = Number(pool.len);
  const poolOk =
    POOL_RE.test(pool.name) &&
    parseIpv4(pool.start) !== null &&
    parseIpv4(pool.end) !== null &&
    Number.isInteger(lenN) &&
    lenN >= 8 &&
    lenN <= 30;
  const dynOk = validAclName(dyn.acl) && dyn.target !== "";
  return (
    <Section title={t("p3.nat")} testId="nat">
      <table className="nl-table" data-testid="nat-sides">
        <tbody>
          {targets.map((tg) => (
            <tr key={tg.key}>
              <td>{tg.label}</td>
              <td>
                <select
                  className="nl-select nl-select--sm"
                  aria-label={`${tg.label} NAT`}
                  data-testid={`nat-side-${tg.label}`}
                  value={l3Of(device.config, tg.key)?.nat ?? ""}
                  onChange={(ev) =>
                    updateConfig(device.id, "history.nat", (c) =>
                      setL3(c, tg.key, (f) => {
                        if (ev.target.value) f.nat = ev.target.value as NatSide;
                        else delete f.nat;
                      }),
                    )
                  }
                >
                  <option value="">—</option>
                  <option value="inside">inside</option>
                  <option value="outside">outside</option>
                </select>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <ul className="nl-list">
        {nat.statics.map((s) => (
          <Row
            key={`${s.local}-${s.global}-${s.localPort ?? ""}`}
            label={t("inspector.remove")}
            onRemove={() =>
              updateConfig(device.id, "history.nat", (c) => {
                c.nat.statics = c.nat.statics.filter((x) => x !== s && !sameStatic(x, s));
              })
            }
          >
            static {s.protocol ? `${s.protocol} ` : ""}
            {s.local}
            {s.localPort ? `:${s.localPort}` : ""} → {s.global}
            {s.globalPort ? `:${s.globalPort}` : ""}
          </Row>
        ))}
        {nat.pools.map((p) => (
          <Row
            key={`pool-${p.name}`}
            label={t("inspector.remove")}
            onRemove={() =>
              updateConfig(device.id, "history.nat", (c) => {
                c.nat.pools = c.nat.pools.filter((x) => x.name !== p.name);
                c.nat.dynamics = c.nat.dynamics.filter((x) => x.pool !== p.name);
              })
            }
          >
            pool {p.name} {p.start}–{p.end} /{p.prefixLength}
          </Row>
        ))}
        {nat.dynamics.map((d) => (
          <Row
            key={`dyn-${d.acl}`}
            label={t("inspector.remove")}
            onRemove={() =>
              updateConfig(device.id, "history.nat", (c) => {
                c.nat.dynamics = c.nat.dynamics.filter((x) => x.acl !== d.acl);
              })
            }
          >
            list {d.acl} → {d.pool ? `pool ${d.pool}` : `interface ${d.interface}`}
            {d.overload ? " overload" : ""}
          </Row>
        ))}
      </ul>
      <form
        className="nl-grid-form"
        onSubmit={(ev) => {
          ev.preventDefault();
          if (!stOk) return;
          updateConfig(device.id, "history.nat", (c) => {
            c.nat.statics = c.nat.statics.filter((x) => x.local !== st.local || x.localPort);
            c.nat.statics.push({ local: st.local, global: st.global });
          });
          setSt({ local: "", global: "" });
        }}
      >
        <Input
          label={t("p3.insideLocal")}
          value={st.local}
          onChange={(v) => setSt({ ...st, local: v })}
          testId="nat-static-local"
        />
        <Input
          label={t("p3.insideGlobal")}
          value={st.global}
          onChange={(v) => setSt({ ...st, global: v })}
          testId="nat-static-global"
        />
        <button type="submit" className="nl-button" disabled={!stOk} data-testid="nat-static-add">
          {t("p3.addStatic")}
        </button>
      </form>
      <form
        className="nl-grid-form"
        onSubmit={(ev) => {
          ev.preventDefault();
          if (!poolOk) return;
          updateConfig(device.id, "history.nat", (c) => {
            c.nat.pools = c.nat.pools.filter((x) => x.name !== pool.name);
            c.nat.pools.push({
              name: pool.name,
              start: pool.start,
              end: pool.end,
              prefixLength: lenN,
            });
          });
          setPool({ name: "", start: "", end: "", len: pool.len });
        }}
      >
        <Input
          label={t("p3.poolName")}
          value={pool.name}
          onChange={(v) => setPool({ ...pool, name: v })}
          testId="nat-pool-name"
        />
        <Input
          label={t("p3.poolStart")}
          value={pool.start}
          onChange={(v) => setPool({ ...pool, start: v })}
          testId="nat-pool-start"
        />
        <Input
          label={t("p3.poolEnd")}
          value={pool.end}
          onChange={(v) => setPool({ ...pool, end: v })}
          testId="nat-pool-end"
        />
        <Input
          label={t("p3.prefixLength")}
          value={pool.len}
          onChange={(v) => setPool({ ...pool, len: v })}
        />
        <button type="submit" className="nl-button" disabled={!poolOk} data-testid="nat-pool-add">
          {t("p3.addPool")}
        </button>
      </form>
      <form
        className="nl-grid-form"
        onSubmit={(ev) => {
          ev.preventDefault();
          if (!dynOk) return;
          updateConfig(device.id, "history.nat", (c) => {
            c.nat.dynamics = c.nat.dynamics.filter((x) => x.acl !== dyn.acl);
            const [kind, id] = [dyn.target.slice(0, 5), dyn.target.slice(5)];
            c.nat.dynamics.push({
              acl: dyn.acl,
              ...(kind === "pool:" ? { pool: id } : { interface: id }),
              overload: dyn.overload,
            });
          });
          setDyn({ ...dyn, acl: "" });
        }}
      >
        <Input
          label={t("p3.aclName")}
          value={dyn.acl}
          onChange={(v) => setDyn({ ...dyn, acl: v })}
          placeholder="1"
          testId="nat-dyn-acl"
        />
        <select
          className="nl-select"
          aria-label={t("p3.natTarget")}
          value={dyn.target}
          data-testid="nat-dyn-target"
          onChange={(ev) => setDyn({ ...dyn, target: ev.target.value })}
        >
          <option value="">{t("p3.natTarget")}</option>
          {nat.pools.map((p) => (
            <option key={p.name} value={`pool:${p.name}`}>
              pool {p.name}
            </option>
          ))}
          {device.ports.map((p) => (
            <option key={p.id} value={`ifce:${p.name}`}>
              interface {p.name}
            </option>
          ))}
        </select>
        <label className="nl-switch">
          <input
            type="checkbox"
            checked={dyn.overload}
            data-testid="nat-dyn-overload"
            onChange={(ev) => setDyn({ ...dyn, overload: ev.target.checked })}
          />
          <span>overload (PAT)</span>
        </label>
        <button type="submit" className="nl-button" disabled={!dynOk} data-testid="nat-dyn-add">
          {t("p3.addDynamic")}
        </button>
      </form>
      {tables && tables.nat.length > 0 ? (
        <table className="nl-table" data-testid="nat-table">
          <thead>
            <tr>
              <th>{t("field.protocol")}</th>
              <th>{t("p3.insideGlobal")}</th>
              <th>{t("p3.insideLocal")}</th>
              <th>{t("p3.outside")}</th>
            </tr>
          </thead>
          <tbody>
            {tables.nat.map((r) => (
              <tr key={`${r.protocol ?? "-"}${r.insideGlobal}${r.insideLocal}${r.outside ?? ""}`}>
                <td>{r.protocol ?? "—"}</td>
                <td>{r.insideGlobal}</td>
                <td>{r.insideLocal}</td>
                <td>{r.outside ?? "—"}</td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : null}
    </Section>
  );
}

function sameStatic(
  a: DeviceConfig["nat"]["statics"][number],
  b: DeviceConfig["nat"]["statics"][number],
): boolean {
  return (
    a.local === b.local &&
    a.global === b.global &&
    a.localPort === b.localPort &&
    a.globalPort === b.globalPort &&
    a.protocol === b.protocol
  );
}
