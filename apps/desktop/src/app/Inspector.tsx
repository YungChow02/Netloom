import { DeviceGlyph, TerminalIcon, TrashIcon } from "@netloom/design-system";
import type { CableKind, Device, Link, StaticRoute } from "@netloom/schema-ts";
import { type FormEvent, useEffect, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import { engineClient } from "../engine/client.ts";
import type { DeviceTables, LinkInfo } from "../engine/types.ts";
import {
  deleteElements,
  renameDevice,
  setCable,
  setPowered,
  updateConfig,
} from "../model/actions.ts";
import { cableForMedia, cablesForMedia } from "../model/catalog.ts";
import {
  formatIpv4,
  lenToMask,
  maskToLen,
  networkOf,
  parseIpv4,
  sameSubnet,
  validateHostAddress,
} from "../model/ipv4.ts";
import { useDocument } from "../store/document.ts";
import { useEditor } from "../store/editor.ts";
import { useSim } from "../store/sim.ts";
import { AccessLists, DynamicRouting, NatSection, SpanningTree } from "./inspector/phase3.tsx";
import { EtherChannel, Ipv6Section, Wireless } from "./inspector/phase5.tsx";
import {
  DhcpPools,
  DnsRecords,
  HttpPages,
  Subinterfaces,
  SwitchL3,
  SwitchVlans,
} from "./inspector/sections.tsx";

const HOSTNAME_RE = /^[A-Za-z][A-Za-z0-9-]{0,62}$/;

function Field(props: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  error?: string | null;
  placeholder?: string;
  mono?: boolean;
  testId?: string;
}) {
  const id = useId();
  return (
    <label className="nl-field" htmlFor={id}>
      <span className="nl-field__label">{props.label}</span>
      <input
        id={id}
        className="nl-input"
        data-mono={props.mono}
        data-testid={props.testId}
        value={props.value}
        placeholder={props.placeholder}
        aria-invalid={!!props.error}
        spellCheck={false}
        onChange={(e) => props.onChange(e.target.value)}
      />
      {props.error ? <span className="nl-field__error">{props.error}</span> : null}
    </label>
  );
}

/** Tablas del motor, refrescadas cada segundo mientras el panel está abierto. */
function useTables(deviceId: string): DeviceTables | null {
  const [tables, setTables] = useState<DeviceTables | null>(null);
  useEffect(() => {
    let alive = true;
    const load = () => {
      engineClient()
        ?.request({ t: "tables", device: deviceId })
        .then((r) => {
          if (alive) setTables(r.tables);
        })
        .catch(() => {});
    };
    load();
    const timer = setInterval(load, 1000);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [deviceId]);
  return tables;
}

function NameField({ device }: { device: Device }) {
  const { t } = useTranslation();
  const [value, setValue] = useState(device.name);
  useEffect(() => setValue(device.name), [device.name]);
  const valid = HOSTNAME_RE.test(value);
  const commit = () => {
    if (valid && value !== device.name) renameDevice(device.id, value);
    else if (!valid) setValue(device.name);
  };
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        commit();
      }}
    >
      <Field
        label={t("inspector.name")}
        value={value}
        onChange={setValue}
        error={valid ? null : t("inspector.errors.hostname")}
        testId="device-name"
      />
      <input type="submit" hidden />
    </form>
  );
}

/** Interfaz que usa un equipo final: la de radio si se une a una red inalámbrica. */
function hostPort(device: Device): string {
  const radio = device.ports.find((p) => p.media === "wireless");
  if (radio && device.config.wireless) return radio.id;
  return device.ports[0]?.id ?? "eth0";
}

function HostIpForm({ device }: { device: Device }) {
  const { t } = useTranslation();
  const port = hostPort(device);
  const cfg = device.config.interfaces[port]?.ipv4;
  const dhcp = cfg?.mode === "dhcp";
  const initial = {
    ip: cfg?.mode === "static" ? cfg.address : "",
    mask: cfg?.mode === "static" ? formatIpv4(lenToMask(cfg.prefixLength)) : "255.255.255.0",
    gw: device.config.defaultGateway ?? "",
    dns: device.config.dnsServer ?? "",
  };
  const [form, setForm] = useState(initial);
  const [touched, setTouched] = useState(false);
  const key = `${port}|${initial.ip}|${initial.mask}|${initial.gw}|${initial.dns}`;
  // biome-ignore lint/correctness/useExhaustiveDependencies: se reinicia solo cuando cambia la configuración guardada.
  useEffect(() => {
    setForm(initial);
    setTouched(false);
  }, [key]);
  const tables = useTables(device.id);
  const live = tables?.interfaces.find((i) => i.name === port);

  const v = form.ip.trim() ? validateHostAddress(form.ip, form.mask) : null;
  let gwError: string | null = null;
  const gw = form.gw.trim();
  if (gw) {
    const g = parseIpv4(gw);
    if (g === null) gwError = t("inspector.errors.bad-ip");
    else if (v?.ok && !sameSubnet(g, v.ip, v.len)) gwError = t("inspector.errors.gw-subnet");
    else if (v?.ok && g === v.ip) gwError = t("inspector.errors.gw-self");
  }
  const dns = form.dns.trim();
  const dnsError = dns && parseIpv4(dns) === null ? t("inspector.errors.bad-ip") : null;
  const ipError = v && !v.ok ? t(`inspector.errors.${v.error}`) : null;
  const canApply = touched && (dhcp ? !dnsError : !ipError && !gwError && !dnsError);

  const setMode = (mode: "static" | "dhcp") =>
    updateConfig(device.id, mode === "dhcp" ? "history.dhcpOn" : "history.dhcpOff", (c) => {
      const iface = c.interfaces[port] ?? { shutdown: false };
      if (mode === "dhcp") iface.ipv4 = { mode: "dhcp" };
      else delete iface.ipv4;
      c.interfaces[port] = iface;
    });

  const apply = (e: FormEvent) => {
    e.preventDefault();
    if (!canApply) return;
    updateConfig(device.id, "history.ip", (c) => {
      if (!dhcp) {
        const iface = c.interfaces[port] ?? { shutdown: false };
        if (v?.ok) iface.ipv4 = { mode: "static", address: formatIpv4(v.ip), prefixLength: v.len };
        else delete iface.ipv4;
        c.interfaces[port] = iface;
        if (gw) c.defaultGateway = gw;
        else delete c.defaultGateway;
      }
      if (dns) c.dnsServer = dns;
      else delete c.dnsServer;
    });
    setTouched(false);
  };
  const set = (k: keyof typeof form) => (val: string) => {
    setForm((f) => ({ ...f, [k]: val }));
    setTouched(true);
  };

  return (
    <form className="nl-inspector__section" onSubmit={apply} aria-label={t("inspector.ipConfig")}>
      <h3 className="nl-inspector__h">{t("inspector.ipConfig")}</h3>
      {device.ports.length > 1 ? (
        <p className="nl-inspector__muted" data-testid="ip-port">
          {t("p5.ipOn", { port: device.ports.find((p) => p.id === port)?.name ?? port })}
        </p>
      ) : null}
      <fieldset className="nl-segmented nl-inspector__mode">
        <legend className="nl-sr-only">{t("inspector.ipMode")}</legend>
        {(["static", "dhcp"] as const).map((m) => (
          <label key={m} className="nl-button nl-segmented__option nl-segmented__text">
            <input
              type="radio"
              name={`ipmode-${device.id}`}
              checked={(m === "dhcp") === dhcp}
              data-testid={`ip-mode-${m}`}
              onChange={() => setMode(m)}
            />
            {t(`inspector.mode_${m}`)}
          </label>
        ))}
      </fieldset>
      {dhcp ? (
        <dl className="nl-kv" data-testid="dhcp-status">
          <dt>{t("inspector.ip")}</dt>
          <dd>{live?.ip ? `${live.ip}/${live.prefixLen ?? ""}` : t("inspector.waitingDhcp")}</dd>
          <dt>{t("inspector.gateway")}</dt>
          <dd>{tables?.gateway ?? "—"}</dd>
          <dt>{t("inspector.dns")}</dt>
          <dd>{tables?.dns ?? "—"}</dd>
        </dl>
      ) : (
        <>
          <Field
            label={t("inspector.ip")}
            value={form.ip}
            onChange={set("ip")}
            error={ipError}
            placeholder="192.168.1.10"
            mono
            testId="ip"
          />
          <Field
            label={t("inspector.mask")}
            value={form.mask}
            onChange={set("mask")}
            mono
            testId="mask"
          />
          <Field
            label={t("inspector.gateway")}
            value={form.gw}
            onChange={set("gw")}
            error={gwError}
            placeholder="192.168.1.1"
            mono
            testId="gateway"
          />
        </>
      )}
      <Field
        label={t("inspector.dns")}
        value={form.dns}
        onChange={set("dns")}
        error={dnsError}
        placeholder={dhcp ? t("inspector.fromDhcp") : "192.168.1.53"}
        mono
        testId="dns"
      />
      <button type="submit" className="nl-button" data-variant="primary" disabled={!canApply}>
        {t("inspector.apply")}
      </button>
    </form>
  );
}

function portLinks(deviceId: string, links: Record<string, Link>): Map<string, string> {
  const m = new Map<string, string>();
  for (const l of Object.values(links)) {
    if (l.a.device === deviceId) m.set(l.a.port, l.id);
    if (l.b.device === deviceId) m.set(l.b.port, l.id);
  }
  return m;
}

function StateDot({ info }: { info: LinkInfo | undefined }) {
  const { t } = useTranslation();
  const state = info?.state ?? "none";
  return (
    <span
      role="img"
      className="nl-dot"
      data-state={state}
      title={t(`link.state.${state}`)}
      aria-label={t(`link.state.${state}`)}
    />
  );
}

function RouterInterface({ device, portId }: { device: Device; portId: string }) {
  const { t } = useTranslation();
  const cfg = device.config.interfaces[portId];
  const ipv4 = cfg?.ipv4;
  const initIp = ipv4?.mode === "static" ? ipv4.address : "";
  const initMask =
    ipv4?.mode === "static" ? formatIpv4(lenToMask(ipv4.prefixLength)) : "255.255.255.0";
  const [ip, setIp] = useState(initIp);
  const [mask, setMask] = useState(initMask);
  useEffect(() => {
    setIp(initIp);
    setMask(initMask);
  }, [initIp, initMask]);
  const shutdown = cfg?.shutdown ?? true;
  const v = ip.trim() ? validateHostAddress(ip, mask) : null;
  let error = v && !v.ok ? t(`inspector.errors.${v.error}`) : null;
  if (v?.ok) {
    for (const [other, oc] of Object.entries(device.config.interfaces)) {
      if (other === portId || oc.ipv4?.mode !== "static") continue;
      const o = parseIpv4(oc.ipv4.address);
      if (o !== null && (sameSubnet(o, v.ip, v.len) || sameSubnet(o, v.ip, oc.ipv4.prefixLength))) {
        error = t("inspector.errors.overlap", { port: other });
      }
    }
  }
  const dirty = ip !== initIp || mask !== initMask;
  const links = useDocument((s) => s.doc.links);
  const linkId = portLinks(device.id, links).get(portId);
  const info = useSim((s) => (linkId ? s.links[linkId] : undefined));

  return (
    <form
      className="nl-iface"
      onSubmit={(e) => {
        e.preventDefault();
        if (error || !dirty) return;
        updateConfig(device.id, "history.ip", (c) => {
          const iface = c.interfaces[portId] ?? { shutdown: true };
          if (v?.ok)
            iface.ipv4 = { mode: "static", address: formatIpv4(v.ip), prefixLength: v.len };
          else delete iface.ipv4;
          c.interfaces[portId] = iface;
        });
      }}
    >
      <div className="nl-iface__head">
        <StateDot info={info} />
        <code className="nl-iface__name">{portId}</code>
        <label className="nl-switch">
          <input
            type="checkbox"
            checked={!shutdown}
            data-testid={`iface-enabled-${portId}`}
            onChange={(e) =>
              updateConfig(
                device.id,
                e.target.checked ? "history.ifaceUp" : "history.ifaceDown",
                (c) => {
                  const iface = c.interfaces[portId] ?? { shutdown: true };
                  iface.shutdown = !e.target.checked;
                  c.interfaces[portId] = iface;
                },
              )
            }
          />
          <span>{t("inspector.enabled")}</span>
        </label>
      </div>
      <div className="nl-iface__row">
        <input
          className="nl-input"
          data-mono
          aria-label={`${portId} ${t("inspector.ip")}`}
          data-testid={`iface-ip-${portId}`}
          placeholder={t("inspector.unassigned")}
          value={ip}
          onChange={(e) => setIp(e.target.value)}
          aria-invalid={!!error}
          spellCheck={false}
        />
        <input
          className="nl-input"
          data-mono
          aria-label={`${portId} ${t("inspector.mask")}`}
          data-testid={`iface-mask-${portId}`}
          value={mask}
          onChange={(e) => setMask(e.target.value)}
          spellCheck={false}
        />
        <button type="submit" className="nl-button" disabled={!dirty || !!error}>
          {t("inspector.apply")}
        </button>
      </div>
      {error ? <span className="nl-field__error">{error}</span> : null}
    </form>
  );
}

function StaticRoutes({ device }: { device: Device }) {
  const { t } = useTranslation();
  const [net, setNet] = useState("");
  const [mask, setMask] = useState("255.255.255.0");
  const [nh, setNh] = useState("");
  const n = parseIpv4(net);
  const len = maskToLen(mask);
  const hop = parseIpv4(nh);
  let error: string | null = null;
  if (net && n === null) error = t("inspector.errors.bad-ip");
  else if (len === null) error = t("inspector.errors.bad-mask");
  else if (n !== null && networkOf(n, len) !== n) error = t("inspector.errors.not-network");
  else if (nh && hop === null) error = t("inspector.errors.bad-ip");
  const ready = n !== null && len !== null && hop !== null && !error;

  const remove = (r: StaticRoute) =>
    updateConfig(device.id, "history.routeDel", (c) => {
      c.staticRoutes = c.staticRoutes.filter(
        (x) => !(x.prefix === r.prefix && x.nextHop === r.nextHop && x.exitPort === r.exitPort),
      );
    });

  return (
    <section className="nl-inspector__section" aria-label={t("inspector.routes")}>
      <h3 className="nl-inspector__h">{t("inspector.routes")}</h3>
      {device.config.staticRoutes.length === 0 ? (
        <p className="nl-inspector__muted">{t("inspector.noRoutes")}</p>
      ) : (
        <ul className="nl-list">
          {device.config.staticRoutes.map((r) => (
            <li key={`${r.prefix}-${r.nextHop ?? r.exitPort}`} className="nl-list__row">
              <code>
                {r.prefix} → {r.nextHop ?? r.exitPort}
              </code>
              <button
                type="button"
                className="nl-button"
                data-variant="ghost"
                data-size="icon"
                aria-label={t("inspector.removeRoute")}
                onClick={() => remove(r)}
              >
                <TrashIcon size={14} />
              </button>
            </li>
          ))}
        </ul>
      )}
      <form
        className="nl-route-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (!ready || n === null || len === null || hop === null) return;
          const prefix = `${formatIpv4(n)}/${len}`;
          updateConfig(device.id, "history.routeAdd", (c) => {
            if (!c.staticRoutes.some((r) => r.prefix === prefix && r.nextHop === formatIpv4(hop))) {
              c.staticRoutes.push({ prefix, nextHop: formatIpv4(hop) });
            }
          });
          setNet("");
          setNh("");
        }}
      >
        <input
          className="nl-input"
          data-mono
          aria-label={t("inspector.network")}
          placeholder={t("inspector.network")}
          value={net}
          onChange={(e) => setNet(e.target.value)}
          spellCheck={false}
        />
        <input
          className="nl-input"
          data-mono
          aria-label={t("inspector.mask")}
          value={mask}
          onChange={(e) => setMask(e.target.value)}
          spellCheck={false}
        />
        <input
          className="nl-input"
          data-mono
          aria-label={t("inspector.nextHop")}
          placeholder={t("inspector.nextHop")}
          value={nh}
          onChange={(e) => setNh(e.target.value)}
          spellCheck={false}
        />
        <button type="submit" className="nl-button" disabled={!ready}>
          {t("inspector.addRoute")}
        </button>
      </form>
      {error ? <span className="nl-field__error">{error}</span> : null}
    </section>
  );
}

function Tables({ device, tables }: { device: Device; tables: DeviceTables | null }) {
  const { t } = useTranslation();
  if (!tables) return null;
  const isSwitch = device.kind.startsWith("switch");
  return (
    <section className="nl-inspector__section" aria-label={t("inspector.tables")}>
      {isSwitch ? (
        <>
          <h3 className="nl-inspector__h">{t("inspector.macTable")}</h3>
          {tables.macTable.length === 0 ? (
            <p className="nl-inspector__muted">{t("inspector.empty")}</p>
          ) : (
            <table className="nl-table" data-testid="mac-table">
              <thead>
                <tr>
                  <th>VLAN</th>
                  <th>MAC</th>
                  <th>{t("inspector.port")}</th>
                </tr>
              </thead>
              <tbody>
                {tables.macTable.map((r) => (
                  <tr key={`${r.vlan}-${r.mac}`}>
                    <td>{r.vlan}</td>
                    <td>{r.mac}</td>
                    <td>{r.port}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </>
      ) : (
        <>
          <h3 className="nl-inspector__h">{t("inspector.arpTable")}</h3>
          {tables.arp.length === 0 ? (
            <p className="nl-inspector__muted">{t("inspector.empty")}</p>
          ) : (
            <table className="nl-table" data-testid="arp-table">
              <thead>
                <tr>
                  <th>IP</th>
                  <th>MAC</th>
                </tr>
              </thead>
              <tbody>
                {tables.arp.map((r) => (
                  <tr key={r.ip}>
                    <td>{r.ip}</td>
                    <td>{r.mac}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </>
      )}
      {device.kind === "router" || device.kind === "switch-l3" ? (
        <>
          <h3 className="nl-inspector__h">{t("inspector.routingTable")}</h3>
          {tables.routes.length === 0 ? (
            <p className="nl-inspector__muted">{t("inspector.empty")}</p>
          ) : (
            <table className="nl-table" data-testid="route-table">
              <tbody>
                {tables.routes.map((r) => (
                  <tr key={`${r.code}${r.prefix}${r.nextHop ?? r.port}`}>
                    <td>{r.code}</td>
                    <td>{r.prefix}</td>
                    <td>{r.distance !== undefined ? `[${r.distance}/${r.metric ?? 0}]` : ""}</td>
                    <td>{r.nextHop ?? r.port}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </>
      ) : null}
      {tables.leases.length > 0 ? (
        <>
          <h3 className="nl-inspector__h">{t("inspector.leases")}</h3>
          <table className="nl-table" data-testid="lease-table">
            <thead>
              <tr>
                <th>IP</th>
                <th>MAC</th>
                <th>{t("inspector.pool")}</th>
              </tr>
            </thead>
            <tbody>
              {tables.leases.map((r) => (
                <tr key={r.ip}>
                  <td>{r.ip}</td>
                  <td>{r.mac}</td>
                  <td>{r.pool}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      ) : null}
    </section>
  );
}

function SwitchPorts({ device }: { device: Device }) {
  const { t } = useTranslation();
  const links = useDocument((s) => s.doc.links);
  const states = useSim((s) => s.links);
  const map = portLinks(device.id, links);
  return (
    <section className="nl-inspector__section" aria-label={t("inspector.ports")}>
      <h3 className="nl-inspector__h">{t("inspector.ports")}</h3>
      <ul className="nl-portgrid">
        {device.ports.map((p) => {
          const lid = map.get(p.id);
          return (
            <li key={p.id} className="nl-portgrid__item" data-linked={!!lid}>
              <StateDot info={lid ? states[lid] : undefined} />
              <code>{p.name}</code>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function DevicePanel({ device }: { device: Device }) {
  const { t } = useTranslation();
  const openConsole = useEditor((s) => s.openConsole);
  const tables = useTables(device.id);
  const routing = device.kind === "router" || device.kind === "switch-l3";
  return (
    <>
      <header className="nl-inspector__header">
        <span className="nl-inspector__glyph">
          <DeviceGlyph kind={device.kind} size={22} />
        </span>
        <div>
          <p className="nl-inspector__title">{device.name}</p>
          <p className="nl-inspector__muted">
            {t(`device.kind.${device.kind}` as "device.kind.pc")} · {device.model}
          </p>
        </div>
      </header>
      <div className="nl-inspector__section">
        <NameField device={device} />
        <div className="nl-inspector__actions">
          <button
            type="button"
            className="nl-button"
            onClick={() => openConsole(device.id)}
            data-testid="open-console"
          >
            <TerminalIcon size={16} />
            {t("inspector.openConsole")}
          </button>
          <label className="nl-switch">
            <input
              type="checkbox"
              checked={device.powered}
              onChange={(e) => setPowered(device.id, e.target.checked)}
            />
            <span>{t("inspector.powered")}</span>
          </label>
        </div>
      </div>
      {device.kind === "pc" || device.kind === "laptop" || device.kind === "server" ? (
        <HostIpForm device={device} />
      ) : null}
      <Wireless device={device} tables={tables} />
      <Ipv6Section device={device} tables={tables} />
      {device.kind === "server" ? (
        <>
          <DhcpPools device={device} />
          <DnsRecords device={device} />
          <HttpPages device={device} />
        </>
      ) : null}
      {device.kind === "router" ? (
        <>
          <section className="nl-inspector__section" aria-label={t("inspector.interfaces")}>
            <h3 className="nl-inspector__h">{t("inspector.interfaces")}</h3>
            {device.ports.map((p) => (
              <RouterInterface key={p.id} device={device} portId={p.id} />
            ))}
          </section>
          <Subinterfaces device={device} />
          <StaticRoutes device={device} />
          <DhcpPools device={device} />
          <NatSection device={device} tables={tables} />
        </>
      ) : null}
      {device.kind.startsWith("switch") ? (
        <>
          <SwitchPorts device={device} />
          <SwitchVlans device={device} />
          <SwitchL3 device={device} />
          {device.kind === "switch-l3" ? <StaticRoutes device={device} /> : null}
          <SpanningTree device={device} tables={tables} />
          <EtherChannel device={device} tables={tables} />
        </>
      ) : null}
      {routing ? (
        <>
          <DynamicRouting device={device} tables={tables} />
          <AccessLists device={device} tables={tables} />
        </>
      ) : null}
      <Tables device={device} tables={tables} />
    </>
  );
}

function LinkPanel({ link }: { link: Link }) {
  const { t } = useTranslation();
  const devices = useDocument((s) => s.doc.devices);
  const info = useSim((s) => s.links[link.id]);
  const a = devices[link.a.device];
  const b = devices[link.b.device];
  const media = a?.ports.find((p) => p.id === link.a.port)?.media ?? "copper";
  const recommended = a && b ? cableForMedia(media, a.kind, b.kind) : null;
  const cables = cablesForMedia(media);
  const state = info?.state ?? "down";
  return (
    <>
      <header className="nl-inspector__header">
        <StateDot info={info} />
        <div>
          <p className="nl-inspector__title">{t("inspector.link")}</p>
          <p className="nl-inspector__muted">
            {a?.name} {link.a.port} ↔ {b?.name} {link.b.port}
          </p>
        </div>
      </header>
      <section className="nl-inspector__section">
        <p data-testid="link-state">
          {t(`link.state.${state}`)}
          {info?.reason ? ` — ${t(`link.reason.${info.reason}`)}` : ""}
        </p>
        <label className="nl-field">
          <span className="nl-field__label">{t("inspector.cable")}</span>
          <select
            className="nl-select"
            value={link.cable}
            onChange={(e) => setCable(link.id, e.target.value as CableKind)}
            data-testid="cable-select"
          >
            {cables.map((c) => (
              <option key={c} value={c}>
                {t(`cable.${c}`)}
                {c === recommended ? ` (${t("inspector.recommended")})` : ""}
              </option>
            ))}
          </select>
        </label>
        <button
          type="button"
          className="nl-button"
          data-variant="danger"
          onClick={() => deleteElements([], [link.id])}
        >
          <TrashIcon size={16} />
          {t("inspector.deleteLink")}
        </button>
      </section>
    </>
  );
}

export function Inspector() {
  const { t } = useTranslation();
  const selection = useEditor((s) => s.selection);
  const selectedLink = useEditor((s) => s.selectedLink);
  const device = useDocument((s) =>
    selection.length === 1 ? s.doc.devices[selection[0] ?? ""] : undefined,
  );
  const link = useDocument((s) => (selectedLink ? s.doc.links[selectedLink] : undefined));

  let body: React.ReactNode;
  if (device) body = <DevicePanel key={device.id} device={device} />;
  else if (link) body = <LinkPanel link={link} />;
  else if (selection.length > 1) {
    body = (
      <div className="nl-inspector__section">
        <p className="nl-inspector__title">{t("inspector.multi", { count: selection.length })}</p>
        <button
          type="button"
          className="nl-button"
          data-variant="danger"
          onClick={() => deleteElements(selection, [])}
        >
          <TrashIcon size={16} />
          {t("inspector.deleteSelection")}
        </button>
      </div>
    );
  } else {
    body = <p className="nl-inspector__muted nl-inspector__section">{t("inspector.nothing")}</p>;
  }

  return (
    <aside className="nl-inspector" aria-label={t("inspector.label")} data-testid="inspector">
      {body}
    </aside>
  );
}
