// Sons de machine à écrire (Outils > Sons de machine à écrire).
//
// Aucun fichier audio : tous les sons sont fabriqués par le programme, au
// premier usage, à partir de bruit et de petites résonances (synthèse). Il
// n'y a donc aucun enregistrement d'autrui ni aucun droit d'auteur en jeu.
//
// Pour ne jamais ralentir la frappe, les sons sont calculés une seule fois
// (quelques millisecondes), puis simplement rejoués par la carte son.
// Réglages gardés dans localStorage : « tm.sounds » (on/off), « tm.soundsBell »
// (sonnette au retour à la ligne), « tm.soundsVolume » (0 à 1).
// Désactivé par défaut.

// --- Synthèse (fonctions pures, sans navigateur) ---------------------------

/** Petit générateur pseudo-aléatoire : les mêmes sons à chaque lancement. */
function rng(seed: number) {
  let s = seed >>> 0 || 1;
  return () => {
    s ^= s << 13;
    s ^= s >>> 17;
    s ^= s << 5;
    return ((s >>> 0) / 4294967296) * 2 - 1;
  };
}

/** Résonance (filtre à deux pôles) : donne une « couleur » métallique ou boisée. */
function resonate(input: Float32Array, rate: number, freq: number, decay: number) {
  const out = new Float32Array(input.length);
  const r = Math.exp(-1 / (decay * rate));
  const c = 2 * r * Math.cos((2 * Math.PI * freq) / rate);
  let y1 = 0;
  let y2 = 0;
  let max = 0;
  for (let i = 0; i < input.length; i++) {
    const y = input[i] + c * y1 - r * r * y2;
    out[i] = y;
    max = Math.max(max, Math.abs(y));
    y2 = y1;
    y1 = y;
  }
  // Niveau ramené à 1 : les volumes donnés à mix() restent faciles à régler.
  if (max > 0) for (let i = 0; i < out.length; i++) out[i] /= max;
  return out;
}

/** Ajoute `src` dans `dst` à partir de `at` secondes, multiplié par `gain`. */
function mix(dst: Float32Array, src: Float32Array, rate: number, at: number, gain: number) {
  const start = Math.round(at * rate);
  for (let i = 0; i < src.length && start + i < dst.length; i++) dst[start + i] += src[i] * gain;
}

/** Bruit qui s'éteint vite : l'impact d'une pièce sur une autre. */
function burst(rate: number, length: number, decay: number, random: () => number) {
  const out = new Float32Array(Math.round(length * rate));
  for (let i = 0; i < out.length; i++) out[i] = random() * Math.exp(-i / (decay * rate));
  return out;
}

/** Ramène le son à un niveau maximal donné, avec de petits fondus aux bouts. */
function finish(buf: Float32Array, rate: number, peak: number) {
  let max = 0;
  for (const v of buf) max = Math.max(max, Math.abs(v));
  const k = max > 0 ? peak / max : 0;
  const fade = Math.round(0.004 * rate);
  for (let i = 0; i < buf.length; i++) {
    let g = k;
    const left = buf.length - 1 - i;
    if (left < fade) g *= left / fade;
    buf[i] *= g;
  }
  return buf;
}

/**
 * Frappe d'une touche : le choc de la touche, la barre à caractère qui frappe
 * le rouleau (sec et un peu métallique), puis le petit retour du chariot qui
 * avance d'un cran. `variant` change légèrement le son pour éviter l'effet
 * « mitraillette ».
 */
export function synthKey(rate: number, variant: number, kind: "key" | "space" = "key") {
  const random = rng(1000 + variant * 7919 + (kind === "space" ? 31 : 0));
  const jitter = (x: number, amount: number) => x * (1 + amount * random());
  const out = new Float32Array(Math.round(0.11 * rate));
  const space = kind === "space";

  // 1. Le doigt enfonce la touche : un « toc » sourd.
  const press = burst(rate, 0.03, 0.004, random);
  mix(out, resonate(press, rate, jitter(space ? 180 : 320, 0.1), 0.02), rate, 0, space ? 1.4 : 0.8);

  // 2. La barre frappe le rouleau : claquement sec, avec un peu de métal.
  const hitAt = jitter(space ? 0.006 : 0.009, 0.25);
  const hit = burst(rate, 0.05, space ? 0.003 : 0.0018, random);
  if (!space) {
    mix(out, resonate(hit, rate, jitter(2400, 0.12), 0.012), rate, hitAt, 1.6);
    mix(out, resonate(hit, rate, jitter(4300, 0.1), 0.008), rate, hitAt, 0.9);
    mix(out, hit, rate, hitAt, 0.15);
  }
  mix(out, resonate(hit, rate, jitter(space ? 260 : 520, 0.1), 0.03), rate, hitAt, space ? 1.6 : 1.1);

  // 3. Le chariot avance d'un cran : petit cliquetis plus faible.
  const stepAt = hitAt + jitter(0.03, 0.2);
  const step = burst(rate, 0.02, 0.0015, random);
  mix(out, resonate(step, rate, jitter(3100, 0.15), 0.006), rate, stepAt, 0.5);
  mix(out, resonate(step, rate, jitter(700, 0.15), 0.01), rate, stepAt, 0.3);

  return finish(out, rate, space ? 0.75 : 0.8);
}

/** La sonnette « ding » qui prévient de la fin de ligne. */
export function synthBell(rate: number) {
  const out = new Float32Array(Math.round(1.4 * rate));
  // Une petite cloche : quelques fréquences qui ne sont pas multiples entre
  // elles (c'est ce qui sonne « métal »), chacune s'éteignant à son rythme.
  const partials: [number, number, number][] = [
    [2093, 1, 0.9],
    [2093 * 2.76, 0.35, 0.35],
    [2093 * 5.4, 0.15, 0.15],
    [2093 * 1.002, 0.2, 1.1], // presque la même : léger battement
  ];
  for (let i = 0; i < out.length; i++) {
    const t = i / rate;
    let v = 0;
    for (const [f, g, d] of partials) v += g * Math.sin(2 * Math.PI * f * t) * Math.exp(-t / d);
    out[i] = v * Math.min(1, t / 0.001);
  }
  return finish(out, rate, 0.45);
}

/**
 * Retour chariot : on pousse le levier (le rouleau tourne d'un cran pour
 * passer à la ligne), le chariot glisse vers la droite en cliquetant de plus
 * en plus vite, puis cogne en butée.
 */
export function synthReturn(rate: number) {
  const random = rng(4242);
  const travel = 0.42;
  const out = new Float32Array(Math.round((travel + 0.25) * rate));

  // Levier et interligne : un « clac » assez grave.
  const lever = burst(rate, 0.06, 0.006, random);
  mix(out, resonate(lever, rate, 420, 0.04), rate, 0, 1.2);
  mix(out, resonate(lever, rate, 1800, 0.01), rate, 0.004, 0.6);

  // Glissement : un frottement qui accompagne tout le trajet.
  const slide = new Float32Array(Math.round(travel * rate));
  for (let i = 0; i < slide.length; i++) {
    const p = i / slide.length;
    slide[i] = random() * Math.sin(Math.PI * Math.min(1, p * 1.2)) * 0.5;
  }
  mix(out, resonate(slide, rate, 1100, 0.004), rate, 0.03, 0.5);

  // Cliquetis de la crémaillère, de plus en plus serrés.
  let t = 0.05;
  let gap = 0.03;
  while (t < travel) {
    const tick = burst(rate, 0.012, 0.0012, random);
    mix(out, resonate(tick, rate, 3200 + 600 * random(), 0.004), rate, t, 0.55);
    mix(out, resonate(tick, rate, 900, 0.006), rate, t, 0.25);
    t += gap;
    gap = Math.max(0.011, gap * 0.9);
  }

  // Butée : un choc plein, qui résonne un peu.
  const stop = burst(rate, 0.2, 0.008, random);
  mix(out, resonate(stop, rate, 210, 0.07), rate, travel + 0.01, 2.2);
  mix(out, resonate(stop, rate, 1400, 0.02), rate, travel + 0.01, 0.9);

  return finish(out, rate, 0.85);
}

// --- Lecture --------------------------------------------------------------

const KEY = "tm.sounds";
const BELL_KEY = "tm.soundsBell";
const VOLUME_KEY = "tm.soundsVolume";

export const VOLUME_LEVELS: [number, string][] = [
  [0.25, "Faible"],
  [0.5, "Moyen"],
  [1, "Fort"],
];

function read(key: string, fallback: string) {
  try {
    return localStorage.getItem(key) ?? fallback;
  } catch {
    return fallback;
  }
}

function write(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* pas grave */
  }
}

let enabled = read(KEY, "0") === "1";
let bell = read(BELL_KEY, "1") === "1";
let volume = Number(read(VOLUME_KEY, "0.5")) || 0.5;

export const soundsEnabled = () => enabled;
export const soundsBell = () => bell;
export const soundsVolume = () => volume;

interface Bank {
  ctx: AudioContext;
  out: GainNode;
  keys: AudioBuffer[];
  spaces: AudioBuffer[];
  bell: AudioBuffer;
  ret: AudioBuffer;
}

let bank: Bank | null = null;

function toBuffer(ctx: AudioContext, data: Float32Array) {
  const buf = ctx.createBuffer(1, data.length, ctx.sampleRate);
  buf.copyToChannel(data as Float32Array<ArrayBuffer>, 0);
  return buf;
}

/** Prépare la carte son et calcule les sons (une seule fois). */
function getBank(): Bank | null {
  if (bank) return bank;
  try {
    const ctx = new AudioContext({ latencyHint: "interactive" });
    const out = ctx.createGain();
    out.gain.value = volume;
    out.connect(ctx.destination);
    const rate = ctx.sampleRate;
    bank = {
      ctx,
      out,
      keys: Array.from({ length: 8 }, (_, i) => toBuffer(ctx, synthKey(rate, i))),
      spaces: Array.from({ length: 3 }, (_, i) => toBuffer(ctx, synthKey(rate, i, "space"))),
      bell: toBuffer(ctx, synthBell(rate)),
      ret: toBuffer(ctx, synthReturn(rate)),
    };
  } catch {
    bank = null;
  }
  return bank;
}

let lastKey = -1;

function play(buffer: AudioBuffer, at = 0, gain = 1, speed = 1) {
  const b = getBank();
  if (!b) return;
  if (b.ctx.state === "suspended") void b.ctx.resume();
  const src = b.ctx.createBufferSource();
  src.buffer = buffer;
  src.playbackRate.value = speed;
  let node: AudioNode = src;
  if (gain !== 1) {
    const g = b.ctx.createGain();
    g.gain.value = gain;
    src.connect(g);
    node = g;
  }
  node.connect(b.out);
  src.start(b.ctx.currentTime + at);
}

function playKey(space: boolean) {
  const b = getBank();
  if (!b) return;
  const list = space ? b.spaces : b.keys;
  // Jamais deux fois le même son de suite.
  let i = Math.floor(Math.random() * list.length);
  if (i === lastKey && list.length > 1) i = (i + 1) % list.length;
  lastKey = i;
  play(list[i], 0, 0.85 + Math.random() * 0.15, 0.96 + Math.random() * 0.08);
}

function playReturn() {
  const b = getBank();
  if (!b) return;
  if (bell) play(b.bell, 0, 0.8);
  play(b.ret, bell ? 0.12 : 0);
}

export function setSoundsEnabled(on: boolean) {
  enabled = on;
  write(KEY, on ? "1" : "0");
  if (on) playKey(false); // pour entendre tout de suite le résultat
}

export function setSoundsBell(on: boolean) {
  bell = on;
  write(BELL_KEY, on ? "1" : "0");
  if (enabled) playReturn();
}

export function setSoundsVolume(v: number) {
  volume = v;
  write(VOLUME_KEY, String(v));
  if (bank) bank.out.gain.value = v;
  if (enabled) playKey(false);
}

/**
 * Écoute le clavier : un son pour chaque caractère tapé dans un texte
 * modifiable (document, en-têtes, notes, commentaires…), le retour chariot
 * pour Entrée. Les raccourcis (⌘, Ctrl) restent silencieux.
 */
export function initSounds() {
  window.addEventListener(
    "keydown",
    (event) => {
      if (!enabled || event.isComposing || event.metaKey) return;
      // Sous Windows, AltGr compte comme Ctrl : AltGr+0 (@) doit faire du bruit.
      if (event.ctrlKey && !event.getModifierState("AltGraph")) return;
      const target = event.target as HTMLElement | null;
      if (!target?.isContentEditable) return;
      if (event.key === "Enter") {
        if (!event.repeat) playReturn();
      } else if (event.key === " ") {
        playKey(true);
      } else if (event.key.length === 1 || event.key === "Backspace" || event.key === "Delete" || event.key === "Tab") {
        playKey(false);
      }
    },
    true,
  );
}
