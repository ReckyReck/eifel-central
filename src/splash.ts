// Splash screen at start (feedback #4): logo, name, version and a loading bar while the catalog and the plug-in
// pictures load (they used to pop in one by one for ~5 s). The markup is in ui/index.html, so it shows at once.

const el = (id: string) => document.getElementById(id);
const shownAt = Date.now();
let done = false;

export function splashVersion(v: string): void {
  const e = el("splash-version");
  if (e) e.textContent = `Version ${v}`;
}

/** 0..1 plus a short line under the bar */
export function splashProgress(fraction: number, text: string): void {
  if (done) return;
  const fill = el("splash-fill");
  if (fill) fill.style.width = `${Math.round(Math.max(0, Math.min(1, fraction)) * 100)}%`;
  const t = el("splash-text");
  if (t) t.textContent = text;
}

/** Fades the splash out (shown at least 0.7 s, so it does not just flash). */
export function hideSplash(): void {
  if (done) return;
  done = true;
  const s = el("splash");
  if (!s) return;
  const wait = Math.max(0, 700 - (Date.now() - shownAt));
  window.setTimeout(() => {
    s.classList.add("gone");
    window.setTimeout(() => s.remove(), 350);
  }, wait);
}

/** Loads the pictures into the browser cache; `onEach` after every one. Gives up after `timeoutMs`. */
export function preloadImages(urls: string[], onEach: (loaded: number, total: number) => void, timeoutMs = 8000): Promise<void> {
  const list = [...new Set(urls.filter(Boolean))];
  if (!list.length) return Promise.resolve();
  let loaded = 0;
  return new Promise((resolve) => {
    const timer = window.setTimeout(resolve, timeoutMs);
    for (const url of list) {
      const img = new Image();
      const finish = () => {
        loaded++;
        onEach(loaded, list.length);
        if (loaded === list.length) {
          window.clearTimeout(timer);
          resolve();
        }
      };
      img.onload = finish;
      img.onerror = finish; // a missing picture must not keep the splash up
      img.src = url;
    }
  });
}
