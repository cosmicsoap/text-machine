// Édition > Couper, Copier, Coller, Coller sans mise en forme.
//
// ⌘X, ⌘C et ⌘V passent par le système, sans ce fichier. Depuis un menu,
// couper et copier se demandent au navigateur ; coller lui est interdit :
// c'est Rust qui lit le presse-papiers (src-tauri/src/presse_papiers.rs), et
// on rejoue un collage ordinaire, traité par l'éditeur comme ⌘V (post-it,
// images, tableaux…).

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

/** Une case de saisie (recherche, fenêtre, en-tête) a le curseur, pas le texte. */
function otherField(editor: Editor): boolean {
  const el = document.activeElement;
  if (!el || editor.view.dom.contains(el)) return false;
  return el.matches("input, textarea") || (el as HTMLElement).isContentEditable;
}

function replay(editor: Editor, data: DataTransfer) {
  editor.view.focus();
  editor.view.dom.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
}

/** Colle ce qui a été copié ; `plain` : le texte seul, au style du curseur. */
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

/** L'image copiée (capture d'écran…), en PNG. */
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
