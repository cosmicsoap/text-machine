// Mode sans distraction : estompe tous les paragraphes sauf celui du curseur.

import { Extension } from "@tiptap/core";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

export interface FocusParagraphOptions {
  isOn: () => boolean;
}

export const focusParagraphKey = new PluginKey("focusParagraph");

export const FocusParagraph = Extension.create<FocusParagraphOptions>({
  name: "focusParagraph",
  addOptions: () => ({ isOn: () => false }),
  addProseMirrorPlugins() {
    const isOn = this.options.isOn;
    return [
      new Plugin({
        key: focusParagraphKey,
        props: {
          decorations(state) {
            if (!isOn()) return DecorationSet.empty;
            const { $from } = state.selection;
            if ($from.depth < 1) return DecorationSet.empty;
            // Bloc de texte courant, y compris dans une liste ou un tableau.
            let depth = $from.depth;
            while (depth > 1 && !$from.node(depth).isTextblock) depth--;
            const start = $from.before(depth);
            const node = $from.node(depth);
            return DecorationSet.create(state.doc, [
              Decoration.node(start, start + node.nodeSize, { class: "is-current" }),
            ]);
          },
        },
      }),
    ];
  },
});
