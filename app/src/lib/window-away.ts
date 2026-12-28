/**
 * Marks the page while its window isn't the one in use (`win-away` on the root element), so that
 * decoration stops being drawn behind other programs (styles/glass.css).
 */
export function watchWindowAway(win: Window = window): () => void {
  const root = win.document.documentElement;
  const away = () => root.classList.add("win-away");
  const back = () => root.classList.remove("win-away");
  if (!win.document.hasFocus()) away();
  win.addEventListener("blur", away);
  win.addEventListener("focus", back);
  return () => {
    win.removeEventListener("blur", away);
    win.removeEventListener("focus", back);
  };
}
