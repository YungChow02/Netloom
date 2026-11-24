/**
 * Secciones del inspector de la Fase 5: IPv6 (direcciones, SLAAC, rutas, OSPFv3),
 * EtherChannel e inalámbrico.
 */
import type { ChannelMode, Device, Ipv6Config, WirelessSecurity } from "@netloom/schema-ts";
import { type FormEvent, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { DeviceTables, RouteRow } from "../../engine/types.ts";
import { updateConfig } from "../../model/actions.ts";
import { parseIpv4 } from "../../model/ipv4.ts";
import { parseIpv6, parseIpv6Cidr } from "../../model/ipv6.ts";
import { Input, Row, Section } from "./sections.tsx";

const isRouter = (d: Device) => d.kind === "router";
const isHost = (d: Device) => d.kind === "pc" || d.kind === "laptop" || d.kind === "server";

/** Interfaces que pueden tener IPv6: las de cable de routers y equipos finales. */
function v6Ports(d: Device): string[] {
  return d.ports
    .filter((p) => p.media !== "serial" || isRouter(d))
    .filter((p) => p.media !== "wireless" || isHost(d))
    .map((p) => p.id);
}

function Routes6({ rows }: { rows: RouteRow[] }) {
  const { t } = useTranslation();
  if (rows.length === 0) return <p className="nl-inspector__muted">{t("inspector.empty")}</p>;
  return (
    <table className="nl-table" data-testid="route6-table">
      <tbody>
        {rows.map((r) => (
          <tr key={`${r.code}${r.prefix}${r.nextHop ?? r.port}`}>
            <td>{r.code}</td>
            <td>{r.prefix}</td>
            <td>{r.distance !== undefined ? `[${r.distance}/${r.metric ?? 0}]` : ""}</td>
            <td>{r.nextHop ? `${r.nextHop} (${r.port ?? ""})` : r.port}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Configuración IPv6 de una interfaz. */
function Iface6({
  device,
  port,
  tables,
}: {
  device: Device;
  port: string;
  tables: DeviceTables | null;
}) {
  const { t } = useTranslation();
  const cfg: Ipv6Config | undefined = device.config.interfaces[port]?.ipv6;
  const [addr, setAddr] = useState("");
  const [eui, setEui] = useState(false);
  const parsed = addr.trim() ? parseIpv6Cidr(addr) : null;
  const euiBad = parsed?.ok === true && eui && parsed.len !== 64;
  const error =
    parsed && !parsed.ok ? t(`p5.errors.${parsed.error}`) : euiBad ? t("p5.errors.eui64") : null;
  const live = tables?.ipv6.find((i) => i.name === port);
  const edit = (recipe: (c: Ipv6Config) => void) =>
    updateConfig(device.id, "history.ipv6", (c) => {
      const iface = c.interfaces[port] ?? { shutdown: !isHost(device) };
      iface.ipv6 ??= { addresses: [], autoconfig: false };
      recipe(iface.ipv6);
      c.interfaces[port] = iface;
    });
  const add = (e: FormEvent) => {
    e.preventDefault();
    if (!parsed?.ok || euiBad) return;
    edit((v) => {
      v.addresses = v.addresses.filter((a) => a.address !== parsed.address);
      v.addresses.push({ address: parsed.address, prefixLength: parsed.len, eui64: eui });
    });
    setAddr("");
  };
  return (
    <li className="nl-inspector__iface" data-testid={`ipv6-${port}`}>
      <label className="nl-switch">
        <input
          type="checkbox"
          checked={!!cfg}
          data-testid={`ipv6-on-${port}`}
          onChange={(e) =>
            updateConfig(device.id, "history.ipv6", (c) => {
              const iface = c.interfaces[port] ?? { shutdown: !isHost(device) };
              if (e.target.checked) iface.ipv6 = { addresses: [], autoconfig: isHost(device) };
              else delete iface.ipv6;
              c.interfaces[port] = iface;
            })
          }
        />
        <code>{device.ports.find((p) => p.id === port)?.name ?? port}</code>
      </label>
      {cfg ? (
        <>
          <ul className="nl-list">
            {cfg.addresses.map((a) => (
              <Row
                key={a.address}
                label={t("inspector.remove")}
                onRemove={() =>
                  edit((v) => {
                    v.addresses = v.addresses.filter((x) => x.address !== a.address);
                  })
                }
              >
                {a.address}/{a.prefixLength}
                {a.eui64 ? " eui-64" : ""}
              </Row>
            ))}
          </ul>
          <form className="nl-grid-form" onSubmit={add}>
            <Input
              label={t("p5.address6")}
              value={addr}
              onChange={setAddr}
              placeholder="2001:db8:1::1/64"
              invalid={!!error}
              testId={`ipv6-addr-${port}`}
            />
            <label className="nl-switch">
              <input type="checkbox" checked={eui} onChange={(e) => setEui(e.target.checked)} />
              <span>EUI-64</span>
            </label>
            <button
              type="submit"
              className="nl-button"
              disabled={!parsed?.ok || euiBad}
              data-testid={`ipv6-add-${port}`}
            >
              {t("p5.addAddress")}
            </button>
          </form>
          {error ? <p className="nl-field__error">{error}</p> : null}
          <label className="nl-switch">
            <input
              type="checkbox"
              checked={cfg.autoconfig}
              data-testid={`ipv6-slaac-${port}`}
              onChange={(e) =>
                edit((v) => {
                  v.autoconfig = e.target.checked;
                })
              }
            />
            <span>{t("p5.slaac")}</span>
          </label>
          {isRouter(device) && device.config.ospfv3 ? (
            <label className="nl-field">
              <span className="nl-field__label">{t("p5.ospfArea")}</span>
              <input
                className="nl-input"
                data-mono
                type="number"
                min={0}
                value={cfg.ospfArea ?? ""}
                placeholder={t("p5.noArea")}
                data-testid={`ipv6-area-${port}`}
                onChange={(e) =>
                  edit((v) => {
                    if (e.target.value === "") delete v.ospfArea;
                    else v.ospfArea = Math.max(0, Math.floor(Number(e.target.value) || 0));
                  })
                }
              />
            </label>
          ) : null}
          {live && live.addresses.length > 0 ? (
            <ul className="nl-inspector__muted nl-plain">
              {live.addresses.map((a) => (
                <li key={a.address}>
                  <code>
                    {a.address}/{a.prefixLen}
                  </code>{" "}
                  ({t(`p5.origin.${a.origin}`)})
                </li>
              ))}
            </ul>
          ) : null}
        </>
      ) : null}
    </li>
  );
}

function Gateway6({ device, tables }: { device: Device; tables: DeviceTables | null }) {
  const { t } = useTranslation();
  const saved = device.config.ipv6Gateway ?? "";
  const [gw, setGw] = useState(saved);
  useEffect(() => setGw(saved), [saved]);
  const ok = gw.trim() === "" || parseIpv6(gw) !== null;
  return (
    <form
      className="nl-grid-form"
      onSubmit={(e) => {
        e.preventDefault();
        if (!ok) return;
        updateConfig(device.id, "history.ipv6", (c) => {
          if (gw.trim()) c.ipv6Gateway = gw.trim().toLowerCase();
          else delete c.ipv6Gateway;
        });
      }}
    >
      <Input
        label={t("p5.gateway6")}
        value={gw}
        onChange={setGw}
        placeholder={tables?.gateway6 ?? t("p5.fromRa")}
        invalid={!ok}
        testId="ipv6-gateway"
      />
      <button type="submit" className="nl-button" disabled={!ok || gw === saved}>
        {t("inspector.apply")}
      </button>
    </form>
  );
}

function Ospfv3({ device, tables }: { device: Device; tables: DeviceTables | null }) {
  const { t } = useTranslation();
  const o = device.config.ospfv3;
  const saved = o?.routerId ?? "";
  const [rid, setRid] = useState(saved);
  useEffect(() => setRid(saved), [saved]);
  const ridOk = rid === "" || parseIpv4(rid) !== null;
  const live = tables?.ospf3;
  return (
    <>
      <label className="nl-switch">
        <input
          type="checkbox"
          checked={!!o}
          data-testid="ospfv3-enabled"
          onChange={(e) =>
            updateConfig(device.id, "history.ipv6", (c) => {
              if (e.target.checked) c.ospfv3 = { processId: 1, passiveInterfaces: [] };
              else delete c.ospfv3;
            })
          }
        />
        <span>{t("p5.ospfv3Enabled")}</span>
      </label>
      {o ? (
        <form
          className="nl-grid-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (!ridOk) return;
            updateConfig(device.id, "history.ipv6", (c) => {
              if (!c.ospfv3) return;
              if (rid) c.ospfv3.routerId = rid;
              else delete c.ospfv3.routerId;
            });
          }}
        >
          <Input
            label={t("p3.routerId")}
            value={rid}
            onChange={setRid}
            placeholder={live?.routerId ?? "1.1.1.1"}
            invalid={!ridOk}
            testId="ospfv3-rid"
          />
          <button type="submit" className="nl-button" disabled={!ridOk || rid === saved}>
            {t("inspector.apply")}
          </button>
        </form>
      ) : null}
      {o && live ? (
        <p className="nl-inspector__muted" data-testid="ospfv3-status">
          {t("p5.neighborsFull", {
            count: live.neighbors.filter((n) => n.state === "full").length,
          })}
          {live.abr ? ` · ${t("p5.abr")}` : ""}
        </p>
      ) : null}
    </>
  );
}

/** IPv6 de routers y equipos finales. */
export function Ipv6Section({ device, tables }: { device: Device; tables: DeviceTables | null }) {
  const { t } = useTranslation();
  if (!isRouter(device) && !isHost(device)) return null;
  return (
    <Section title={t("p5.ipv6")} testId="ipv6-section">
      {isRouter(device) ? (
        <>
          <label className="nl-switch">
            <input
              type="checkbox"
              checked={device.config.ipv6Routing}
              data-testid="ipv6-routing"
              onChange={(e) =>
                updateConfig(device.id, "history.ipv6", (c) => {
                  c.ipv6Routing = e.target.checked;
                })
              }
            />
            <span>{t("p5.ipv6Routing")}</span>
          </label>
          <Ospfv3 device={device} tables={tables} />
        </>
      ) : null}
      <ul className="nl-plain">
        {v6Ports(device).map((p) => (
          <Iface6 key={p} device={device} port={p} tables={tables} />
        ))}
      </ul>
      {isHost(device) ? <Gateway6 device={device} tables={tables} /> : null}
      {isRouter(device) && tables ? (
        <>
          <h4 className="nl-inspector__h">{t("p5.routes6")}</h4>
          <Routes6 rows={tables.routes6} />
        </>
      ) : null}
    </Section>
  );
}

const MODES: ChannelMode[] = ["active", "passive", "on"];

/** EtherChannel de un switch: grupos por puerto y su estado. */
export function EtherChannel({ device, tables }: { device: Device; tables: DeviceTables | null }) {
  const { t } = useTranslation();
  const [f, setF] = useState({ ports: "", group: "1", mode: "active" as ChannelMode });
  const groups = new Map<number, { mode: ChannelMode; ports: string[] }>();
  for (const p of device.ports) {
    const g = device.config.interfaces[p.id]?.channelGroup;
    if (!g) continue;
    const cur = groups.get(g.group) ?? { mode: g.mode, ports: [] };
    cur.ports.push(p.name);
    groups.set(g.group, cur);
  }
  const wanted = f.ports
    .split(/[\s,]+/)
    .filter(Boolean)
    .map((w) => device.ports.find((p) => p.name.toLowerCase() === w.toLowerCase()));
  const group = Number(f.group);
  const ok =
    wanted.length > 0 &&
    wanted.every((p) => p && p.media !== "wireless") &&
    Number.isInteger(group) &&
    group >= 1 &&
    group <= 64;
  const add = (e: FormEvent) => {
    e.preventDefault();
    if (!ok) return;
    updateConfig(device.id, "history.channel", (c) => {
      for (const p of wanted) {
        if (!p) continue;
        const iface = c.interfaces[p.id] ?? { shutdown: false };
        iface.channelGroup = { group, mode: f.mode };
        c.interfaces[p.id] = iface;
      }
    });
    setF({ ...f, ports: "" });
  };
  return (
    <Section title={t("p5.etherchannel")} testId="etherchannel-section">
      <ul className="nl-list">
        {[...groups].map(([g, info]) => {
          const live = tables?.channels.find((c) => c.group === g);
          return (
            <Row
              key={g}
              label={t("inspector.remove")}
              onRemove={() =>
                updateConfig(device.id, "history.channel", (c) => {
                  for (const iface of Object.values(c.interfaces)) {
                    if (iface.channelGroup?.group === g) delete iface.channelGroup;
                  }
                })
              }
            >
              Po{g} {info.mode}:{" "}
              {live
                ? live.ports.map((p) => `${p.port}(${p.flag})`).join(" ")
                : info.ports.join(" ")}
              {live ? ` · ${live.up ? t("p5.channelUp") : t("p5.channelDown")}` : ""}
            </Row>
          );
        })}
      </ul>
      <form className="nl-grid-form" onSubmit={add}>
        <Input
          label={t("p5.channelPorts")}
          value={f.ports}
          onChange={(v) => setF({ ...f, ports: v })}
          placeholder="f0/1, f0/2"
          testId="channel-ports"
        />
        <Input
          label={t("p5.group")}
          value={f.group}
          onChange={(v) => setF({ ...f, group: v })}
          testId="channel-group"
        />
        <select
          className="nl-select"
          aria-label={t("p5.mode")}
          value={f.mode}
          data-testid="channel-mode"
          onChange={(e) => setF({ ...f, mode: e.target.value as ChannelMode })}
        >
          {MODES.map((m) => (
            <option key={m} value={m}>
              {t(`p5.channelMode.${m}`)}
            </option>
          ))}
        </select>
        <button type="submit" className="nl-button" disabled={!ok} data-testid="channel-add">
          {t("p5.addChannel")}
        </button>
      </form>
      <p className="nl-inspector__muted">{t("p5.channelFlags")}</p>
    </Section>
  );
}

/** Red inalámbrica: la que emite un punto de acceso o a la que se une un portátil. */
export function Wireless({ device, tables }: { device: Device; tables: DeviceTables | null }) {
  const { t } = useTranslation();
  const w = device.config.wireless;
  const initial = {
    ssid: w?.ssid ?? "",
    security: (w?.security ?? "open") as WirelessSecurity,
    passphrase: w?.passphrase ?? "",
  };
  const [f, setF] = useState(initial);
  const key = `${initial.ssid}|${initial.security}|${initial.passphrase}`;
  // biome-ignore lint/correctness/useExhaustiveDependencies: se reinicia solo cuando cambia la configuración guardada.
  useEffect(() => setF(initial), [key]);
  if (!device.ports.some((p) => p.media === "wireless")) return null;
  const ap = device.kind === "ap";
  const ssidOk = f.ssid.trim().length >= 1 && f.ssid.trim().length <= 32;
  const keyOk = f.security === "open" || (f.passphrase.length >= 8 && f.passphrase.length <= 63);
  const dirty = key !== `${f.ssid}|${f.security}|${f.passphrase}`;
  const live = tables?.wireless;
  const apply = (e: FormEvent) => {
    e.preventDefault();
    if (!ssidOk || !keyOk) return;
    updateConfig(device.id, "history.wireless", (c) => {
      c.wireless = { ssid: f.ssid.trim(), security: f.security };
      if (f.security === "wpa2-psk") c.wireless.passphrase = f.passphrase;
    });
  };
  const status = () => {
    if (!live || ap) return null;
    if (live.state === "up") return t("p5.associated", { ap: live.ap ?? "" });
    if (live.state === "negotiating") return t("p5.associating");
    return t("p5.notAssociated", {
      reason: t(`link.reason.${live.reason ?? "wifi-no-ap"}` as "link.reason.wifi-no-ap"),
    });
  };
  return (
    <Section title={t("p5.wireless")} testId="wireless-section">
      {ap ? null : (
        <label className="nl-switch">
          <input
            type="checkbox"
            checked={!!w}
            data-testid="wireless-on"
            onChange={(e) =>
              updateConfig(device.id, "history.wireless", (c) => {
                if (e.target.checked) c.wireless = { ssid: "Netloom", security: "open" };
                else delete c.wireless;
              })
            }
          />
          <span>{t("p5.wirelessOn")}</span>
        </label>
      )}
      {w ? (
        <form className="nl-grid-form" onSubmit={apply}>
          <Input
            label="SSID"
            value={f.ssid}
            onChange={(v) => setF({ ...f, ssid: v })}
            invalid={!ssidOk}
            testId="wireless-ssid"
          />
          <select
            className="nl-select"
            aria-label={t("p5.security")}
            value={f.security}
            data-testid="wireless-security"
            onChange={(e) => setF({ ...f, security: e.target.value as WirelessSecurity })}
          >
            <option value="open">{t("p5.open")}</option>
            <option value="wpa2-psk">WPA2-PSK</option>
          </select>
          {f.security === "wpa2-psk" ? (
            <input
              className="nl-input"
              type="password"
              autoComplete="off"
              aria-label={t("p5.passphrase")}
              placeholder={t("p5.passphraseHint")}
              value={f.passphrase}
              aria-invalid={!keyOk}
              data-testid="wireless-key"
              onChange={(e) => setF({ ...f, passphrase: e.target.value })}
            />
          ) : null}
          <button
            type="submit"
            className="nl-button"
            disabled={!dirty || !ssidOk || !keyOk}
            data-testid="wireless-apply"
          >
            {t("inspector.apply")}
          </button>
        </form>
      ) : null}
      {w && !ap ? (
        <p className="nl-inspector__muted" data-testid="wireless-status">
          {status()}
        </p>
      ) : null}
      {ap && live ? (
        live.clients.length === 0 ? (
          <p className="nl-inspector__muted">{t("p5.noClients")}</p>
        ) : (
          <table className="nl-table" data-testid="wireless-clients">
            <tbody>
              {live.clients.map((c) => (
                <tr key={c.mac}>
                  <td>{c.device}</td>
                  <td>{c.mac}</td>
                  <td>{t(`link.state.${c.state}` as "link.state.up")}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )
      ) : null}
    </Section>
  );
}
