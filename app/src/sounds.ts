// Sons de machine à écrire (Outils > Sons de machine à écrire).
//
// Enregistrements Freesound sous licence CC0 1.0 (voir
// public/sons/LISEZMOI.md) :
// - frappes : Olivetti Lettera 22, par keithpeter
//   (https://freesound.org/s/123344/) ;
// - sonnette et retour chariot : par knufds (https://freesound.org/s/345955/).
//
// Les fichiers sont chargés une fois, à l'activation. Réglages dans
// localStorage : « tm.sounds » (activation, désactivé par défaut),
// « tm.soundsBell » (sonnette au retour à la ligne), « tm.soundsVolume » (0 à
// 1).

import { t } from "./i18n";

// --- Lecture --------------------------------------------------------------

const KEY = "tm.sounds";
const BELL_KEY = "tm.soundsBell";
const VOLUME_KEY = "tm.soundsVolume";

export const VOLUME_LEVELS: [number, string][] = [
  [0.25, t("Faible")],
  [0.5, t("Moyen")],
  [1, t("Fort")],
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
    /* non bloquant */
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
let loading: Promise<void> | null = null;

const KEY_FILES = 10;
const SPACE_FILES = 3;

/** Crée le contexte audio et charge les sons en arrière-plan (une seule fois). */
function loadBank() {
  if (bank || loading) return;
  let ctx: AudioContext;
  try {
    ctx = new AudioContext({ latencyHint: "interactive" });
  } catch {
    return;
  }
  const out = ctx.createGain();
  out.gain.value = volume;
  out.connect(ctx.destination);
  const load = async (name: string) => {
    const res = await fetch(`sons/${name}.wav`);
    return ctx.decodeAudioData(await res.arrayBuffer());
  };
  loading = (async () => {
    const [keys, spaces, bellBuf, ret] = await Promise.all([
      Promise.all(Array.from({ length: KEY_FILES }, (_, i) => load(`touche-${i + 1}`))),
      Promise.all(Array.from({ length: SPACE_FILES }, (_, i) => load(`espace-${i + 1}`))),
      load("sonnette"),
      load("retour"),
    ]);
    bank = { ctx, out, keys, spaces, bell: bellBuf, ret };
  })().catch(() => {
    loading = null; // nouvel essai à la prochaine touche
  });
}

/** Sons chargés, ou null après avoir lancé leur chargement. */
function getBank(): Bank | null {
  if (!bank) loadBank();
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
  // Évite de répéter le même son.
  let i = Math.floor(Math.random() * list.length);
  if (i === lastKey && list.length > 1) i = (i + 1) % list.length;
  lastKey = i;
  play(list[i], 0, 0.85 + Math.random() * 0.15, 0.97 + Math.random() * 0.06);
}

function playReturn() {
  const b = getBank();
  if (!b) return;
  if (bell) play(b.bell, 0, 0.8);
  play(b.ret, bell ? 0.15 : 0);
}

export function setSoundsEnabled(on: boolean) {
  enabled = on;
  write(KEY, on ? "1" : "0");
  if (on) {
    loadBank();
    // Aperçu dès que les sons sont chargés.
    void loading?.then(() => playKey(false));
  }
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
 * Joue un son pour chaque caractère tapé dans un texte modifiable, et le retour
 * chariot pour Entrée. Les raccourcis (⌘, Ctrl) sont ignorés.
 */
export function initSounds() {
  if (enabled) loadBank();
  window.addEventListener(
    "keydown",
    (event) => {
      if (!enabled || event.isComposing || event.metaKey) return;
      // Sous Windows, AltGr équivaut à Ctrl+Alt : AltGr+0 (@) doit produire un
      // son.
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
