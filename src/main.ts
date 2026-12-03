// Eifel Mastering Central - start-up and state.

import { loadCatalog } from "./catalog.js";
import type { Plugin } from "./catalog.js";
import { runningDaws, systemInfo } from "./computer.js";
import { feedbackUrl, openFeedback } from "./feedback.js";
import type { FbContext, FbForm } from "./feedbackForm.js";
import { entryOf, hasContent, missingFields, newForm, readFiles, withAbout, withKind, withVersion, aboutOf } from "./feedbackForm.js";
import { clearDraft, copyText, ghConnectCancel, ghConnectPoll, ghConnectStart, ghDisconnect, ghStatus, inApp, loadDraft, saveDraft, sendFeedback } from "./github.js";
import { t } from "./i18n/index.js";
import type { Job } from "./install.js";
import { cancelInstall, installMany, removePlugins, targetOf } from "./install.js";
import type { PluginView } from "./state.js";
import { loadInstalled, loadSeen, loadSettings, rememberSeen, saveSettings, viewOf } from "./state.js";
import type { Actions, ViewState } from "./view.js";
import { anyRunning, installable, render, toast } from "./view.js";
import { hideSplash, preloadImages, splashProgress, splashVersion } from "./splash.js";

const root = document.getElementById("app");
if (!root) throw new Error("#app missing");

const state: ViewState = {
  load: null,
  views: [],
  filter: "all",
  search: "",
  settings: loadSettings(),
  settingsOpen: false,
  appVersion: "0.6.1",
  now: Date.now(),
  jobs: {},
  dialog: null,
  menu: null,
  daws: null,
  fb: null,
  gh: { state: "unknown" },
  os: null,
  centralUpdate: null,
  centralUpdateHidden: false,
  centralUpdating: null,
};

let plugins: Plugin[] = [];
/** the connect code is being confirmed: polling runs while this number is current */
let connectRun = 0;
let draftTimer: number | undefined;

const fbCtx = (): FbContext => ({ views: state.views, appVersion: state.appVersion, os: state.os });

/** The form changed: keep it as a draft (a few seconds later, so typing stays smooth). */
function keepDraft(): void {
  window.clearTimeout(draftTimer);
  draftTimer = window.setTimeout(() => {
    const f = state.fb?.form;
    if (f && hasContent(f)) void saveDraft(JSON.stringify({ v: 1, form: f }));
  }, 1500);
}

function setForm(f: FbForm, redraw = true): void {
  if (!state.fb) return;
  state.fb.form = f;
  if (state.fb.missing.length) state.fb.missing = missingFields(f).filter((k) => state.fb!.missing.includes(k));
  keepDraft();
  if (redraw) update();
}

async function refreshGh(): Promise<void> {
  if (!inApp()) {
    state.gh = { state: "disconnected" };
    return update();
  }
  const st = await ghStatus();
  if (state.gh.state === "connecting") return; // do not interrupt a running connect
  state.gh = st.connected && st.login ? { state: "connected", login: st.login } : { state: "disconnected" };
  update();
}

async function pollConnect(run: number, interval: number): Promise<void> {
  await new Promise((r) => setTimeout(r, Math.max(1, interval) * 1000));
  if (run !== connectRun || state.gh.state !== "connecting") return;
  if (Date.now() > state.gh.expiresAt) {
    void ghConnectCancel();
    state.gh = { state: "disconnected", message: t("gh.expired") };
    return update();
  }
  const r = await ghConnectPoll();
  if (run !== connectRun) return;
  switch (r.state) {
    case "pending":
      return pollConnect(run, r.interval);
    case "connected":
      state.gh = { state: "connected", login: r.login };
      if (state.fb?.error?.kind === "auth") state.fb.error = null;
      toast(t("toast.connected", { login: r.login }), "green", 6000);
      return update();
    case "expired":
      state.gh = { state: "disconnected", message: t("gh.expired") };
      return update();
    case "denied":
      state.gh = { state: "disconnected", message: t("gh.denied") };
      return update();
    case "failed":
      state.gh = { state: "disconnected", message: r.message };
      return update();
  }
}

const seenAtStart = loadSeen();

/** false (and a message) if a job is still running */
function free(): boolean {
  if (anyRunning(state.jobs)) {
    toast(t("toast.busy"));
    return false;
  }
  return true;
}

const actions: Actions = {
  setFilter(f) {
    state.filter = f;
    update();
  },
  setSearch(s) {
    state.search = s;
    update();
  },
  openSettings(open) {
    state.settingsOpen = open;
    state.menu = null;
    update();
  },
  changeSettings(s) {
    const switchedOn = s.checkAtStart && !state.settings.checkAtStart;
    state.settings = s;
    saveSettings(s);
    update();
    // switching "Check at start" on looks for a newer Central right away (feedback #13)
    if (switchedOn) void checkCentral();
  },
  retry() {
    void refresh();
  },
  install(v) {
    if (!free()) return;
    if (!targetOf(v.plugin, state.settings, v.installed, false).formats.length) return toast(t("toast.noFormats"));
    // Safeguard: a copy that Central did not install is only replaced after asking.
    if (v.installed && !v.installed.byCentral) return openDialog({ kind: "replace", view: v });
    void runInstall([{ view: v, keepPlace: false }]);
  },
  update(v) {
    if (free()) openDialog({ kind: "update", views: [v], mode: "update" });
  },
  updateAll() {
    const views = state.views.filter((v) => v.status === "update");
    if (views.length && free()) openDialog({ kind: "update", views, mode: "update" });
  },
  installAll() {
    const views = installable(state.views);
    if (views.length && free()) openDialog({ kind: "update", views, mode: "install" });
  },
  centralDownload() {
    const u = state.centralUpdate;
    if (!u) return;
    void openFeedback(u.url).then((r) => (r.ok ? toast(t("toast.centralDownload"), "amber", 10000) : toast(t("toast.feedbackFailed", { message: r.message }), "red", 8000)));
  },
  centralInstall() {
    const u = state.centralUpdate;
    const tauri = window.__TAURI__;
    if (!u || !u.canInstall || !tauri || state.centralUpdating || !free()) return;
    state.centralUpdating = { phase: "download", done: 0, total: 0 };
    update();
    void (async () => {
      let unlisten: (() => void) | undefined;
      try {
        unlisten = await tauri.event?.listen<{ phase: "download" | "install"; done: number; total: number }>("central-update-progress", (e) => {
          state.centralUpdating = e.payload;
          update();
        });
      } catch {
        /* no progress: the bar just waits */
      }
      try {
        // on success Central restarts (Mac) or closes for the Setup (Windows): nothing after this runs then
        await tauri.core.invoke("central_install_update");
      } catch (e) {
        state.centralUpdating = null;
        // keep the way out: the release page
        if (state.centralUpdate) state.centralUpdate = { ...state.centralUpdate, canInstall: false };
        toast(t("toast.centralUpdateFailed", { message: typeof e === "string" ? e : "it did not work" }), "red", 15000);
        update();
      } finally {
        unlisten?.();
      }
    })();
  },
  centralLater() {
    state.centralUpdateHidden = true;
    update();
  },
  reinstall(v) {
    if (free()) openDialog({ kind: "update", views: [v], mode: "reinstall" });
  },
  whatsNew(v) {
    openDialog({ kind: "whatsNew", view: v });
  },
  remove(v) {
    if (free() && v.installed) openDialog({ kind: "remove", views: [v], all: false });
  },
  uninstallAll() {
    const views = state.views.filter((v) => v.installed);
    if (!views.length || !free()) return;
    state.settingsOpen = false;
    openDialog({ kind: "remove", views, all: true });
  },
  answer(ok) {
    const d = state.dialog;
    state.dialog = null;
    update();
    if (!ok || !d) return;
    if (d.kind === "replace") void runInstall([{ view: d.view, keepPlace: false }]);
    else if (d.kind === "update") void runInstall(d.views.map((view) => ({ view, keepPlace: d.mode !== "install" })));
    else if (d.kind === "whatsNew") actions.update(d.view);
    else if (d.kind === "remove") void runRemove(d.views);
  },
  cancelInstall() {
    void cancelInstall();
  },
  toggleMenu(id) {
    if (state.menu === id) return;
    state.menu = id;
    update();
  },
  feedback(kind, v) {
    state.menu = null;
    if (state.fb) return update();
    void (async () => {
      // an unsent report comes back first - nothing gets lost
      const draft = await loadDraft();
      let form: FbForm | null = null;
      if (draft) {
        try {
          const d = JSON.parse(draft) as { v?: number; form?: FbForm };
          if (d.v === 1 && d.form) form = { ...newForm(d.form.kind, fbCtx()), ...d.form };
        } catch {
          form = null;
        }
      }
      state.fb = { form: form ?? newForm(kind, fbCtx(), v), sending: false, missing: [], result: null, error: null, restored: !!form };
      update();
      void refreshGh();
    })();
  },
  fbClose() {
    const f = state.fb?.form;
    if (state.fb && !state.fb.result && f && hasContent(f)) {
      window.clearTimeout(draftTimer);
      void saveDraft(JSON.stringify({ v: 1, form: f })).then((ok) => ok && toast(t("toast.draftKept")));
    }
    state.fb = null;
    update();
  },
  fbInput(key, value) {
    if (state.fb) setForm({ ...state.fb.form, [key]: value }, false);
  },
  fbVersion(value) {
    // the title's prefix follows the version - but only redraw when leaving the field, so typing stays smooth
    if (!state.fb) return;
    const f = withVersion(state.fb.form, value, fbCtx());
    const titleEl = document.querySelector<HTMLInputElement>('[data-focus="title"]');
    if (titleEl && titleEl.value !== f.title) titleEl.value = f.title;
    setForm(f, false);
  },
  fbChoose(key, value) {
    if (state.fb) setForm({ ...state.fb.form, [key]: value });
  },
  fbKind(kind) {
    if (state.fb) setForm(withKind(state.fb.form, kind, fbCtx()));
  },
  fbAbout(value) {
    if (state.fb) setForm(withAbout(state.fb.form, value, fbCtx()));
  },
  fbSystemInfo(on) {
    if (state.fb) setForm({ ...state.fb.form, systemInfo: on });
  },
  fbAddFiles(files) {
    if (!state.fb || !files.length) return;
    void readFiles(files, state.fb.form.files.length).then(({ files: got, problems }) => {
      if (!state.fb) return;
      if (problems.length) toast(problems.join(" "), "red", 7000);
      if (got.length) setForm({ ...state.fb.form, files: [...state.fb.form.files, ...got] });
    });
  },
  fbRemoveFile(i) {
    if (state.fb) setForm({ ...state.fb.form, files: state.fb.form.files.filter((_, j) => j !== i) });
  },
  fbSend() {
    const fb = state.fb;
    if (!fb || fb.sending) return;
    const missing = missingFields(fb.form);
    fb.missing = missing;
    fb.error = null;
    if (missing.length) return update();
    if (state.gh.state !== "connected") return update();
    fb.sending = true;
    update();
    const form = fb.form;
    void sendFeedback(entryOf(form, fbCtx())).then(async (r) => {
      if (state.fb !== fb) return;
      fb.sending = false;
      if (r.kind === "ok") {
        window.clearTimeout(draftTimer);
        await clearDraft();
        fb.result = { number: r.number, url: r.url };
        fb.restored = false;
        toast(t("toast.feedbackSent", { n: r.number }), "green", 6000);
      } else {
        // the draft stays until sending worked
        await saveDraft(JSON.stringify({ v: 1, form }));
        fb.error = { kind: r.kind, message: r.message };
        if (r.kind === "auth") state.gh = { state: "disconnected" };
      }
      update();
    });
  },
  fbBrowser() {
    const fb = state.fb;
    if (!fb) return;
    const f = fb.form;
    const about = aboutOf(f.about, state.views);
    const version = f.version.trim() || state.appVersion;
    void openFeedback(feedbackUrl(f.kind, { name: about.name, version, label: about.label ?? "" }, state.os)).then((r) =>
      r.ok ? toast(t("toast.feedbackOpened"), "green", 6000) : toast(t("toast.feedbackFailed", { message: r.message }), "red", 8000),
    );
  },
  fbDiscardDraft() {
    if (!state.fb) return;
    window.clearTimeout(draftTimer);
    void clearDraft();
    state.fb = { form: newForm(state.fb.form.kind, fbCtx()), sending: false, missing: [], result: null, error: null, restored: false };
    update();
  },
  fbOpenResult() {
    const r = state.fb?.result;
    if (r) void openFeedback(r.url);
  },
  fbAnother() {
    if (!state.fb) return;
    state.fb = { form: newForm(state.fb.form.kind, fbCtx()), sending: false, missing: [], result: null, error: null, restored: false };
    update();
  },
  ghConnect() {
    void (async () => {
      const run = ++connectRun;
      const r = await ghConnectStart();
      if (run !== connectRun) return;
      if ("error" in r) {
        state.gh = { state: "disconnected", message: r.error };
        return update();
      }
      state.gh = { state: "connecting", code: r.userCode, uri: r.verificationUri, expiresAt: Date.now() + r.expiresIn * 1000 };
      update();
      void pollConnect(run, r.interval);
    })();
  },
  ghCancel() {
    connectRun++;
    void ghConnectCancel();
    state.gh = { state: "disconnected" };
    update();
  },
  ghCopyOpen() {
    if (state.gh.state !== "connecting") return;
    const { code, uri } = state.gh;
    void copyText(code).then((ok) => toast(t(ok ? "toast.codeCopied" : "toast.codeNotCopied"), "amber", 8000));
    void openFeedback(uri.startsWith("https://github.com/login/device") ? "https://github.com/login/device" : uri);
  },
  ghDisconnect() {
    void ghDisconnect().then(() => {
      state.gh = { state: "disconnected" };
      toast(t("toast.disconnected"));
      update();
    });
  },
};

function openDialog(d: NonNullable<ViewState["dialog"]>): void {
  state.dialog = d;
  state.menu = null;
  update();
  void checkDaws(); // the dialog's DAW warning should be current
}

/** Installs / updates the given plug-ins in one job (one password prompt for all). */
async function runInstall(items: Array<{ view: PluginView; keepPlace: boolean }>): Promise<void> {
  if (!free()) return;
  state.jobs = {};
  for (const { view } of items) state.jobs[view.plugin.id] = { id: view.plugin.id, phase: "queued", fraction: 0, done: 0, total: 0 };
  update();
  const outcome = await installMany(items, state.settings, (j: Job) => {
    state.jobs[j.id] = j;
    update();
  });
  const nameOf = (id: string) => items.find((i) => i.view.plugin.id === id)?.view.plugin.name ?? id;
  if (outcome.kind === "ok") {
    for (const r of outcome.installed) state.jobs[r.id] = { id: r.id, phase: "done", fraction: 1, done: 1, total: 1 };
    for (const f of outcome.failed) state.jobs[f.id] = { id: f.id, phase: "error", fraction: 1, done: 0, total: 0, message: f.message };
    // plug-ins that were left out (no format to install) do not keep a "Waiting" chain
    for (const id of Object.keys(state.jobs)) if (state.jobs[id]!.phase === "queued") delete state.jobs[id];
    const ok = outcome.installed;
    const bad = outcome.failed;
    if (items.length === 1 && ok[0]) {
      const formats = ok[0].formats.map((f) => f.toUpperCase()).join(", ");
      toast(t("toast.installed", { name: nameOf(ok[0].id), version: ok[0].version, formats }), "green", 8000);
    } else if (items.length === 1 && bad[0]) {
      toast(t("toast.failed", { name: nameOf(bad[0].id), message: bad[0].message }), "red", 15000);
    } else if (!bad.length) {
      toast(t("toast.updatedMany", { n: ok.length }), "green", 8000);
    } else {
      toast(t("toast.someFailed", { ok: ok.length, n: bad.length, names: bad.map((f) => nameOf(f.id)).join(", ") }), "red", 15000);
    }
  } else if (outcome.kind === "cancelled") {
    state.jobs = {};
    toast(t("toast.cancelled"));
  } else if (outcome.kind === "busy") {
    state.jobs = {};
    toast(t("toast.busy"));
  } else {
    state.jobs = {};
    const first = items[0]!.view.plugin;
    for (const { view } of items) state.jobs[view.plugin.id] = { id: view.plugin.id, phase: "error", fraction: 1, done: 0, total: 0, message: outcome.message };
    toast(t("toast.failed", { name: items.length === 1 ? first.name : "Central", message: outcome.message }), "red", 15000);
  }
  await reloadInstalled();
}

/** Removes the given plug-ins (every copy found), one password prompt for all. */
async function runRemove(views: PluginView[]): Promise<void> {
  if (!free()) return;
  state.jobs = {};
  for (const v of views) state.jobs[v.plugin.id] = { id: v.plugin.id, phase: "remove", fraction: 0.5, done: 0, total: 0 };
  update();
  const outcome = await removePlugins(views);
  state.jobs = {};
  if (outcome.kind === "ok") {
    const one = views.length === 1 ? views[0] : undefined;
    toast(one ? t("toast.removed", { name: one.plugin.name }) : t("toast.removedMany", { n: outcome.removed.length }), "green", 8000);
  } else if (outcome.kind === "cancelled") toast(t("toast.cancelled"));
  else if (outcome.kind === "busy") toast(t("toast.busy"));
  else toast(t("toast.removeFailed", { message: outcome.message }), "red", 15000);
  await reloadInstalled();
}

async function reloadInstalled(): Promise<void> {
  const installed = await loadInstalled(plugins);
  state.views = plugins.map((p) => viewOf(p, installed, seenAtStart));
  update();
}

function update(): void {
  state.now = Date.now();
  render(root!, state, actions);
}

async function refresh(step?: (what: "installed") => void): Promise<void> {
  state.load = null;
  update();
  const load = await loadCatalog();
  state.load = load;
  const catalog = load.kind === "ok" || load.kind === "cached" ? load.catalog : load.kind === "schema" ? load.cached?.catalog : undefined;
  plugins = catalog?.plugins ?? [];
  step?.("installed");
  const installed = await loadInstalled(plugins);
  state.views = plugins.map((p) => viewOf(p, installed, seenAtStart));
  if (load.kind === "ok") rememberSeen(plugins.map((p) => p.id), seenAtStart); // "New" only for this start
  update();
}

/** Which DAWs are open (footer LED, warnings in the dialogs). Redraws only when that changed. */
async function checkDaws(): Promise<void> {
  const daws = await runningDaws();
  if (JSON.stringify(daws) === JSON.stringify(state.daws)) return;
  state.daws = daws;
  update();
}

document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape") return;
  if (state.menu) actions.toggleMenu(null);
  else if (state.settingsOpen) actions.openSettings(false);
  else if (state.fb) actions.fbClose();
  else if (state.dialog) actions.answer(false);
});
// Pictures dragged onto the window (feedback #14): never let the webview open the file or type its path into a text
// field. With the feedback form open, every dropped picture goes to its screenshots, wherever it lands.
const hasFiles = (e: DragEvent) => Array.from(e.dataTransfer?.types ?? []).includes("Files");
document.addEventListener("dragover", (e) => {
  if (!hasFiles(e)) return;
  e.preventDefault();
  if (e.dataTransfer) e.dataTransfer.dropEffect = state.fb && !state.fb.result ? "copy" : "none";
});
document.addEventListener("drop", (e) => {
  if (!hasFiles(e)) return;
  const handled = e.defaultPrevented; // the screenshot area took it already
  e.preventDefault();
  if (!handled && state.fb && !state.fb.result) actions.fbAddFiles(Array.from(e.dataTransfer?.files ?? []));
});
// a click anywhere outside the open menu closes it
document.addEventListener("click", (e) => {
  if (!state.menu) return;
  const wrap = (e.target as Element | null)?.closest?.(".menu-wrap");
  if (!wrap || wrap.getAttribute("data-menu") !== state.menu) actions.toggleMenu(null);
});
setInterval(update, 60000); // keeps "checked 3 min ago" current
if (window.__TAURI__) setInterval(() => void checkDaws(), 5000);

/** Is there a newer Central? (feedback #3; only with Settings > "Check at start") */
async function checkCentral(): Promise<void> {
  if (!state.settings.checkAtStart || !window.__TAURI__) return;
  try {
    const u = await window.__TAURI__.core.invoke<{ version: string; url: string; asset: string | null; canInstall: boolean } | null>("central_update");
    if (u) {
      state.centralUpdate = u;
      update();
    }
  } catch {
    /* offline / GitHub busy: stay quiet */
  }
}

void (async () => {
  splashVersion(state.appVersion);
  splashProgress(0.08, t("splash.catalog"));
  try {
    const v = await window.__TAURI__?.app?.getVersion();
    if (v) state.appVersion = v;
  } catch {
    /* outside the app (preview): keep the default */
  }
  splashVersion(state.appVersion);
  void systemInfo().then((s) => {
    state.os = s;
    update();
  });
  void checkDaws();
  void refreshGh();
  void checkCentral();
  splashProgress(0.15, t("splash.catalog"));
  await refresh(() => splashProgress(0.35, t("splash.installed")));
  // the pictures load behind the splash, so the list appears complete (feedback #4)
  const pictures = plugins.map((p) => p.image ?? "").filter(Boolean);
  splashProgress(0.45, t("splash.pictures", { n: 0, total: pictures.length }));
  await preloadImages(pictures, (n, total) => splashProgress(0.45 + 0.55 * (n / total), t("splash.pictures", { n, total })));
  splashProgress(1, t("splash.ready"));
  hideSplash();
  if (await loadDraft()) toast(t("toast.draftWaiting"), "amber", 8000);
})();

