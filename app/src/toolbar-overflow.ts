// Barre d'outils sur une seule ligne : les boutons en surplus passent dans un
// panneau ouvert par « ⋮ ». Le panneau reste dans #toolbar, donc la gestion des
// clics et de l'état des boutons est inchangée.

import { ICONS } from "./icons";

import { t } from "./i18n";

export function setupToolbarOverflow(toolbar: HTMLElement) {
  const spacer = toolbar.querySelector<HTMLElement>(":scope > .spacer");
  // Éléments déplaçables, dans l'ordre d'origine.
  const items = [...toolbar.children].filter(
    (el): el is HTMLElement =>
      el instanceof HTMLElement && el !== spacer && !el.matches("select.edit-mode, input[type=file]"),
  );

  const more = document.createElement("button");
  more.type = "button";
  more.className = "toolbar-more";
  more.title = t("Plus d'options");
  more.innerHTML = ICONS.more;
  more.hidden = true;

  const panel = document.createElement("div");
  panel.className = "toolbar-more-panel";
  panel.hidden = true;

  toolbar.insertBefore(more, spacer);
  toolbar.append(panel);

  const place = () => {
    const r = more.getBoundingClientRect();
    panel.style.top = `${r.bottom + 6}px`;
    const width = panel.offsetWidth;
    panel.style.left = `${Math.max(8, Math.min(r.right - width, window.innerWidth - width - 8))}px`;
  };

  const close = () => {
    panel.hidden = true;
    more.classList.remove("active");
  };

  more.addEventListener("click", () => {
    if (!panel.hidden) return close();
    panel.hidden = false;
    more.classList.add("active");
    place();
  });

  // Un clic à l'extérieur ferme le panneau, sauf dans un menu ouvert depuis
  // celui-ci.
  document.addEventListener("mousedown", (event) => {
    const target = event.target as HTMLElement;
    if (panel.hidden || panel.contains(target) || more.contains(target)) return;
    if (target.closest(".popup, .font-picker, dialog")) return;
    close();
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !panel.hidden) close();
  });

  const visible = (el: HTMLElement) => !el.hidden && el.offsetWidth > 0;
  const fits = () => toolbar.scrollWidth <= toolbar.clientWidth + 1;

  function layout() {
    const wasOpen = !panel.hidden;
    panel.hidden = true;
    // Remet tous les éléments dans la barre, puis retire les derniers un à un.
    for (const el of items) toolbar.insertBefore(el, more);
    more.hidden = true;
    if (!fits()) {
      more.hidden = false;
      const inBar = [...items];
      while (inBar.length > 1 && !fits()) panel.prepend(inBar.pop()!);
      // Pas de séparateur en fin de barre.
      while (inBar.length && (inBar[inBar.length - 1].classList.contains("sep") || !visible(inBar[inBar.length - 1]))) {
        panel.prepend(inBar.pop()!);
      }
    }
    if (more.hidden) close();
    else if (wasOpen) {
      panel.hidden = false;
      place();
    }
  }

  let frame = 0;
  const schedule = () => {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(layout);
  };
  new ResizeObserver(schedule).observe(toolbar);
  // Les outils de tableau apparaissent selon la position du curseur. Les
  // attributs sont réécrits à chaque frappe, souvent à l'identique : seuls les
  // changements réels déclenchent une mesure.
  const observer = new MutationObserver((records) => {
    if (records.some((r) => r.oldValue !== (r.target as HTMLElement).getAttribute("hidden"))) schedule();
  });
  for (const el of items) observer.observe(el, { attributes: true, attributeFilter: ["hidden"], attributeOldValue: true });
  // Le chargement des polices modifie la largeur des textes.
  void document.fonts?.ready.then(schedule);
  layout();
  return { layout: schedule, close };
}
