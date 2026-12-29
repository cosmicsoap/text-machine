// Édition > Couper, Copier, Coller, Coller sans mise en forme.
//
// ⌘X, ⌘C et ⌘V sont gérés par le système. Depuis un menu, la page ne peut pas
// lire le presse-papiers : Rust le lit (src-tauri/src/presse_papiers.rs), puis
// un événement de collage est simulé et traité par l'éditeur comme ⌘V.

import { invoke } from "@tauri-apps/api/core";
import type { Editor } from "@tiptap/core";

interface Copied {
  texte: string | null;
  html: string | null;
}

export function cutOrCopy(editor: Editor, what: "cut" | "copy") {
  editor.view.focus();
  document.execCommand(what);
}

/** Le focus est dans un champ de saisie, hors du texte. */
function otherField(editor: Editor): boolean {
  const el = document.activeElement;
  if (!el || editor.view.dom.contains(el)) return false;
  return el.matches("input, textarea") || (el as HTMLElement).isContentEditable;
}

function replay(editor: Editor, data: DataTransfer) {
  editor.view.focus();
  editor.view.dom.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
}

/** Colle le presse-papiers ; `plain` : sans mise en forme. */
export async function paste(editor: Editor, plain: boolean) {
  const copied = await invoke<Copied>("presse_papiers");
  const text = copied.texte ?? "";
  if (otherField(editor)) {
    if (text) document.execCommand("insertText", false, text);
    return;
  }
  const data = new DataTransfer();
  if (text) data.setData("text/plain", text);
  if (copied.html && !plain) data.setData("text/html", copied.html);
  if (!data.types.length) {
    if (plain) return;
    const image = await copiedImage();
    if (!image) return;
    data.items.add(image);
  }
  replay(editor, data);
}

/** Image copiée, en PNG. */
async function copiedImage(): Promise<File | null> {
  const bytes = await invoke<ArrayBuffer>("presse_papiers_image");
  if (bytes.byteLength <= 8) return null;
  const head = new DataView(bytes);
  const [width, height] = [head.getUint32(0, true), head.getUint32(4, true)];
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  canvas.getContext("2d")!.putImageData(new ImageData(new Uint8ClampedArray(bytes, 8), width, height), 0, 0);
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
  return blob && new File([blob], "image.png", { type: "image/png" });
}
