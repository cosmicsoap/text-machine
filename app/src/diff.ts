// Différences mot à mot entre deux documents (algorithme de Myers), pour la
// comparaison de versions.

import type { Node as PMNode } from "@tiptap/pm/model";
import type { DiffRange } from "./extensions/diff-highlight";

interface Token extends DiffRange {
  text: string;
  /** Position du bloc (paragraphe, image) qui contient le jeton. */
  para: number;
}

const WORD = /\s+|[\p{L}\p{N}_'’-]+|[^\s\p{L}\p{N}]/gu;

/** Découpe le document en mots, espaces et signes, avec leur position. */
export function tokenize(doc: PMNode): Token[] {
  const out: Token[] = [];
  doc.descendants((node, pos) => {
    if (node.isTextblock) {
      // Le texte supprimé d'une suggestion est ignoré : la comparaison porte
      // sur le texte après acceptation.
      let text = "";
      const at: number[] = [];
      node.forEach((child, offset) => {
        const start = pos + 1 + offset;
        if (child.isText) {
          if (child.marks.some((m) => m.type.name === "deletion")) return;
          for (let i = 0; i < child.text!.length; i++) at.push(start + i);
          text += child.text;
        } else {
          text += child.type.name === "hardBreak" ? "\u2028" : child.type.name === "footnote" ? "\uFFFC" : "\uFFFD";
          at.push(start);
        }
      });
      for (const m of text.matchAll(WORD)) {
        const first = m.index!;
        const last = first + m[0].length - 1;
        out.push({ text: m[0], from: at[first], to: at[last] + 1, para: pos });
      }
      // Jeton de fin de paragraphe.
      out.push({ text: `¶${node.type.name}`, from: pos + node.nodeSize - 1, to: pos + node.nodeSize - 1, para: pos });
      return false;
    }
    if (node.isAtom && node.isBlock) {
      const src = String(node.attrs.src ?? "");
      out.push({
        text: `■${node.type.name}:${src.length}:${src.slice(-48)}`,
        from: pos,
        to: pos + node.nodeSize,
        block: true,
        para: pos,
      });
      return false;
    }
    return true;
  });
  return out;
}

/**
 * Indices des jetons retirés de `a` et ajoutés dans `b`. Au-delà de `maxEdits`
 * différences, toute la partie centrale est marquée.
 */
function diffIndices(a: string[], b: string[], maxEdits = 1500) {
  const removed: number[] = [];
  const added: number[] = [];
  /** Pour chaque différence, indice du jeton de `b` correspondant. */
  const anchors: number[] = [];
  /** Pour chaque jeton ajouté, indice du jeton de `a` qui le suit. */
  const addedAt: number[] = [];
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let endA = a.length;
  let endB = b.length;
  while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) {
    endA--;
    endB--;
  }
  const n = endA - start;
  const m = endB - start;
  const markAll = () => {
    for (let i = start; i < endA; i++) removed.push(i);
    for (let j = start; j < endB; j++) {
      added.push(j);
      addedAt.push(endA);
    }
    anchors.push(start);
    return { removed, added, anchors, addedAt };
  };
  if (n === 0 || m === 0) return markAll();

  // Myers : V[k] = x maximal sur la diagonale k ; chaque V est conservé.
  const max = Math.min(n + m, maxEdits);
  const offset = max + 1;
  const trace: Int32Array[] = [];
  let v = new Int32Array(2 * max + 3);
  let found = -1;
  for (let d = 0; d <= max; d++) {
    trace.push(v.slice());
    for (let k = -d; k <= d; k += 2) {
      let x: number;
      if (k === -d || (k !== d && v[offset + k - 1] < v[offset + k + 1])) x = v[offset + k + 1];
      else x = v[offset + k - 1] + 1;
      let y = x - k;
      while (x < n && y < m && a[start + x] === b[start + y]) {
        x++;
        y++;
      }
      v[offset + k] = x;
      if (x >= n && y >= m) {
        found = d;
        break;
      }
    }
    if (found >= 0) break;
  }
  if (found < 0) return markAll();
  trace.push(v.slice());

  // Reconstruction du chemin.
  let x = n;
  let y = m;
  for (let d = found; d > 0; d--) {
    const vd = trace[d];
    const k = x - y;
    const prevK = k === -d || (k !== d && vd[offset + k - 1] < vd[offset + k + 1]) ? k + 1 : k - 1;
    const prevX = vd[offset + prevK];
    const prevY = prevX - prevK;
    while (x > prevX && y > prevY) {
      x--;
      y--;
    }
    if (x === prevX) {
      added.push(start + prevY);
      addedAt.push(start + prevX);
    } else removed.push(start + prevX);
    anchors.push(start + prevY);
    x = prevX;
    y = prevY;
  }
  return { removed, added, anchors, addedAt };
}

/** Regroupe les jetons voisins en plages. */
function ranges(tokens: Token[], indices: number[]): DiffRange[] {
  const out: DiffRange[] = [];
  // Copie : `added` doit garder l'ordre de `addedAt`.
  for (const i of [...indices].sort((p, q) => p - q)) {
    const t = tokens[i];
    if (t.to <= t.from) continue;
    const last = out[out.length - 1];
    if (last && !last.block && !t.block && last.to === t.from) last.to = t.to;
    else out.push({ from: t.from, to: t.to, block: t.block });
  }
  return out;
}

/** Plages retirées de `before` et ajoutées dans `after`. */
export function compareDocs(before: PMNode, after: PMNode) {
  const a = tokenize(before);
  const b = tokenize(after);
  const { removed, added, anchors, addedAt } = diffIndices(
    a.map((t) => t.text),
    b.map((t) => t.text),
  );
  // Positions des différences dans le texte en cours, une par groupe de jetons
  // voisins.
  const end = after.content.size;
  const sorted = [...new Set(anchors)].sort((p, q) => p - q);
  const places: number[] = [];
  sorted.forEach((idx, k) => {
    if (k > 0 && idx - sorted[k - 1] <= 1) return;
    places.push(idx < b.length ? b[idx].from : end);
  });
  return {
    removed: ranges(a, removed),
    added: ranges(b, added),
    changes: places.length,
    places,
    insertions: insertionsInBefore(a, b, before, after, added, addedAt),
    pairs: blockPairs(a, b, removed, added),
  };
}

/**
 * Mot commun aux deux versions (le premier de chaque paragraphe) et ses
 * positions des deux côtés.
 */
export interface BlockPair {
  before: number;
  after: number;
}

/**
 * Apparie les paragraphes des deux versions, pour le défilement lié. Chaque
 * paragraphe du texte en cours est associé à celui de la version qui partage le
 * plus de mots inchangés ; le premier de ces mots sert de repère. Résultat
 * croissant des deux côtés.
 */
function blockPairs(a: Token[], b: Token[], removed: number[], added: number[]): BlockPair[] {
  const gone = new Set(removed);
  const isNew = new Set(added);
  // Paragraphe en cours → paragraphe de la version → nombre de mots communs.
  const votes = new Map<number, Map<number, { count: number; before: number; after: number }>>();
  let i = 0;
  let j = 0;
  while (i < a.length && j < b.length) {
    if (gone.has(i)) i++;
    else if (isNew.has(j)) j++;
    else {
      // a[i] et b[j] sont le même jeton. Les espaces et fins de paragraphe, peu
      // distinctifs, ont un poids faible.
      const weight = /[\p{L}\p{N}]/u.test(a[i].text) ? 1 : 0.01;
      let forB = votes.get(b[j].para);
      if (!forB) votes.set(b[j].para, (forB = new Map()));
      const v = forB.get(a[i].para);
      if (v) v.count += weight;
      else forB.set(a[i].para, { count: weight, before: a[i].from, after: b[j].from });
      i++;
      j++;
    }
  }
  const out: BlockPair[] = [];
  let lastA = -1;
  for (const forB of votes.values()) {
    let best: { para: number; count: number; before: number; after: number } | null = null;
    for (const [para, v] of forB) if (!best || v.count > best.count) best = { para, ...v };
    if (best && best.para > lastA) {
      out.push({ before: best.before, after: best.after });
      lastA = best.para;
    }
  }
  return out;
}

/** Texte ajouté, affiché dans la version d'origine (mode « original »). */
export interface InsertionWidget {
  /** Position dans le document d'origine. */
  pos: number;
  text: string;
  /** Niveau de révision de la suggestion (0 : simple différence). */
  level: number;
}

function insertionsInBefore(
  a: Token[],
  b: Token[],
  before: PMNode,
  after: PMNode,
  added: number[],
  addedAt: number[],
): InsertionWidget[] {
  // Ajouts dans l'ordre du texte, regroupés par position d'insertion.
  const pairs = added.map((j, k) => [j, addedAt[k]] as const).sort((p, q) => p[0] - q[0]);
  const out: InsertionWidget[] = [];
  const end = Math.max(0, before.content.size - 1);
  let lastJ = -2;
  for (const [j, at] of pairs) {
    const t = b[j];
    const pos = at < a.length ? a[at].from : end;
    // Fin de paragraphe ajoutée : « \n », affichée par ¶ et un retour à la
    // ligne (voir diff-highlight.ts).
    const text = t.text.startsWith("¶")
      ? "¶\n"
      : t.text === "\u2028"
        ? "↵\n"
        : t.text.startsWith("■") ? `[${t.text.slice(1).split(":")[0] === "image" ? "image" : "…"}]` : t.text;
    const node = t.to > t.from ? after.nodeAt(t.from) : null;
    const mark = node?.marks.find((m) => m.type.name === "insertion");
    const level = mark ? Number(mark.attrs.level) || 1 : 0;
    const last = out[out.length - 1];
    if (last && lastJ === j - 1 && last.pos === pos && last.level === level) last.text += text;
    else out.push({ pos, text, level });
    lastJ = j;
  }
  return out;
}

export interface Stats {
  words: number;
  characters: number;
}

/**
 * Nombre de mots et de signes, espaces compris. Le texte supprimé d'une
 * suggestion est exclu.
 */
export function docStats(doc: PMNode): Stats {
  let text = "";
  doc.descendants((node) => {
    if (node.isText) {
      if (!node.marks.some((m) => m.type.name === "deletion")) text += node.text;
      return false;
    }
    if (node.isBlock && text && !text.endsWith("\n")) text += "\n";
    return true;
  });
  const words = text.split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w)).length;
  const characters = [...text].filter((c) => c !== "\n").length;
  return { words, characters };
}
