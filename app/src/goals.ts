// Objectif de mots quotidien et historique des sessions d'écriture. L'objectif
// d'un onglet est stocké dans le document (`goal` dans tabs.ts).
//
// Mots écrits : différence entre deux comptages successifs du même onglet,
// négative en cas d'effacement. Un changement d'onglet ou de fichier
// réinitialise la référence.
//
// Temps d'écriture : somme des intervalles de moins de 5 minutes entre deux
// modifications.
//
// Données conservées localement et utilisées par stats.ts.

/** Session d'écriture : modifications sans pause de plus de 10 minutes. */
export interface WritingSession {
  /** Début et fin, en millisecondes (Date.now()). */
  start: number;
  end: number;
  /** Nom du document (ou « Sans titre »). */
  document: string;
  /** Mots ajoutés, moins les mots effacés. */
  words: number;
}

/** Pause au-delà de laquelle une nouvelle session commence. */
const SESSION_GAP_MS = 10 * 60 * 1000;
/** Pause au-delà de laquelle le temps n'est plus compté. */
const ACTIVE_GAP_MS = 5 * 60 * 1000;
/** Historique conservé : 200 sessions et 400 jours. */
const MAX_SESSIONS = 200;
const MAX_DAYS = 400;

/** Date locale, au format 2026-12-15. */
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
    /* non bloquant : seul l'historique est perdu */
  }
}

export class WritingLog {
  /** Mots écrits par jour : { "2026-12-15": 812, … } */
  private days: Record<string, number> = read("writingDays", {});
  /** Sessions, la plus récente en premier. */
  private list: WritingSession[] = read("writingSessions", []);
  /** Temps d'écriture par jour, en millisecondes. */
  private time: Record<string, number> = read("writingTime", null as Record<string, number> | null) ?? timeFromSessions(this.list);
  /** Dernier nombre de mots relevé, et onglet correspondant. */
  private last: { key: string; words: number } | null = null;
  /** Date de la dernière modification comptée. */
  private lastEdit = 0;

  constructor() {
    // Relecture des valeurs écrites par une autre fenêtre, pour ne pas les
    // écraser.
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

  /** Mots écrits aujourd'hui (minimum 0). */
  today(): number {
    return Math.max(0, this.days[dayKey()] ?? 0);
  }

  /** Les `count` derniers jours, par ordre chronologique. */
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

  /** Mots écrits par jour ({ "2026-12-15": 812, … }), effacements déduits. */
  wordsByDay(): Record<string, number> {
    return { ...this.days };
  }

  /** Temps d'écriture par jour, en millisecondes. */
  timeByDay(): Record<string, number> {
    return { ...this.time };
  }

  /** Oublie le dernier nombre relevé, à l'ouverture d'un autre fichier. */
  reset() {
    this.last = null;
  }

  /** Efface l'historique (jours et sessions), sans toucher à l'objectif. */
  clear() {
    this.days = {};
    this.list = [];
    this.time = {};
    write("writingDays", this.days);
    write("writingSessions", this.list);
    write("writingTime", this.time);
  }

  /**
   * Enregistre le nombre de mots de l'onglet `key` (fichier + onglet). Renvoie
   * les mots écrits depuis le relevé précédent (0 si l'onglet a changé).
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
    // Temps écoulé depuis la modification précédente, si elle est récente.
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
 * Temps par jour déduit des sessions, pour l'historique antérieur à cette
 * mesure.
 */
function timeFromSessions(sessions: WritingSession[]): Record<string, number> {
  const time: Record<string, number> = {};
  for (const s of sessions) {
    const day = dayKey(s.start);
    time[day] = (time[day] ?? 0) + Math.max(0, s.end - s.start);
  }
  return time;
}
