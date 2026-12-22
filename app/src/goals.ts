// Objectifs d'écriture : un objectif de mots par jour, et le carnet des
// sessions d'écriture (quand, combien de temps, combien de mots).
//
// L'objectif de chaque onglet, lui, est rangé dans le document (voir
// `goal` dans tabs.ts) : il voyage avec le fichier.
//
// Comment on compte les mots écrits : à chaque recomptage, on compare le
// nombre de mots de l'onglet affiché avec le précédent. La différence
// (positive quand on écrit, négative quand on efface) s'ajoute au jour et à
// la session en cours. Changer d'onglet ou de fichier ne compte pas comme
// de l'écriture : on repart simplement du nouveau nombre.
//
// Le temps passé à écrire : entre deux modifications rapprochées (moins de
// 5 minutes), le temps écoulé compte ; après une plus longue pause, on
// considère qu'on faisait autre chose.
//
// Tout est gardé sur l'ordinateur, dans les préférences de l'application.
// Les statistiques (Outils > Statistiques d'écriture, stats.ts) se calculent
// à partir de ces données.

/** Une session d'écriture : des modifications sans pause de plus de 10 minutes. */
export interface WritingSession {
  /** Début et fin, en millisecondes depuis 1970 (comme Date.now()). */
  start: number;
  end: number;
  /** Nom du document (ou « Sans titre »). */
  document: string;
  /** Mots ajoutés (moins les mots effacés). */
  words: number;
}

/** Après cette pause sans écrire, une nouvelle session commence. */
const SESSION_GAP_MS = 10 * 60 * 1000;
/** Une pause plus longue ne compte pas dans le temps passé à écrire. */
const ACTIVE_GAP_MS = 5 * 60 * 1000;
/** On garde les 200 dernières sessions et 400 jours. */
const MAX_SESSIONS = 200;
const MAX_DAYS = 400;

/** Date du jour à l'heure de l'ordinateur, sous la forme 2026-12-15. */
export function dayKey(time = Date.now()): string {
  const d = new Date(time);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

function read<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(`tm.${key}`);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

function write(key: string, value: unknown) {
  try {
    localStorage.setItem(`tm.${key}`, JSON.stringify(value));
  } catch {
    /* pas grave : on perd seulement l'historique */
  }
}

export class WritingLog {
  /** Mots écrits par jour : { "2026-12-15": 812, … } */
  private days: Record<string, number> = read("writingDays", {});
  /** Les sessions, la plus récente en premier. */
  private list: WritingSession[] = read("writingSessions", []);
  /** Temps passé à écrire par jour, en millisecondes. */
  private time: Record<string, number> = read("writingTime", null as Record<string, number> | null) ?? timeFromSessions(this.list);
  /** Dernier nombre de mots vu, et de quel onglet de quel fichier. */
  private last: { key: string; words: number } | null = null;
  /** Moment de la dernière modification comptée. */
  private lastEdit = 0;

  constructor() {
    // Une autre fenêtre a compté des mots : on repart de ses nombres, sinon
    // les nôtres les effaceraient.
    const reload = () => {
      this.days = read("writingDays", this.days);
      this.list = read("writingSessions", this.list);
      this.time = read("writingTime", this.time);
    };
    window.addEventListener("storage", (e) => e.key?.startsWith("tm.writing") && reload());
    window.addEventListener("focus", reload);
  }

  /** Objectif de mots par jour (0 = aucun). */
  get dailyGoal(): number {
    return read("dailyGoal", 0);
  }

  set dailyGoal(goal: number) {
    write("dailyGoal", goal > 0 ? Math.round(goal) : 0);
  }

  /** Mots écrits aujourd'hui (jamais moins de 0). */
  today(): number {
    return Math.max(0, this.days[dayKey()] ?? 0);
  }

  /** Les `count` derniers jours, du plus ancien à aujourd'hui. */
  lastDays(count: number): { day: string; words: number }[] {
    const out = [];
    const now = new Date();
    for (let i = count - 1; i >= 0; i--) {
      const d = new Date(now.getFullYear(), now.getMonth(), now.getDate() - i, 12);
      const day = dayKey(d.getTime());
      out.push({ day, words: Math.max(0, this.days[day] ?? 0) });
    }
    return out;
  }

  sessions(): WritingSession[] {
    return this.list;
  }

  /** Mots écrits chaque jour ({ "2026-12-15": 812, … }), effacements déduits. */
  wordsByDay(): Record<string, number> {
    return { ...this.days };
  }

  /** Temps passé à écrire chaque jour, en millisecondes. */
  timeByDay(): Record<string, number> {
    return { ...this.time };
  }

  /** On oublie le dernier nombre vu (un autre fichier vient d'être ouvert). */
  reset() {
    this.last = null;
  }

  /** Efface tout l'historique (jours et sessions). L'objectif du jour reste. */
  clear() {
    this.days = {};
    this.list = [];
    this.time = {};
    write("writingDays", this.days);
    write("writingSessions", this.list);
    write("writingTime", this.time);
  }

  /**
   * Nouveau nombre de mots pour l'onglet `key` (fichier + onglet). Rend le
   * nombre de mots écrits depuis la dernière fois (0 si l'onglet a changé).
   */
  observe(key: string, words: number, documentName: string, now = Date.now()): number {
    const previous = this.last;
    this.last = { key, words };
    if (!previous || previous.key !== key) return 0;
    const delta = words - previous.words;
    if (delta === 0) return 0;

    const day = dayKey(now);
    this.days[day] = (this.days[day] ?? 0) + delta;
    const keep = Object.keys(this.days).sort().slice(-MAX_DAYS);
    this.days = Object.fromEntries(keep.map((d) => [d, this.days[d]]));
    // Temps passé : depuis la modification précédente, si elle est récente.
    if (this.lastEdit && now - this.lastEdit < ACTIVE_GAP_MS && now > this.lastEdit) {
      this.time[day] = (this.time[day] ?? 0) + (now - this.lastEdit);
      const keepTime = Object.keys(this.time).sort().slice(-MAX_DAYS);
      this.time = Object.fromEntries(keepTime.map((d) => [d, this.time[d]]));
    }
    this.lastEdit = now;

    const current = this.list[0];
    if (current && now - current.end < SESSION_GAP_MS && current.document === documentName && dayKey(current.start) === day) {
      current.end = now;
      current.words += delta;
    } else {
      this.list.unshift({ start: now, end: now, document: documentName, words: delta });
      this.list = this.list.slice(0, MAX_SESSIONS);
    }
    write("writingDays", this.days);
    write("writingSessions", this.list);
    write("writingTime", this.time);
    return delta;
  }
}

/** Pourcentage atteint (0 à 100), pour une barre de progression. */
export function percent(words: number, goal: number): number {
  if (goal <= 0) return 0;
  return Math.max(0, Math.min(100, Math.round((words / goal) * 100)));
}

/**
 * Temps passé par jour, retrouvé dans les sessions (pour l'historique
 * d'avant le compte du temps).
 */
function timeFromSessions(sessions: WritingSession[]): Record<string, number> {
  const time: Record<string, number> = {};
  for (const s of sessions) {
    const day = dayKey(s.start);
    time[day] = (time[day] ?? 0) + Math.max(0, s.end - s.start);
  }
  return time;
}
