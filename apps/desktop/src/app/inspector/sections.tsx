/**
 * Secciones del inspector de la Fase 2: servicios (DHCP, DNS, web), VLAN y puertos de
 * switch, interfaces VLAN, subinterfaces de router y relay DHCP.
 */
import { TrashIcon } from "@netloom/design-system";
import type { Device, SwitchportConfig } from "@netloom/schema-ts";
import { type FormEvent, type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { updateConfig } from "../../model/actions.ts";
import {
  formatIpv4,
  lenToMask,
  maskToLen,
  networkOf,
  parseIpv4,
  validateHostAddress,
} from "../../model/ipv4.ts";

const VLAN_RE = /^\d{1,4}$/;
const vlanOk = (s: string) => VLAN_RE.test(s) && Number(s) >= 1 && Number(s) <= 4094;
const NAME_RE = /^[A-Za-z0-9][A-Za-z0-9._-]{0,31}$/;
const HOST_RE = /^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+$/i;

export function Section({
  title,
  children,
  testId,
}: {
  title: string;
  children: ReactNode;
  testId?: string;
}) {
  return (
    <section className="nl-inspector__section" aria-label={title} data-testid={testId}>
      <h3 className="nl-inspector__h">{title}</h3>
      {children}
    </section>
  );
}

export function Row({
  children,
  onRemove,
  label,
}: {
  children: ReactNode;
  onRemove: () => void;
  label: string;
}) {
  return (
    <li className="nl-list__row">
      <code>{children}</code>
      <button
        type="button"
        className="nl-button"
        data-variant="ghost"
        data-size="icon"
        aria-label={label}
        onClick={onRemove}
      >
        <TrashIcon size={14} />
      </button>
    </li>
  );
}

export function Input(props: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  placeholder?: string;
  invalid?: boolean;
  testId?: string;
}) {
  return (
    <input
      className="nl-input"
      data-mono
      aria-label={props.label}
      placeholder={props.placeholder ?? props.label}
      value={props.value}
      aria-invalid={props.invalid}
      data-testid={props.testId}
      spellCheck={false}
      onChange={(e) => props.onChange(e.target.value)}
    />
  );
}

/** Pools de DHCP (servidores y routers). */
export function DhcpPools({ device }: { device: Device }) {
  const { t } = useTranslation();
  const [f, setF] = useState({ name: "", net: "", mask: "255.255.255.0", router: "", dns: "" });
  const n = parseIpv4(f.net);
  const len = maskToLen(f.mask);
  const err =
    (f.name && !NAME_RE.test(f.name)) || (f.net && n === null) || len === null
      ? t("inspector.errors.bad-ip")
      : n !== null && len !== null && networkOf(n, len) !== n
        ? t("inspector.errors.not-network")
        : (f.router && parseIpv4(f.router) === null) || (f.dns && parseIpv4(f.dns) === null)
          ? t("inspector.errors.bad-ip")
          : null;
  const ready = NAME_RE.test(f.name) && n !== null && len !== null && !err;
  const add = (e: FormEvent) => {
    e.preventDefault();
    if (!ready || n === null || len === null) return;
    updateConfig(device.id, "history.dhcp", (c) => {
      c.dhcpPools = c.dhcpPools.filter((p) => p.name !== f.name);
      c.dhcpPools.push({
        name: f.name,
        network: `${formatIpv4(n)}/${len}`,
        ...(f.router ? { defaultRouter: f.router } : {}),
        ...(f.dns ? { dnsServer: f.dns } : {}),
      });
    });
    setF({ name: "", net: "", mask: "255.255.255.0", router: "", dns: "" });
  };
  return (
    <Section title={t("inspector.dhcpPools")} testId="dhcp-pools">
      {device.config.dhcpPools.length === 0 ? (
        <p className="nl-inspector__muted">{t("inspector.noPools")}</p>
      ) : (
        <ul className="nl-list">
          {device.config.dhcpPools.map((p) => (
            <Row
              key={p.name}
              label={t("inspector.remove")}
              onRemove={() =>
                updateConfig(device.id, "history.dhcp", (c) => {
                  c.dhcpPools = c.dhcpPools.filter((x) => x.name !== p.name);
                })
              }
            >
              {p.name}: {p.network ?? "—"} · gw {p.defaultRouter ?? "—"} · dns {p.dnsServer ?? "—"}
            </Row>
          ))}
        </ul>
      )}
      <form className="nl-grid-form" onSubmit={add}>
        <Input
          label={t("inspector.poolName")}
          value={f.name}
          onChange={(v) => setF({ ...f, name: v })}
          testId="pool-name"
        />
        <Input
          label={t("inspector.network")}
          value={f.net}
          onChange={(v) => setF({ ...f, net: v })}
          testId="pool-net"
        />
        <Input
          label={t("inspector.mask")}
          value={f.mask}
          onChange={(v) => setF({ ...f, mask: v })}
        />
        <Input
          label={t("inspector.gateway")}
          value={f.router}
          onChange={(v) => setF({ ...f, router: v })}
          testId="pool-router"
        />
        <Input
          label={t("inspector.dns")}
          value={f.dns}
          onChange={(v) => setF({ ...f, dns: v })}
          testId="pool-dns"
        />
        <button type="submit" className="nl-button" disabled={!ready} data-testid="pool-add">
          {t("inspector.addPool")}
        </button>
      </form>
      {err ? <span className="nl-field__error">{err}</span> : null}
    </Section>
  );
}

/** Registros A del servidor DNS. */
export function DnsRecords({ device }: { device: Device }) {
  const { t } = useTranslation();
  const [name, setName] = useState("");
  const [addr, setAddr] = useState("");
  const ready = HOST_RE.test(name) && parseIpv4(addr) !== null;
  return (
    <Section title={t("inspector.dnsRecords")} testId="dns-records">
      {device.config.dnsRecords.length === 0 ? (
        <p className="nl-inspector__muted">{t("inspector.noRecords")}</p>
      ) : (
        <ul className="nl-list">
          {device.config.dnsRecords.map((r) => (
            <Row
              key={r.name}
              label={t("inspector.remove")}
              onRemove={() =>
                updateConfig(device.id, "history.dns", (c) => {
                  c.dnsRecords = c.dnsRecords.filter((x) => x.name !== r.name);
                })
              }
            >
              {r.name} → {r.address}
            </Row>
          ))}
        </ul>
      )}
      <form
        className="nl-grid-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (!ready) return;
          const lower = name.toLowerCase();
          updateConfig(device.id, "history.dns", (c) => {
            c.dnsRecords = c.dnsRecords.filter((x) => x.name !== lower);
            c.dnsRecords.push({ name: lower, address: addr });
          });
          setName("");
          setAddr("");
        }}
      >
        <Input
          label={t("inspector.hostName")}
          placeholder="web.lab"
          value={name}
          onChange={setName}
          invalid={!!name && !HOST_RE.test(name)}
          testId="dns-name"
        />
        <Input
          label={t("inspector.ip")}
          value={addr}
          onChange={setAddr}
          invalid={!!addr && parseIpv4(addr) === null}
          testId="dns-addr"
        />
        <button type="submit" className="nl-button" disabled={!ready} data-testid="dns-add">
          {t("inspector.addRecord")}
        </button>
      </form>
    </Section>
  );
}

/** Páginas del servidor web. */
export function HttpPages({ device }: { device: Device }) {
  const { t } = useTranslation();
  const [path, setPath] = useState("/");
  const [content, setContent] = useState("");
  const ready = path.startsWith("/") && !/\s/.test(path) && content.trim().length > 0;
  return (
    <Section title={t("inspector.webPages")} testId="http-pages">
      {device.config.httpPages.length === 0 ? (
        <p className="nl-inspector__muted">{t("inspector.noPages")}</p>
      ) : (
        <ul className="nl-list">
          {device.config.httpPages.map((p) => (
            <Row
              key={p.path}
              label={t("inspector.remove")}
              onRemove={() =>
                updateConfig(device.id, "history.web", (c) => {
                  c.httpPages = c.httpPages.filter((x) => x.path !== p.path);
                })
              }
            >
              <button
                type="button"
                className="nl-linklike"
                onClick={() => {
                  setPath(p.path);
                  setContent(p.content);
                }}
              >
                {p.path}
              </button>{" "}
              · {p.content.split("\n")[0]}
            </Row>
          ))}
        </ul>
      )}
      <form
        className="nl-page-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (!ready) return;
          updateConfig(device.id, "history.web", (c) => {
            c.httpPages = c.httpPages.filter((x) => x.path !== path);
            c.httpPages.push({ path, content });
            c.httpPages.sort((a, b) => a.path.localeCompare(b.path));
          });
        }}
      >
        <Input
          label={t("inspector.path")}
          value={path}
          onChange={setPath}
          invalid={!path.startsWith("/")}
        />
        <textarea
          className="nl-input nl-textarea"
          aria-label={t("inspector.content")}
          placeholder={t("inspector.contentHint")}
          value={content}
          rows={4}
          onChange={(e) => setContent(e.target.value)}
        />
        <button type="submit" className="nl-button" disabled={!ready}>
          {t("inspector.savePage")}
        </button>
      </form>
    </Section>
  );
}

/** VLAN, modo de cada puerto, interfaces VLAN y opciones de capa 3 de un switch. */
export function SwitchVlans({ device }: { device: Device }) {
  const { t } = useTranslation();
  const [id, setId] = useState("");
  const [name, setName] = useState("");
  const vlans = [{ id: 1, name: "default" }, ...device.config.vlans];
  const ready = vlanOk(id) && Number(id) !== 1 && (!name || NAME_RE.test(name));
  const sp = (port: string): SwitchportConfig =>
    device.config.interfaces[port]?.switchport ?? {
      mode: "access",
      accessVlan: 1,
      nativeVlan: 1,
      allowedVlans: [],
    };
  const setSp = (port: string, patch: Partial<SwitchportConfig>) =>
    updateConfig(device.id, "history.switchport", (c) => {
      const iface = c.interfaces[port] ?? { shutdown: false };
      iface.switchport = {
        ...(iface.switchport ?? { mode: "access", accessVlan: 1, nativeVlan: 1, allowedVlans: [] }),
        ...patch,
      };
      c.interfaces[port] = iface;
    });
  return (
    <>
      <Section title={t("inspector.vlans")} testId="vlans">
        <ul className="nl-list">
          {vlans.map((v) => (
            <li key={v.id} className="nl-list__row">
              <code>
                {v.id} · {v.name}
              </code>
              {v.id !== 1 ? (
                <button
                  type="button"
                  className="nl-button"
                  data-variant="ghost"
                  data-size="icon"
                  aria-label={t("inspector.remove")}
                  onClick={() =>
                    updateConfig(device.id, "history.vlan", (c) => {
                      c.vlans = c.vlans.filter((x) => x.id !== v.id);
                    })
                  }
                >
                  <TrashIcon size={14} />
                </button>
              ) : null}
            </li>
          ))}
        </ul>
        <form
          className="nl-grid-form"
          onSubmit={(e) => {
            e.preventDefault();
            if (!ready) return;
            const n = Number(id);
            updateConfig(device.id, "history.vlan", (c) => {
              c.vlans = c.vlans.filter((x) => x.id !== n);
              c.vlans.push({ id: n, name: name || `VLAN${String(n).padStart(4, "0")}` });
              c.vlans.sort((a, b) => a.id - b.id);
            });
            setId("");
            setName("");
          }}
        >
          <Input
            label={t("inspector.vlanId")}
            placeholder="10"
            value={id}
            onChange={setId}
            invalid={!!id && !vlanOk(id)}
            testId="vlan-id"
          />
          <Input
            label={t("inspector.vlanName")}
            value={name}
            onChange={setName}
            testId="vlan-name"
          />
          <button type="submit" className="nl-button" disabled={!ready} data-testid="vlan-add">
            {t("inspector.addVlan")}
          </button>
        </form>
      </Section>
      <Section title={t("inspector.portModes")} testId="port-modes">
        <table className="nl-table nl-table--form">
          <thead>
            <tr>
              <th>{t("inspector.port")}</th>
              <th>{t("inspector.mode")}</th>
              <th>VLAN</th>
            </tr>
          </thead>
          <tbody>
            {device.ports.map((p) => {
              const s = sp(p.id);
              return (
                <tr key={p.id}>
                  <td>{p.name}</td>
                  <td>
                    <select
                      className="nl-select nl-select--sm"
                      value={s.mode}
                      aria-label={`${p.name} ${t("inspector.mode")}`}
                      data-testid={`port-mode-${p.id}`}
                      onChange={(e) => setSp(p.id, { mode: e.target.value as "access" | "trunk" })}
                    >
                      <option value="access">{t("inspector.access")}</option>
                      <option value="trunk">{t("inspector.trunk")}</option>
                    </select>
                  </td>
                  <td>
                    {s.mode === "access" ? (
                      <select
                        className="nl-select nl-select--sm"
                        value={s.accessVlan}
                        aria-label={`${p.name} VLAN`}
                        data-testid={`port-vlan-${p.id}`}
                        onChange={(e) => setSp(p.id, { accessVlan: Number(e.target.value) })}
                      >
                        {vlans.map((v) => (
                          <option key={v.id} value={v.id}>
                            {v.id}
                          </option>
                        ))}
                      </select>
                    ) : (
                      <span className="nl-inspector__muted">
                        {s.allowedVlans.length ? s.allowedVlans.join(",") : t("inspector.allVlans")}
                      </span>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </Section>
    </>
  );
}

/** Interfaces VLAN (SVI) y, en el switch L3, enrutamiento. */
export function SwitchL3({ device }: { device: Device }) {
  const { t } = useTranslation();
  const [f, setF] = useState({ vlan: "", ip: "", mask: "255.255.255.0", helper: "" });
  const v = f.ip ? validateHostAddress(f.ip, f.mask) : null;
  const helperOk = !f.helper || parseIpv4(f.helper) !== null;
  const ready = vlanOk(f.vlan) && v?.ok === true && helperOk;
  const l3 = device.kind === "switch-l3";
  return (
    <Section title={t("inspector.svis")} testId="svis">
      {l3 ? (
        <label className="nl-switch">
          <input
            type="checkbox"
            checked={device.config.ipRouting}
            data-testid="ip-routing"
            onChange={(e) =>
              updateConfig(device.id, "history.routing", (c) => {
                c.ipRouting = e.target.checked;
              })
            }
          />
          <span>{t("inspector.ipRouting")}</span>
        </label>
      ) : null}
      {device.config.vlanInterfaces.length === 0 ? (
        <p className="nl-inspector__muted">{t("inspector.noSvis")}</p>
      ) : (
        <ul className="nl-list">
          {device.config.vlanInterfaces.map((s) => (
            <Row
              key={s.vlan}
              label={t("inspector.remove")}
              onRemove={() =>
                updateConfig(device.id, "history.svi", (c) => {
                  c.vlanInterfaces = c.vlanInterfaces.filter((x) => x.vlan !== s.vlan);
                })
              }
            >
              vlan{s.vlan} ·{" "}
              {s.ipv4?.mode === "static"
                ? `${s.ipv4.address}/${s.ipv4.prefixLength}`
                : t("inspector.unassigned")}
              {s.helperAddress ? ` · relay ${s.helperAddress}` : ""}
            </Row>
          ))}
        </ul>
      )}
      <form
        className="nl-grid-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (!ready || !v?.ok) return;
          const n = Number(f.vlan);
          updateConfig(device.id, "history.svi", (c) => {
            c.vlanInterfaces = c.vlanInterfaces.filter((x) => x.vlan !== n);
            c.vlanInterfaces.push({
              vlan: n,
              shutdown: false,
              ipv4: { mode: "static", address: formatIpv4(v.ip), prefixLength: v.len },
              ...(f.helper ? { helperAddress: f.helper } : {}),
            });
            c.vlanInterfaces.sort((a, b) => a.vlan - b.vlan);
            if (n !== 1 && !c.vlans.some((x) => x.id === n)) {
              c.vlans.push({ id: n, name: `VLAN${String(n).padStart(4, "0")}` });
              c.vlans.sort((a, b) => a.id - b.id);
            }
          });
          setF({ vlan: "", ip: "", mask: "255.255.255.0", helper: "" });
        }}
      >
        <Input
          label="VLAN"
          value={f.vlan}
          onChange={(x) => setF({ ...f, vlan: x })}
          invalid={!!f.vlan && !vlanOk(f.vlan)}
          testId="svi-vlan"
        />
        <Input
          label={t("inspector.ip")}
          value={f.ip}
          onChange={(x) => setF({ ...f, ip: x })}
          invalid={v?.ok === false}
          testId="svi-ip"
        />
        <Input
          label={t("inspector.mask")}
          value={f.mask}
          onChange={(x) => setF({ ...f, mask: x })}
        />
        <Input
          label={t("inspector.helper")}
          value={f.helper}
          onChange={(x) => setF({ ...f, helper: x })}
          invalid={!helperOk}
          testId="svi-helper"
        />
        <button type="submit" className="nl-button" disabled={!ready} data-testid="svi-add">
          {t("inspector.addSvi")}
        </button>
      </form>
    </Section>
  );
}

/** Subinterfaces de router (router-on-a-stick) con relay DHCP opcional. */
export function Subinterfaces({ device }: { device: Device }) {
  const { t } = useTranslation();
  const copper = device.ports.filter((p) => p.media === "copper");
  const [f, setF] = useState({
    parent: copper[0]?.id ?? "",
    vlan: "",
    ip: "",
    mask: "255.255.255.0",
    helper: "",
  });
  const v = f.ip ? validateHostAddress(f.ip, f.mask) : null;
  const helperOk = !f.helper || parseIpv4(f.helper) !== null;
  const ready = !!f.parent && vlanOk(f.vlan) && v?.ok === true && helperOk;
  return (
    <Section title={t("inspector.subinterfaces")} testId="subinterfaces">
      {device.config.subinterfaces.length === 0 ? (
        <p className="nl-inspector__muted">{t("inspector.noSubifs")}</p>
      ) : (
        <ul className="nl-list">
          {device.config.subinterfaces.map((s) => (
            <Row
              key={s.id}
              label={t("inspector.remove")}
              onRemove={() =>
                updateConfig(device.id, "history.subif", (c) => {
                  c.subinterfaces = c.subinterfaces.filter((x) => x.id !== s.id);
                })
              }
            >
              {s.id} · VLAN {s.vlan || "?"} ·{" "}
              {s.ipv4?.mode === "static"
                ? `${s.ipv4.address}/${s.ipv4.prefixLength}`
                : t("inspector.unassigned")}
              {s.helperAddress ? ` · relay ${s.helperAddress}` : ""}
            </Row>
          ))}
        </ul>
      )}
      <form
        className="nl-grid-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (!ready || !v?.ok) return;
          const n = Number(f.vlan);
          const id = `${f.parent}.${n}`;
          updateConfig(device.id, "history.subif", (c) => {
            c.subinterfaces = c.subinterfaces.filter((x) => x.id !== id);
            c.subinterfaces.push({
              id,
              parent: f.parent,
              vlan: n,
              shutdown: false,
              ipv4: { mode: "static", address: formatIpv4(v.ip), prefixLength: v.len },
              ...(f.helper ? { helperAddress: f.helper } : {}),
            });
            c.subinterfaces.sort((a, b) => a.id.localeCompare(b.id, undefined, { numeric: true }));
            // La interfaz física debe estar encendida para que pase el trunk.
            const parent = c.interfaces[f.parent] ?? { shutdown: true };
            parent.shutdown = false;
            c.interfaces[f.parent] = parent;
          });
          setF({ ...f, vlan: "", ip: "", helper: "" });
        }}
      >
        <select
          className="nl-select"
          aria-label={t("inspector.parent")}
          value={f.parent}
          onChange={(e) => setF({ ...f, parent: e.target.value })}
        >
          {copper.map((p) => (
            <option key={p.id} value={p.id}>
              {p.name}
            </option>
          ))}
        </select>
        <Input
          label="VLAN"
          value={f.vlan}
          onChange={(x) => setF({ ...f, vlan: x })}
          invalid={!!f.vlan && !vlanOk(f.vlan)}
          testId="subif-vlan"
        />
        <Input
          label={t("inspector.ip")}
          value={f.ip}
          onChange={(x) => setF({ ...f, ip: x })}
          invalid={v?.ok === false}
          testId="subif-ip"
        />
        <Input
          label={t("inspector.mask")}
          value={f.mask}
          onChange={(x) => setF({ ...f, mask: x })}
        />
        <Input
          label={t("inspector.helper")}
          value={f.helper}
          onChange={(x) => setF({ ...f, helper: x })}
          invalid={!helperOk}
          testId="subif-helper"
        />
        <button type="submit" className="nl-button" disabled={!ready} data-testid="subif-add">
          {t("inspector.addSubif")}
        </button>
      </form>
      <p className="nl-inspector__muted">{t("inspector.subifHint")}</p>
    </Section>
  );
}

/** Formato corto de una dirección con su máscara, para tablas. */
export function addrText(ip?: string, len?: number): string {
  if (!ip) return "—";
  return len === undefined ? ip : `${ip} / ${formatIpv4(lenToMask(len))}`;
}
