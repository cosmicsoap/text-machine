// Feuille de styles du document : « Texte normal », « Titre », « Titre 1 »…
// Chaque style se modifie (police, taille, gras, couleur, espacements) et
// tous les paragraphes de ce style changent d'un coup, comme dans Google
// Docs. Le même modèle existe côté Rust (`StyleSheet` dans tm-model) : il
// est enregistré dans le document et exporté dans les styles Word.

import { t } from "./i18n";

export interface ParagraphStyle {
  /** Police ; absente : celle du texte normal. */
  fontFamily?: string | null;
  /** En points. */
  fontSize: number;
  bold: boolean;
  italic: boolean;
  /** `#rrggbb` ; absente : noir. */
  color?: string | null;
  /** Interligne, en multiple de la taille du texte. */
  lineHeight: number;
  /** Espace avant et après le paragraphe, en points. */
  spaceBefore: number;
  spaceAfter: number;
  /** Graisse de 100 à 900 ; absente : 400, ou 700 si `bold`. */
  fontWeight?: number | null;
  underline?: boolean;
  strike?: boolean;
  /** Couleur de surlignage `#rrggbb`. */
  highlight?: string | null;
  /** Espacement des lettres, en points. */
  letterSpacing?: number | null;
  smallCaps?: boolean;
  verticalAlign?: "super" | "sub" | null;
  textTransform?: "uppercase" | "lowercase" | "capitalize" | null;
  textAlign?: "left" | "center" | "right" | "justify" | null;
  /** Retraits en centimètres (première ligne négative : retrait suspendu). */
  indentLeft?: number | null;
  indentRight?: number | null;
  firstLineIndent?: number | null;
}

/** Graisse effective d'un style. */
export const weightOf = (s: ParagraphStyle) => s.fontWeight ?? (s.bold ? 700 : 400);

/** Noms des graisses, comme les fondeurs les écrivent. */
export const WEIGHT_NAMES: Record<number, string> = {
  100: "Thin",
  200: "ExtraLight",
  300: "Light",
  400: "Regular",
  500: "Medium",
  600: "SemiBold",
  700: "Bold",
  800: "ExtraBold",
  900: "Black",
};

/** « Light », « SemiBold Italique »… */
export function faceName(weight: number, italic: boolean) {
  const w = WEIGHT_NAMES[Math.round(weight / 100) * 100] ?? String(weight);
  if (!italic) return w;
  return w === "Regular" ? t("Italique") : `${w} Italique`;
}

export type StyleKey =
  | "normal"
  | "title"
  | "heading1"
  | "heading2"
  | "heading3"
  | "heading4"
  | "heading5"
  | "quote"
  | "code";

/** Un style créé par l'utilisateur (même forme que `CustomStyle` en Rust). */
export interface CustomStyle {
  id: string;
  name: string;
  /** Un style de caractère n'utilise que la mise en forme des caractères. */
  kind: "paragraph" | "character";
  style: ParagraphStyle;
}

export type StyleSheet = Record<StyleKey, ParagraphStyle> & { custom: CustomStyle[] };

/** Un style désigné par son nom interne (« heading1 ») ou « custom:<id> ». */
export type StyleRef = StyleKey | `custom:${string}`;

export const customRef = (id: string): StyleRef => `custom:${id}`;
export const customId = (ref: StyleRef) => (ref.startsWith("custom:") ? ref.slice(7) : null);

export function findCustom(sheet: StyleSheet, ref: StyleRef) {
  const id = customId(ref);
  return id ? sheet.custom.find((c) => c.id === id) : undefined;
}

export function getStyle(sheet: StyleSheet, ref: StyleRef): ParagraphStyle {
  const id = customId(ref);
  if (!id) return sheet[ref as StyleKey];
  return sheet.custom.find((c) => c.id === id)?.style ?? sheet.normal;
}

export function styleName(sheet: StyleSheet, ref: StyleRef) {
  return customId(ref) ? (findCustom(sheet, ref)?.name ?? t("Style supprimé")) : STYLE_NAMES[ref as StyleKey];
}

export function newStyleId() {
  return Math.random().toString(36).slice(2, 10);
}

/**
 * Les styles intégrés, par groupes (séparés par un filet dans les menus) :
 * le texte, les titres, puis citation et code.
 */
export const STYLE_GROUPS: StyleKey[][] = [
  ["normal"],
  ["title", "heading1", "heading2", "heading3", "heading4", "heading5"],
  ["quote", "code"],
];

export const STYLE_KEYS: StyleKey[] = STYLE_GROUPS.flat();

export const STYLE_NAMES: Record<StyleKey, string> = {
  normal: t("Texte normal"),
  title: t("Titre"),
  heading1: t("Titre 1"),
  heading2: t("Titre 2"),
  heading3: t("Titre 3"),
  heading4: t("Titre 4"),
  heading5: t("Titre 5"),
  quote: t("Citation"),
  code: t("Code"),
};

/**
 * Niveau de titre de l'éditeur (1 à 6, comme h1 à h6) de chaque style ;
 * 0 = paragraphe ; -1 = citation ou code (un autre type de bloc).
 */
export const STYLE_LEVEL: Record<StyleKey, number> = {
  normal: 0,
  title: 1,
  heading1: 2,
  heading2: 3,
  heading3: 4,
  heading4: 5,
  heading5: 6,
  quote: -1,
  code: -1,
};

export const styleOfLevel = (level: number): StyleKey =>
  STYLE_KEYS.find((k) => STYLE_LEVEL[k] === level) ?? "normal";

/**
 * Police par défaut de Text Machine : Lexend, fournie avec l'application
 * (public/polices, licence OFL), donc présente partout. Même valeur que
 * `tm_model::DEFAULT_FONT` en Rust.
 */
export const DEFAULT_FONT = "Lexend";

/**
 * Police du style « Code » : à chasse fixe (toutes les lettres ont la même
 * largeur). Sans elle sur l'ordinateur, le navigateur prend une autre police
 * à chasse fixe (`monospace`).
 */
export const CODE_FONT = "Courier New";

/** Graisse du texte normal d'un nouveau document : Light (300). */
export const DEFAULT_WEIGHT = 300;

/** Polices de secours en CSS, après la police demandée. */
export const FALLBACK = ", Lexend, sans-serif";

/** Une police pour `style.fontFamily`, avec ses polices de secours. */
export const cssFamily = (font: string) => `"${font.replace(/"/g, "")}"${FALLBACK}`;

/** Polices de secours d'un style (le code reste à chasse fixe). */
const fallbackOf = (ref: StyleRef) => (ref === "code" ? ", monospace" : FALLBACK);

/**
 * L'ancienne police par défaut (avant décembre 2026). Un texte normal en
 * Georgia vient presque toujours de là : il passe à la police par défaut.
 */
export const OLD_DEFAULT_FONT = "Georgia";

const heading = (fontSize: number, spaceBefore: number, spaceAfter: number): ParagraphStyle => ({
  fontSize,
  bold: false,
  italic: false,
  lineHeight: 1.25,
  spaceBefore,
  spaceAfter,
});

/** Les mêmes valeurs que `StyleSheet::default()` en Rust. */
export const DEFAULT_STYLES: StyleSheet = {
  custom: [],
  normal: {
    fontFamily: DEFAULT_FONT,
    // Lexend Light : plus léger à l'œil pour de longs textes.
    fontWeight: DEFAULT_WEIGHT,
    fontSize: 12,
    bold: false,
    italic: false,
    lineHeight: 1.5,
    spaceBefore: 0,
    spaceAfter: 6,
  },
  title: heading(26, 0, 6),
  heading1: heading(20, 20, 6),
  heading2: heading(16, 18, 4),
  heading3: { ...heading(14, 14, 4), color: "#434343" },
  heading4: { ...heading(13, 12, 4), color: "#434343", fontWeight: 500 },
  heading5: { ...heading(12, 10, 4), color: "#666666", italic: true },
  quote: {
    fontSize: 12,
    bold: false,
    italic: true,
    color: "#595959",
    lineHeight: 1.5,
    spaceBefore: 0,
    spaceAfter: 6,
  },
  code: {
    fontFamily: CODE_FONT,
    fontSize: 10.5,
    bold: false,
    italic: false,
    lineHeight: 1.4,
    spaceBefore: 6,
    spaceAfter: 6,
  },
};

/**
 * Styles proposés d'office, rangés avec les styles intégrés dans les menus :
 * ce sont des styles de paragraphe « créés » (même mécanisme, mêmes
 * exports), avec un identifiant fixe. Ils se modifient, mais ne se
 * suppriment pas.
 */
export const BUILTIN_CUSTOM: CustomStyle[] = [
  {
    id: "sous-titre",
    name: t("Sous-titre"),
    kind: "paragraph",
    style: {
      fontFamily: null,
      fontSize: 15,
      bold: false,
      italic: false,
      color: "#666666",
      lineHeight: 1.25,
      spaceBefore: 0,
      spaceAfter: 12,
      fontWeight: null,
    },
  },
  {
    id: "legende",
    name: t("Légende"),
    kind: "paragraph",
    style: {
      fontFamily: null,
      fontSize: 10,
      bold: false,
      italic: true,
      color: "#5f6368",
      lineHeight: 1.3,
      spaceBefore: 2,
      spaceAfter: 10,
      fontWeight: null,
      textAlign: "center",
    },
  },
  {
    id: "note-retrait",
    name: t("Note en retrait"),
    kind: "paragraph",
    style: {
      fontFamily: null,
      fontSize: 11,
      bold: false,
      italic: false,
      color: "#434343",
      lineHeight: 1.4,
      spaceBefore: 6,
      spaceAfter: 6,
      fontWeight: null,
      indentLeft: 1,
      indentRight: 1,
    },
  },
];

DEFAULT_STYLES.custom = structuredClone(BUILTIN_CUSTOM);

export const isBuiltinCustom = (id: string | null | undefined) => BUILTIN_CUSTOM.some((c) => c.id === id);

/**
 * Les styles de paragraphe des menus, par groupes séparés par un filet : le
 * texte, les titres, puis les blocs particuliers.
 */
export const STYLE_MENU_GROUPS: StyleRef[][] = [
  ["normal"],
  ["title", customRef("sous-titre"), "heading1", "heading2", "heading3", "heading4", "heading5"],
  ["quote", "code", customRef("legende"), customRef("note-retrait")],
];

/** Complète une feuille de styles incomplète (anciens fichiers). */
export function normalizeStyles(styles?: Partial<StyleSheet> | null): StyleSheet {
  const out = structuredClone(DEFAULT_STYLES);
  for (const key of STYLE_KEYS) {
    // Une graisse absente veut dire « normale » (400), pas celle par défaut
    // d'un nouveau document.
    if (styles?.[key]) out[key] = { ...out[key], fontWeight: null, ...styles[key] };
  }
  out.custom = (styles?.custom ?? []).map((c) => ({
    ...c,
    kind: c.kind === "character" ? "character" : "paragraph",
    style: { ...DEFAULT_STYLES.normal, fontFamily: null, fontWeight: null, ...c.style },
  }));
  // Les styles proposés d'office sont toujours là (en tête de liste).
  const missing = BUILTIN_CUSTOM.filter((b) => !out.custom.some((c) => c.id === b.id));
  out.custom = [...structuredClone(missing), ...out.custom];
  return out;
}

export const fontOf = (sheet: StyleSheet, ref: StyleRef) =>
  getStyle(sheet, ref).fontFamily || sheet.normal.fontFamily || DEFAULT_FONT;

export const cssFont = (font: string) => (/^[\w-]+$/.test(font) ? font : `"${font.replace(/"/g, "")}"`);

function declarations(sheet: StyleSheet, ref: StyleRef) {
  const s = getStyle(sheet, ref);
  const character = findCustom(sheet, ref)?.kind === "character";
  const deco = [s.underline && "underline", s.strike && "line-through"].filter(Boolean).join(" ");
  const size = s.verticalAlign ? s.fontSize * 0.65 : s.fontSize;
  return [
    // Un style de caractère sans police garde celle du paragraphe.
    character && !s.fontFamily ? "" : `font-family: ${cssFont(fontOf(sheet, ref))}${fallbackOf(ref)}`,
    `font-size: ${+size.toFixed(2)}pt`,
    `font-weight: ${weightOf(s)}`,
    `font-style: ${s.italic ? "italic" : "normal"}`,
    // Le texte normal hérite sa couleur (une citation reste grise).
    ref === "normal" || character ? (s.color ? `color: ${s.color}` : "") : `color: ${s.color || "#000000"}`,
    deco ? `text-decoration: ${deco}` : "",
    s.highlight ? `background-color: ${s.highlight}` : "",
    s.letterSpacing ? `letter-spacing: ${s.letterSpacing}pt` : "",
    s.smallCaps ? "font-variant-caps: small-caps" : "",
    s.verticalAlign ? `vertical-align: ${s.verticalAlign}` : "",
    s.textTransform ? `text-transform: ${s.textTransform}` : "",
    character ? "" : `line-height: ${s.lineHeight}`,
    character ? "" : `margin: ${s.spaceBefore}pt ${s.indentRight ?? 0}cm ${s.spaceAfter}pt ${s.indentLeft ?? 0}cm`,
    !character && s.textAlign ? `text-align: ${s.textAlign}` : "",
    !character && s.firstLineIndent ? `text-indent: ${s.firstLineIndent}cm` : "",
    // Retrait suspendu : la première ligne déborde à gauche.
    !character && (s.firstLineIndent ?? 0) < 0 && !s.indentLeft ? `padding-left: ${-s.firstLineIndent!}cm` : "",
  ]
    .filter(Boolean)
    .join("; ");
}

const attrValue = (id: string) => id.replace(/["\\]/g, "");

/** Règles CSS qui appliquent la feuille de styles à l'éditeur. */
export function stylesToCss(sheet: StyleSheet, scope = "#editor .tiptap") {
  const n = sheet.normal;
  return [
    `${scope} { font-family: ${cssFont(fontOf(sheet, "normal"))}${FALLBACK}; font-size: ${n.fontSize}pt; line-height: ${n.lineHeight}; color: ${n.color || "#000000"}; }`,
    `${scope} p { ${declarations(sheet, "normal")} }`,
    `${scope} h1 { ${declarations(sheet, "title")} }`,
    `${scope} h2 { ${declarations(sheet, "heading1")} }`,
    `${scope} h3 { ${declarations(sheet, "heading2")} }`,
    `${scope} h4 { ${declarations(sheet, "heading3")} }`,
    `${scope} h5 { ${declarations(sheet, "heading4")} }`,
    `${scope} h6 { ${declarations(sheet, "heading5")} }`,
    // Les paragraphes d'une citation (sauf un style choisi à la main).
    `${scope} blockquote p:not([data-custom-style]) { ${declarations(sheet, "quote")} }`,
    `${scope} pre { ${declarations(sheet, "code")} }`,
    `${scope} pre code { font: inherit; }`,
    ...sheet.custom.map((c) =>
      c.kind === "paragraph"
        ? `${scope} p[data-custom-style="${attrValue(c.id)}"] { ${declarations(sheet, customRef(c.id))} }`
        : `${scope} span[data-char-style="${attrValue(c.id)}"] { ${declarations(sheet, customRef(c.id))} }`,
    ),
    // Le premier bloc de la page ne commence pas par un espace.
    `${scope} > :first-child { margin-top: 0; }`,
  ].join("\n");
}

/** Aperçu d'un style dans les listes de styles. */
export function previewCss(sheet: StyleSheet, ref: StyleRef) {
  const s = getStyle(sheet, ref);
  const deco = [s.underline && "underline", s.strike && "line-through"].filter(Boolean).join(" ") || "none";
  return `font-family: ${cssFont(fontOf(sheet, ref))}${fallbackOf(ref)}; font-size: ${Math.min(s.fontSize, 20)}pt; font-weight: ${weightOf(s)}; font-style: ${s.italic ? "italic" : "normal"}; color: ${s.color || "#000000"}; text-decoration: ${deco}; ${s.highlight ? `background-color: ${s.highlight};` : ""} ${s.smallCaps ? "font-variant-caps: small-caps;" : ""} ${s.textTransform ? `text-transform: ${s.textTransform};` : ""} ${s.letterSpacing ? `letter-spacing: ${s.letterSpacing}pt;` : ""}`;
}
