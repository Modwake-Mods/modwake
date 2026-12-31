const STYLE_ID = "mw-theme";

/** Replaces the user theme. Passing `null` restores the built-in look. */
export function applyThemeCss(css: string | null): void {
  let style = document.getElementById(STYLE_ID);
  if (css === null) {
    style?.remove();
    return;
  }
  if (!style) {
    style = document.createElement("style");
    style.id = STYLE_ID;
    document.head.append(style);
  }
  style.textContent = css;
}
