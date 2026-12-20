// Statistiques d'écriture (Outils > Statistiques d'écriture…) : mots écrits
// par jour, temps passé, série de jours d'écriture, sur 30 jours et sur six
// mois. Tout vient du carnet d'écriture de goals.ts (rien n'est envoyé).
//
// Un « jour d'écriture » : un jour où l'objectif du jour est atteint, ou,
// sans objectif, un jour où on a écrit au moins un mot (effacements déduits).
// La série en cours compte les jours d'écriture d'affilée jusqu'à
// aujourd'hui ; si on n'a pas encore écrit aujourd'hui, elle n'est pas
// perdue pour autant : elle compte jusqu'à hier.

import { dayKey } from "./goals";

import { t, tp, LOCALE } from "./i18n";

export interface WritingStats {
  /** Jours d'écriture d'affilée, jusqu'à aujourd'hui (ou hier). */
  streak: number;
  /** La plus longue série. */
  bestStreak: number;
  /** Aujourd'hui compte déjà dans la série. */
  todayCounted: boolean;
  today: { words: number; time: number };
  week: { words: number; time: number };
  month: { words: number; time: number };
  total: { words: number; time: number; days: number };
}

/** Le jour d'avant (AAAA-MM-JJ). */
function shift(day: string, by: number): string {
  const [y, m, d] = day.split("-").map(Number);
  return dayKey(new Date(y, m - 1, d + by, 12).getTime());
}

export function computeStats(
  words: Record<string, number>,
  time: Record<string, number>,
  goal: number,
  today = dayKey(),
): WritingStats {
  const threshold = goal > 0 ? goal : 1;
  const counted = (day: string) => (words[day] ?? 0) >= threshold;

  const todayCounted = counted(today);
  let streak = 0;
  for (let day = todayCounted ? today : shift(today, -1); counted(day); day = shift(day, -1)) streak++;

  let bestStreak = 0;
  let run = 0;
  let previous = "";
  for (const day of Object.keys(words).sort()) {
    if (!counted(day)) {
      run = 0;
    } else {
      run = previous && shift(previous, 1) === day && run > 0 ? run + 1 : 1;
      bestStreak = Math.max(bestStreak, run);
    }
    previous = day;
  }

  const span = (count: number) => {
    let w = 0;
    let t = 0;
    for (let i = 0; i < count; i++) {
      const day = shift(today, -i);
      w += Math.max(0, words[day] ?? 0);
      t += time[day] ?? 0;
    }
    return { words: w, time: t };
  };
  const all = Object.keys({ ...words, ...time });
  return {
    streak,
    bestStreak: Math.max(bestStreak, streak),
    todayCounted,
    today: span(1),
    week: span(7),
    month: span(30),
    total: {
      words: all.reduce((a, d) => a + Math.max(0, words[d] ?? 0), 0),
      time: all.reduce((a, d) => a + (time[d] ?? 0), 0),
      days: Object.keys(words).filter(counted).length,
    },
  };
}

/** « 34 min », « 1 h 05 », « moins d'une minute ». */
export function durationLabel(ms: number): string {
  const minutes = Math.round(ms / 60000);
  if (minutes < 1) return ms > 0 ? t("< 1 min") : t("{0} min", 0);
  if (minutes < 60) return t("{0} min", minutes);
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return t("{0} h {1}", h, String(m).padStart(2, "0"));
}

const n = (v: number) => v.toLocaleString(LOCALE);
const days = (v: number) => tp(v, "{0} jour", "{0} jours", n(v));
const wordCount = (v: number) => tp(v, "{0} mot", "{0} mots", n(v));

function dateLabel(day: string, opts: Intl.DateTimeFormatOptions) {
  const text = new Date(`${day}T12:00:00`).toLocaleDateString(LOCALE, opts);
  return text.charAt(0).toUpperCase() + text.slice(1);
}

interface Source {
  words: () => Record<string, number>;
  time: () => Record<string, number>;
  goal: () => number;
}

export class StatsView {
  private dialog = document.querySelector<HTMLDialogElement>("#stats-dialog")!;
  private tip = document.querySelector<HTMLElement>("#stats-tip")!;

  constructor(private source: Source) {
    // Bulle d'information au survol d'une colonne ou d'une case.
    this.dialog.addEventListener("pointerover", (e) => {
      const el = (e.target as HTMLElement).closest<HTMLElement>("[data-tip]");
      if (!el) return this.hideTip();
      this.tip.textContent = el.dataset.tip!;
      this.tip.hidden = false;
      // Pour une colonne du graphique : la bulle se pose au-dessus de la
      // barre elle-même (pas en haut de la colonne, qui touche le titre).
      const bar = el.querySelector<HTMLElement>(".stats-bar");
      const box = (bar && bar.offsetHeight > 0 ? bar : el).getBoundingClientRect();
      const host = this.dialog.getBoundingClientRect();
      const tipBox = this.tip.getBoundingClientRect();
      const left = Math.min(Math.max(8, box.left + box.width / 2 - host.left - tipBox.width / 2), host.width - tipBox.width - 8);
      this.tip.style.left = `${left}px`;
      // Pas de place au-dessus (barre très haute) : la bulle passe dessous.
      const above = box.top - host.top - tipBox.height - 6;
      this.tip.style.top = `${above >= 4 ? above : box.bottom - host.top + 6}px`;
    });
    this.dialog.addEventListener("pointerleave", () => this.hideTip());
  }

  private hideTip() {
    this.tip.hidden = true;
  }

  open() {
    this.render();
    this.dialog.showModal();
  }

  private render() {
    const words = this.source.words();
    const time = this.source.time();
    const goal = this.source.goal();
    const today = dayKey();
    const s = computeStats(words, time, goal, today);

    const tile = (value: string, label: string, detail = "") =>
      `<div class="stats-tile"><span class="stats-value">${value}</span><span class="stats-label">${label}</span>${detail ? `<span class="stats-detail">${detail}</span>` : ""}</div>`;
    document.querySelector("#stats-tiles")!.innerHTML = [
      tile(n(s.today.words), t("mots aujourd'hui"), durationLabel(s.today.time)),
      tile(days(s.streak), t("de série"), s.streak && !s.todayCounted ? t("écrivez aujourd'hui pour la continuer") : t("record : {0}", days(s.bestStreak))),
      tile(n(s.week.words), t("mots en 7 jours"), durationLabel(s.week.time)),
      tile(n(s.month.words), t("mots en 30 jours"), durationLabel(s.month.time)),
    ].join("");
    document.querySelector("#stats-rule")!.textContent = goal
      ? t("Un jour compte dans la série quand l'objectif du jour ({0} mots) est atteint.", n(goal))
      : t("Un jour compte dans la série dès que vous avez écrit. Avec un objectif du jour (Outils > Objectifs d'écriture), il faut l'atteindre.");

    // 30 derniers jours : une colonne par jour.
    const last30 = Array.from({ length: 30 }, (_, i) => shift(today, i - 29));
    // L'échelle suit le jour le plus fort (ou l'objectif) : une très grosse
    // journée ne dépasse jamais, elle prend toute la hauteur et les autres
    // barres rapetissent. Le chiffre en haut à gauche donne l'échelle.
    const top = Math.max(goal, ...last30.map((d) => words[d] ?? 0), 1);
    const max = top * 1.15;
    const bars = last30
      .map((day) => {
        const w = Math.max(0, words[day] ?? 0);
        const spent = time[day] ?? 0;
        const tip =
          t("{0} : {1}, {2}", dateLabel(day, { weekday: "long", day: "numeric", month: "long" }), wordCount(w), durationLabel(spent)) +
          (goal > 0 ? (w >= goal ? t(" (objectif atteint)") : t(" (objectif : {0})", n(goal))) : "");
        const reached = goal > 0 && w >= goal;
        const label = new Date(`${day}T12:00:00`).getDate();
        return `<div class="stats-col${reached ? " done" : ""}" data-tip="${tip}"><span class="stats-bar" style="height:${w ? Math.max(2, (w / max) * 100) : 0}%"></span><span class="stats-col-label">${label % 5 === 0 || day === today ? label : ""}</span></div>`;
      })
      .join("");
    const chart = document.querySelector<HTMLElement>("#stats-chart")!;
    chart.innerHTML = bars + `<span class="stats-scale">${wordCount(top)}</span>`;
    chart.querySelector<HTMLElement>(".stats-scale")!.style.bottom = `${(top / max) * 100}%`;
    if (goal > 0) {
      const line = document.createElement("div");
      line.className = "stats-goal";
      line.style.bottom = `${Math.min(1, goal / max) * 100}%`;
      line.title = t("Objectif du jour : {0} mots", n(goal));
      chart.append(line);
    }

    // Six mois : une case par jour, une colonne par semaine (lundi en haut).
    const start = (() => {
      let d = shift(today, -7 * 25);
      while (new Date(`${d}T12:00:00`).getDay() !== 1) d = shift(d, -1);
      return d;
    })();
    const level = (w: number) => {
      if (w <= 0) return 0;
      const target = goal > 0 ? goal : Math.max(1, ...Object.values(words)) / 2;
      const r = w / target;
      return r < 0.34 ? 1 : r < 0.67 ? 2 : r < 1 ? 3 : 4;
    };
    const cells: string[] = [];
    for (let day = start; day <= today; day = shift(day, 1)) {
      const w = Math.max(0, words[day] ?? 0);
      cells.push(
        `<span class="stats-cell l${level(w)}" data-tip="${t("{0} : {1}, {2}", dateLabel(day, { weekday: "short", day: "numeric", month: "short", year: "numeric" }), wordCount(w), durationLabel(time[day] ?? 0))}"></span>`,
      );
    }
    document.querySelector("#stats-calendar")!.innerHTML = cells.join("");

    document.querySelector("#stats-total")!.textContent = s.total.words
      ? t("Depuis le début : {0} mots en {1} d'écriture, {2} passées à écrire.", n(s.total.words), days(s.total.days), durationLabel(s.total.time))
      : t("Les statistiques se rempliront dès que vous écrirez.");
  }
}
