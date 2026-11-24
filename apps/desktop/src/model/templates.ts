/**
 * Plantillas para empezar un proyecto. Salen de `examples/` (generados con
 * `node scripts/gen-examples.mjs`), así que son exactamente los ejemplos que se prueban.
 */
import campus from "../../../../examples/fase2-campus.nlt?raw";
import aclNat from "../../../../examples/fase3-acl-nat.nlt?raw";
import ospf from "../../../../examples/fase3-ospf.nlt?raw";
import stp from "../../../../examples/fase3-stp.nlt?raw";
import etherChannel from "../../../../examples/fase5-etherchannel.nlt?raw";
import ipv6 from "../../../../examples/fase5-ipv6.nlt?raw";
import wifi from "../../../../examples/fase5-wifi.nlt?raw";
import labAcl from "../../../../examples/lab-acl.nlt?raw";
import labIpv6 from "../../../../examples/lab-ipv6.nlt?raw";
import labLan from "../../../../examples/lab-lan.nlt?raw";
import labOspf from "../../../../examples/lab-ospf.nlt?raw";

export interface Template {
  id: string;
  /** Clave de traducción en `templates.items.<id>`. */
  kind: "lab" | "example";
  json: string;
}

export const TEMPLATES: Template[] = [
  { id: "lab-lan", kind: "lab", json: labLan },
  { id: "lab-ospf", kind: "lab", json: labOspf },
  { id: "lab-acl", kind: "lab", json: labAcl },
  { id: "lab-ipv6", kind: "lab", json: labIpv6 },
  { id: "campus", kind: "example", json: campus },
  { id: "stp", kind: "example", json: stp },
  { id: "ospf", kind: "example", json: ospf },
  { id: "acl-nat", kind: "example", json: aclNat },
  { id: "ipv6", kind: "example", json: ipv6 },
  { id: "etherchannel", kind: "example", json: etherChannel },
  { id: "wifi", kind: "example", json: wifi },
];
