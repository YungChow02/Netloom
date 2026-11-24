/**
 * Tokens del sistema de diseño.
 *
 * Tres niveles:
 *  1. Primitivos: escalas de color, espaciado, radios, tipografía y movimiento.
 *  2. Semánticos: el significado (superficie, texto, acento, estado de enlace…) con un
 *     valor para el tema claro y otro para el oscuro.
 *  3. De componente: se definen en CSS a partir de los semánticos.
 *
 * Este archivo es la fuente única: `tokens.css` usa los mismos valores y una prueba
 * comprueba que coinciden y que los pares texto/fondo cumplen WCAG AA.
 */

export const palette = {
  neutral: {
    0: "#ffffff",
    25: "#fafbfc",
    50: "#f4f6f8",
    100: "#e9edf1",
    200: "#d6dce3",
    300: "#b5bfca",
    400: "#8794a3",
    500: "#5f6c7b",
    600: "#465260",
    700: "#323c48",
    800: "#1f2730",
    850: "#181f27",
    900: "#12171d",
    950: "#0b0f13",
  },
  indigo: { 300: "#9db0ff", 400: "#7b91ff", 500: "#5a72f5", 600: "#4458d6", 700: "#3443a8" },
  green: { 400: "#3ccf8e", 500: "#1fae6f", 600: "#16865a" },
  red: { 400: "#ff7a7a", 500: "#e5484d", 600: "#c22f35" },
  amber: { 400: "#ffc65c", 500: "#f0a020", 600: "#b9770c" },
} as const;

export const space = {
  0: "0px",
  1: "4px",
  2: "8px",
  3: "12px",
  4: "16px",
  5: "20px",
  6: "24px",
  8: "32px",
  10: "40px",
  12: "48px",
} as const;

export const radius = { sm: "4px", md: "8px", lg: "12px", xl: "16px", full: "9999px" } as const;

export const font = {
  sans: '"Inter Variable", "Segoe UI Variable", system-ui, sans-serif',
  mono: '"JetBrains Mono Variable", ui-monospace, "Cascadia Code", monospace',
  /** Escala en rem para respetar el tamaño de texto del sistema. */
  size: {
    xs: "0.75rem",
    sm: "0.8125rem",
    md: "0.875rem",
    lg: "1rem",
    xl: "1.25rem",
    "2xl": "1.5rem",
  },
  weight: { regular: 400, medium: 500, semibold: 600 },
} as const;

/** Duraciones en milisegundos y curvas de movimiento. */
export const motion = {
  duration: { instant: 100, fast: 150, base: 200, slow: 250, slower: 300 },
  ease: {
    standard: [0.2, 0, 0, 1] as const,
    emphasized: [0.3, 0, 0, 1] as const,
    exit: [0.4, 0, 1, 1] as const,
  },
  spring: {
    snappy: { type: "spring", stiffness: 520, damping: 38, mass: 0.8 } as const,
    gentle: { type: "spring", stiffness: 300, damping: 30 } as const,
  },
} as const;

export type ThemeName = "light" | "dark";

/** Nombres de los tokens semánticos; cada uno se publica como `--nl-<nombre>` en CSS. */
export const semanticNames = [
  "bg",
  "surface",
  "surface-raised",
  "surface-sunken",
  "surface-glass",
  "border",
  "border-strong",
  "text",
  "text-muted",
  "text-subtle",
  "text-on-accent",
  "accent",
  "accent-hover",
  "accent-soft",
  "accent-text",
  "focus-ring",
  "danger",
  "danger-soft",
  "success",
  "warning",
  "link-up",
  "link-down",
  "link-negotiating",
  "canvas-bg",
  "canvas-grid",
] as const;

export type SemanticName = (typeof semanticNames)[number];

const n = palette.neutral;

export const themes: Record<ThemeName, Record<SemanticName, string>> = {
  light: {
    bg: n[50],
    surface: n[0],
    "surface-raised": n[0],
    "surface-sunken": n[100],
    "surface-glass": "rgba(255, 255, 255, 0.78)",
    border: n[200],
    "border-strong": n[300],
    text: n[900],
    "text-muted": n[600],
    "text-subtle": n[500],
    "text-on-accent": n[0],
    accent: palette.indigo[600],
    "accent-hover": palette.indigo[700],
    "accent-soft": "#e8ecff",
    "accent-text": palette.indigo[600],
    "focus-ring": palette.indigo[500],
    danger: palette.red[600],
    "danger-soft": "#fdecec",
    success: palette.green[600],
    warning: palette.amber[600],
    "link-up": palette.green[600],
    "link-down": palette.red[500],
    "link-negotiating": palette.amber[600],
    "canvas-bg": n[25],
    "canvas-grid": n[300],
  },
  dark: {
    bg: n[950],
    surface: n[900],
    "surface-raised": n[850],
    "surface-sunken": n[950],
    "surface-glass": "rgba(24, 31, 39, 0.78)",
    border: n[800],
    "border-strong": n[700],
    text: n[50],
    "text-muted": n[300],
    "text-subtle": n[400],
    "text-on-accent": n[0],
    accent: palette.indigo[600],
    "accent-hover": palette.indigo[700],
    "accent-soft": "#1d2550",
    "accent-text": palette.indigo[300],
    "focus-ring": palette.indigo[300],
    danger: palette.red[400],
    "danger-soft": "#3a1618",
    success: palette.green[400],
    warning: palette.amber[400],
    "link-up": palette.green[400],
    "link-down": palette.red[400],
    "link-negotiating": palette.amber[400],
    "canvas-bg": n[900],
    "canvas-grid": n[700],
  },
};

/** Colores por protocolo (sobres del lienzo, insignias de la línea de tiempo). */
export type ProtocolName =
  | "arp"
  | "icmp"
  | "dhcp"
  | "dns"
  | "tcp"
  | "http"
  | "stp"
  | "rip"
  | "ospf"
  | "icmpv6"
  | "ndp"
  | "lacp"
  | "wlan";

export const protocolColors: Record<ThemeName, Record<ProtocolName, string>> = {
  light: {
    arp: "#8f5c08",
    icmp: palette.indigo[600],
    dhcp: palette.green[600],
    dns: "#7a35c4",
    tcp: palette.neutral[500],
    http: "#b23a0b",
    stp: "#0e6f7a",
    rip: "#a3276b",
    ospf: "#4a6a00",
    icmpv6: "#2f4fb0",
    ndp: "#6b5a00",
    lacp: "#5a43b5",
    wlan: "#00706a",
  },
  dark: {
    arp: palette.amber[400],
    icmp: palette.indigo[300],
    dhcp: palette.green[400],
    dns: "#c9a2ff",
    tcp: palette.neutral[300],
    http: "#ff9b6a",
    stp: "#5fd4e0",
    rip: "#ff8fc8",
    ospf: "#b5e061",
    icmpv6: "#9db8ff",
    ndp: "#e6d36a",
    lacp: "#c3b3ff",
    wlan: "#6fe3c8",
  },
};

/** Convierte `#rrggbb` en el entero `0xrrggbb` que usa PixiJS. */
export function hexToNumber(hex: string): number {
  const m = /^#([0-9a-f]{6})$/i.exec(hex);
  if (!m?.[1]) throw new Error(`Color no válido: ${hex}`);
  return Number.parseInt(m[1], 16);
}

/** Luminancia relativa según WCAG 2.x. */
export function luminance(hex: string): number {
  const v = hexToNumber(hex);
  const channel = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  const r = channel((v >> 16) & 0xff);
  const g = channel((v >> 8) & 0xff);
  const b = channel(v & 0xff);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** Relación de contraste WCAG entre dos colores opacos. */
export function contrastRatio(a: string, b: string): number {
  const la = luminance(a);
  const lb = luminance(b);
  const [hi, lo] = la > lb ? [la, lb] : [lb, la];
  return (hi + 0.05) / (lo + 0.05);
}
