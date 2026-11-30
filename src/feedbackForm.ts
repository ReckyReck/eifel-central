// The feedback form inside Central (0.5.0). Fields and choices are those of the live GitHub forms in
// ReckyReck/eifel-feedback (bug.yml, feature.yml, idea.yml), so a report sent from here looks like one made on
// github.com. Required fields are checked here before sending (GitHub does not enforce them in private repos).

import { display, h, led, screws, sectionLine } from "./dom.js";
import type { FeedbackEntry, FeedbackKind } from "./github.js";
import { t } from "./i18n/index.js";
import type { PluginView } from "./state.js";

export interface FbFile {
  name: string;
  size: number;
  /** base64 */
  data: string;
  /** "image/png" / "image/jpeg" (for the thumbnail) */
  type: string;
}

export interface FbForm {
  kind: FeedbackKind;
  /** "plugin:<catalog id>", "central", "other", "new" (idea only), "general" (idea only) */
  about: string;
  version: string;
  daw: string;
  pluginFormat: string;
  title: string;
  /** the prefix Central put into the title last time; replaced while the tester has not typed more */
  titleAuto: string;
  text: string;
  why: string;
  frequency: string;
  importance: string;
  systemInfo: boolean;
  files: FbFile[];
  /** Stage 3 (relay) only - built, hidden in 0.5.0 */
  contactName: string;
  contactEmail: string;
}

export interface FbState {
  form: FbForm;
  sending: boolean;
  /** field keys that are missing (red frame) */
  missing: string[];
  result: { number: number; url: string } | null;
  error: { kind: string; message: string } | null;
  /** the form came back from an unsent draft */
  restored: boolean;
}

export type GhView =
  | { state: "unknown" }
  | { state: "disconnected"; message?: string }
  | { state: "connecting"; code: string; uri: string; expiresAt: number }
  | { state: "connected"; login: string };

/** Stage 3 (relay for users without GitHub): name / e-mail fields and privacy note. Off until Recky orders it. */
export const SHOW_RELAY_FIELDS = false;

export const MAX_FILES = 3;
export const MAX_FILE_BYTES = 5 * 1024 * 1024;

export const FORMATS = ["AU", "VST3", "not relevant (Central)"] as const;
export const FREQUENCIES = ["Always", "Sometimes", "Once"] as const;
export const IMPORTANCE = ["Nice to have", "Would really help", "Badly missing"] as const;

const PREFIX: Record<FeedbackKind, string> = { bug: "[Bug]", feature: "[Feature]", idea: "[Idea]" };
const CENTRAL = "Eifel Mastering Central";

export interface FbContext {
  views: PluginView[];
  appVersion: string;
  /** "macOS 26.1 (Apple Silicon)" or null */
  os: string | null;
}

/** The About choices in the order of the GitHub form's dropdown. */
export function aboutChoices(kind: FeedbackKind, views: PluginView[]): Array<{ value: string; label: string }> {
  const plugins = [...views].sort((a, b) => a.plugin.name.localeCompare(b.plugin.name)).map((v) => ({ value: `plugin:${v.plugin.id}`, label: v.plugin.name }));
  if (kind === "idea") return [{ value: "new", label: "New plug-in" }, ...plugins, { value: "central", label: CENTRAL }, { value: "general", label: "General" }];
  return [...plugins, { value: "central", label: CENTRAL }, { value: "other", label: "Other / several" }];
}

/** Dropdown text and label for an About value. */
export function aboutOf(value: string, views: PluginView[]): { name: string; label: string | null; view?: PluginView } {
  if (value.startsWith("plugin:")) {
    const v = views.find((x) => x.plugin.id === value.slice(7));
    if (v) return { name: v.plugin.name, label: `plugin: ${v.plugin.id}`, view: v };
  }
  switch (value) {
    case "central":
      return { name: CENTRAL, label: "app: central" };
    case "new":
      return { name: "New plug-in", label: "plugin: new" };
    case "general":
      return { name: "General", label: null };
    default:
      return { name: "Other / several", label: null };
  }
}

function versionFor(value: string, ctx: FbContext): string {
  if (value === "central") return ctx.appVersion;
  const v = aboutOf(value, ctx.views).view;
  return v ? (v.installed?.version && /^\d+\.\d+\.\d+$/.test(v.installed.version) ? v.installed.version : v.plugin.latest.version) : "";
}

function formatFor(value: string, ctx: FbContext): string {
  if (value === "central") return "not relevant (Central)";
  const inst = aboutOf(value, ctx.views).view?.installed;
  return inst && inst.formats.length === 1 ? inst.formats[0]!.toUpperCase() : "";
}

export function titlePrefix(f: Pick<FbForm, "kind" | "about" | "version">, views: PluginView[]): string {
  const { name } = aboutOf(f.about, views);
  if (f.about === "other" || f.about === "general") return `${PREFIX[f.kind]} `;
  if (f.kind === "idea") return `${PREFIX[f.kind]} ${name}: `;
  return `${PREFIX[f.kind]} ${name}${f.version.trim() ? ` ${f.version.trim()}` : ""}: `;
}

/** Puts the new prefix into the title as long as the tester has not written their own title yet. */
function retitle(f: FbForm, views: PluginView[]): FbForm {
  const prefix = titlePrefix(f, views);
  const untouched = f.title === f.titleAuto || f.title.trim() === "" || f.title.trim() === f.titleAuto.trim();
  if (untouched) return { ...f, title: prefix, titleAuto: prefix };
  // keep what they typed after the old prefix
  if (f.titleAuto && f.title.startsWith(f.titleAuto)) return { ...f, title: prefix + f.title.slice(f.titleAuto.length), titleAuto: prefix };
  return { ...f, titleAuto: prefix };
}

export function newForm(kind: FeedbackKind, ctx: FbContext, view?: PluginView): FbForm {
  const about = view ? `plugin:${view.plugin.id}` : "central";
  const f: FbForm = {
    kind,
    about,
    version: versionFor(about, ctx),
    daw: "",
    pluginFormat: kind === "bug" ? formatFor(about, ctx) : "",
    title: "",
    titleAuto: "",
    text: "",
    why: "",
    frequency: "",
    importance: "",
    systemInfo: true,
    files: [],
    contactName: "",
    contactEmail: "",
  };
  return retitle(f, ctx.views);
}

export function withKind(f: FbForm, kind: FeedbackKind, ctx: FbContext): FbForm {
  let about = f.about;
  if (kind !== "idea" && (about === "new" || about === "general")) about = "other";
  return retitle({ ...f, kind, about }, ctx.views);
}

export function withAbout(f: FbForm, about: string, ctx: FbContext): FbForm {
  const version = versionFor(about, ctx);
  return retitle({ ...f, about, version: version || (about === f.about ? f.version : ""), pluginFormat: f.kind === "bug" ? formatFor(about, ctx) : f.pluginFormat }, ctx.views);
}

export function withVersion(f: FbForm, version: string, ctx: FbContext): FbForm {
  return retitle({ ...f, version }, ctx.views);
}

/** true if the tester has written anything worth keeping as a draft */
export function hasContent(f: FbForm): boolean {
  return f.text.trim() !== "" || f.why.trim() !== "" || f.files.length > 0 || f.daw.trim() !== "" || (f.title.trim() !== "" && f.title.trim() !== f.titleAuto.trim());
}

/** Keys of the missing required fields (same rules as the Rust side). */
export function missingFields(f: FbForm): string[] {
  const m: string[] = [];
  const title = f.title.trim();
  if (!title || title.endsWith(":") || title === f.titleAuto.trim()) m.push("title");
  if (!f.text.trim()) m.push("text");
  if (f.kind === "bug" && !f.version.trim()) m.push("version");
  return m;
}

/** "System info" block: Central, the system and every installed plug-in. */
export function systemInfoText(ctx: FbContext): string {
  const lines = [`${CENTRAL} ${ctx.appVersion}${ctx.os ? ` · ${ctx.os}` : ""}`];
  for (const v of [...ctx.views].sort((a, b) => a.plugin.name.localeCompare(b.plugin.name))) {
    if (!v.installed) continue;
    const where = v.installed.location ? ` · ${v.installed.location === "system" ? "all users" : "only me"}` : "";
    lines.push(`${v.plugin.name} ${v.installed.version} (${v.installed.formats.map((x) => x.toUpperCase()).join(", ")}${where})${v.installed.byCentral ? "" : " - not installed by Central"}`);
  }
  if (lines.length === 1) lines.push("No Recky's plug-ins installed.");
  return lines.join("\n");
}

export function entryOf(f: FbForm, ctx: FbContext): FeedbackEntry {
  const about = aboutOf(f.about, ctx.views);
  return {
    kind: f.kind,
    about: about.name,
    aboutLabel: about.label,
    title: f.title.trim(),
    version: f.kind === "idea" ? "" : f.version.trim(),
    daw: f.kind === "bug" ? f.daw.trim() : "",
    pluginFormat: f.kind === "bug" ? f.pluginFormat : "",
    text: f.text,
    why: f.kind === "feature" ? f.why : "",
    frequency: f.kind === "bug" ? f.frequency : "",
    importance: f.kind === "feature" ? f.importance : "",
    systemInfo: f.systemInfo ? systemInfoText(ctx) : null,
    attachments: f.files.map((x) => ({ name: x.name, data: x.data })),
    contactName: SHOW_RELAY_FIELDS && f.contactName.trim() ? f.contactName.trim() : null,
    contactEmail: SHOW_RELAY_FIELDS && f.contactEmail.trim() ? f.contactEmail.trim() : null,
  };
}

/** Reads picked / dropped / pasted pictures; refuses what the Rust side would refuse. */
export async function readFiles(files: File[], already: number): Promise<{ files: FbFile[]; problems: string[] }> {
  const out: FbFile[] = [];
  const problems: string[] = [];
  for (const file of files) {
    if (already + out.length >= MAX_FILES) {
      problems.push(t("fb.tooMany"));
      break;
    }
    const isPic = /^image\/(png|jpeg)$/.test(file.type) || /\.(png|jpe?g)$/i.test(file.name);
    if (!isPic) {
      problems.push(t("fb.notPicture", { name: file.name }));
      continue;
    }
    if (file.size > MAX_FILE_BYTES) {
      problems.push(t("fb.tooBig", { name: file.name }));
      continue;
    }
    const bytes = new Uint8Array(await file.arrayBuffer());
    let bin = "";
    for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    out.push({ name: file.name || "screenshot.png", size: file.size, data: btoa(bin), type: /\.jpe?g$/i.test(file.name) || file.type === "image/jpeg" ? "image/jpeg" : "image/png" });
  }
  return { files: out, problems };
}

// ---- view -----------------------------------------------------------------------------------------------------------

export interface FbActions {
  fbClose(): void;
  /** typing: stores the value, no redraw */
  fbInput(key: "daw" | "title" | "text" | "why" | "contactName" | "contactEmail", value: string): void;
  fbVersion(value: string): void;
  fbChoose(key: "pluginFormat" | "frequency" | "importance", value: string): void;
  fbKind(kind: FeedbackKind): void;
  fbAbout(value: string): void;
  fbSystemInfo(on: boolean): void;
  fbAddFiles(files: File[]): void;
  fbRemoveFile(i: number): void;
  fbSend(): void;
  fbBrowser(): void;
  fbDiscardDraft(): void;
  fbOpenResult(): void;
  fbAnother(): void;
  ghConnect(): void;
  ghCancel(): void;
  ghCopyOpen(): void;
  ghDisconnect(): void;
}

function btn(label: string, kind: "primary" | "secondary" | "unlit" | "danger", onclick?: () => void, disabled = false): HTMLButtonElement {
  return h("button", { class: `btn btn-${kind}`, type: "button", disabled, onclick: onclick ? () => onclick() : undefined }, label);
}

/** "Connected as @login" / device code / connect key - in the form and in Settings. */
export function connectBox(gh: GhView, a: FbActions, place: "form" | "settings"): HTMLElement {
  switch (gh.state) {
    case "connected":
      return h(
        "div",
        { class: "row gh-row" },
        led("green"),
        h("span", { class: "gh-who" }, t("gh.connectedAs", { login: gh.login })),
        h("span", { class: "spacer" }),
        btn(t("gh.disconnect"), "secondary", a.ghDisconnect),
      );
    case "connecting":
      return h(
        "div",
        { class: "gh-connect" },
        h("p", {}, t("gh.enterCode")),
        h("div", { class: "row" }, display(gh.code, "amber"), btn(t("gh.copyOpen"), "primary", a.ghCopyOpen), btn(t("gh.cancel"), "secondary", a.ghCancel)),
        h("p", { class: "note" }, led("amber", "blink"), " ", t("gh.waiting")),
      );
    default:
      return h(
        "div",
        { class: "gh-connect" },
        place === "form" ? h("p", { class: "gh-need" }, t("gh.needConnect")) : null,
        h("p", { class: "note" }, t("gh.explain")),
        gh.state === "disconnected" && gh.message ? h("p", { class: "warn" }, led("red"), h("span", {}, gh.message)) : null,
        h("div", { class: "row" }, led("off"), h("span", { class: "gh-who dim" }, t("gh.notConnected")), h("span", { class: "spacer" }), btn(t(place === "form" ? "gh.connectTester" : "gh.connect"), "primary", a.ghConnect, gh.state === "unknown")),
      );
  }
}

function labelled(label: string, required: boolean, control: HTMLElement, wide = false): HTMLElement {
  return h("label", { class: `fb-field ${wide ? "wide" : ""}` }, h("span", { class: "tiny-label" }, label, required ? h("span", { class: "req" }, " *") : null), control);
}

function select(key: string, value: string, options: Array<{ value: string; label: string }>, onchange: (v: string) => void, missing: boolean): HTMLSelectElement {
  const el = h("select", { class: `fb-input ${missing ? "missing" : ""}`, "data-focus": key, onchange: (e: Event) => onchange((e.target as HTMLSelectElement).value) }, ...options.map((o) => h("option", { value: o.value }, o.label)));
  el.value = value;
  return el;
}

function input(key: string, value: string, placeholder: string, oninput: (v: string) => void, missing: boolean, onchange?: (v: string) => void): HTMLInputElement {
  const el = h("input", {
    class: `fb-input ${missing ? "missing" : ""}`,
    type: "text",
    placeholder,
    spellcheck: "false",
    "data-focus": key,
    oninput: (e: Event) => oninput((e.target as HTMLInputElement).value),
    onchange: onchange ? (e: Event) => onchange((e.target as HTMLInputElement).value) : undefined,
  });
  el.value = value;
  return el;
}

function area(key: string, value: string, placeholder: string, oninput: (v: string) => void, missing: boolean, rows: number): HTMLTextAreaElement {
  const el = h("textarea", { class: `fb-input ${missing ? "missing" : ""}`, rows, placeholder, "data-focus": key, oninput: (e: Event) => oninput((e.target as HTMLTextAreaElement).value) });
  el.value = value;
  return el;
}

const kb = (n: number) => (n >= 1024 * 1024 ? `${(n / 1024 / 1024).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`);

function screenshots(f: FbForm, a: FbActions): HTMLElement {
  const picker = h("input", {
    type: "file",
    accept: "image/png,image/jpeg",
    multiple: true,
    class: "fb-file",
    onchange: (e: Event) => {
      const el = e.target as HTMLInputElement;
      a.fbAddFiles(Array.from(el.files ?? []));
      el.value = "";
    },
  });
  const zone = h(
    "div",
    {
      class: "fb-drop",
      ondragover: (e: Event) => {
        e.preventDefault();
        (e.currentTarget as HTMLElement).classList.add("over");
      },
      ondragleave: (e: Event) => (e.currentTarget as HTMLElement).classList.remove("over"),
      ondrop: (e: Event) => {
        e.preventDefault();
        (e.currentTarget as HTMLElement).classList.remove("over");
        a.fbAddFiles(Array.from((e as DragEvent).dataTransfer?.files ?? []));
      },
    },
    f.files.length < MAX_FILES
      ? h("span", {}, t("fb.dropHere"), " ", h("button", { class: "linkish", type: "button", onclick: () => picker.click() }, t("fb.choose")))
      : h("span", { class: "dim" }, t("fb.tooMany")),
    picker,
  );
  const thumbs = f.files.map((file, i) =>
    h(
      "div",
      { class: "fb-thumb" },
      h("img", { src: `data:${file.type};base64,${file.data}`, alt: file.name }),
      h("span", { class: "fb-thumb-name" }, file.name, h("span", { class: "dim" }, ` · ${kb(file.size)}`)),
      h("button", { class: "fb-thumb-x", type: "button", "aria-label": t("fb.removeFile", { name: file.name }), onclick: () => a.fbRemoveFile(i) }, "×"),
    ),
  );
  return h("div", { class: "fb-shots" }, zone, thumbs.length ? h("div", { class: "fb-thumbs" }, ...thumbs) : null);
}

export function feedbackPanel(fb: FbState, gh: GhView, ctx: FbContext, a: FbActions): HTMLElement {
  const f = fb.form;
  const miss = (k: string) => fb.missing.includes(k);
  const connected = gh.state === "connected";
  const backdrop = (inner: HTMLElement) => h("div", { class: "modal-backdrop", onclick: (e: Event) => e.target === e.currentTarget && a.fbClose() }, inner);

  if (fb.result) {
    const r = fb.result;
    return backdrop(
      h(
        "section",
        { class: "panel brushed modal fb fb-done", role: "dialog", "aria-modal": "true", "aria-label": t("fb.title") },
        ...screws(),
        h("h2", { class: "modal-title" }, t("fb.thanks")),
        h("div", { class: "row" }, led("green"), h("span", {}, t("fb.created", { n: r.number }))),
        h("p", { class: "note" }, t("fb.createdNote")),
        h("div", { class: "row modal-foot" }, h("span", { class: "spacer" }), btn(t("fb.another"), "secondary", a.fbAnother), btn(t("fb.view"), "secondary", a.fbOpenResult), btn(t("fb.close"), "primary", a.fbClose)),
      ),
    );
  }

  const seg = (k: FeedbackKind, label: string) => h("button", { class: `seg ${f.kind === k ? "on" : ""}`, type: "button", "aria-pressed": f.kind === k ? "true" : "false", onclick: () => a.fbKind(k) }, label);
  const choice = (opts: readonly string[]) => [{ value: "", label: t("fb.none") }, ...opts.map((o) => ({ value: o, label: o }))];
  const textLabel = f.kind === "bug" ? t("fb.what") : f.kind === "feature" ? t("fb.wish") : t("fb.idea");
  const textHint = f.kind === "bug" ? t("fb.whatHint") : f.kind === "feature" ? t("fb.wishHint") : t("fb.ideaHint");

  const fields: Array<HTMLElement | null> = [
    labelled(f.kind === "idea" ? t("fb.aboutIdea") : t("fb.about"), true, select("about", f.about, aboutChoices(f.kind, ctx.views), a.fbAbout, false)),
    f.kind !== "idea" ? labelled(f.kind === "bug" ? t("fb.version") : t("fb.versionKnown"), f.kind === "bug", input("version", f.version, "e.g. 0.1.0", (v) => a.fbVersion(v), miss("version"))) : null,
    f.kind === "bug" ? labelled(t("fb.system"), false, h("div", { class: "fb-static" }, display(ctx.os ?? t("fb.systemUnknown"), "mint"))) : null,
    f.kind === "bug" ? labelled(t("fb.daw"), false, input("daw", f.daw, "e.g. Logic Pro 13, Cubase 14", (v) => a.fbInput("daw", v), false)) : null,
    f.kind === "bug" ? labelled(t("fb.format"), false, select("pluginFormat", f.pluginFormat, choice(FORMATS), (v) => a.fbChoose("pluginFormat", v), false)) : null,
    f.kind === "bug" ? labelled(t("fb.often"), false, select("frequency", f.frequency, choice(FREQUENCIES), (v) => a.fbChoose("frequency", v), false)) : null,
    f.kind === "feature" ? labelled(t("fb.importance"), false, select("importance", f.importance, choice(IMPORTANCE), (v) => a.fbChoose("importance", v), false)) : null,
  ];

  return backdrop(
    h(
      "section",
      {
        class: "panel brushed modal fb",
        role: "dialog",
        "aria-modal": "true",
        "aria-label": t("fb.title"),
        // a pasted screenshot (Cmd+V / Ctrl+V) goes to the screenshots
        onpaste: (e: Event) => {
          const files = Array.from((e as ClipboardEvent).clipboardData?.files ?? []).filter((x) => x.type.startsWith("image/"));
          if (files.length) {
            e.preventDefault();
            a.fbAddFiles(files);
          }
        },
      },
      ...screws(),
      h("h2", { class: "modal-title" }, t("fb.title")),
      h(
        "div",
        { class: "fb-body" },
        fb.restored ? h("p", { class: "warn" }, led("amber"), h("span", {}, t("fb.restored")), h("button", { class: "linkish", type: "button", onclick: () => a.fbDiscardDraft() }, t("fb.startOver"))) : null,
        sectionLine(t("fb.github")),
        connectBox(gh, a, "form"),
        sectionLine(t("fb.report")),
        h("div", { class: "row" }, h("div", { class: "segmented" }, seg("bug", t("fb.kindBug")), seg("feature", t("fb.kindFeature")), seg("idea", t("fb.kindIdea")))),
        h("div", { class: "fb-grid" }, ...fields),
        labelled(t("fb.titleField"), true, input("title", f.title, "", (v) => a.fbInput("title", v), miss("title")), true),
        labelled(textLabel, true, area("text", f.text, textHint, (v) => a.fbInput("text", v), miss("text"), f.kind === "bug" ? 6 : 5), true),
        f.kind === "feature" ? labelled(t("fb.why"), false, area("why", f.why, t("fb.whyHint"), (v) => a.fbInput("why", v), false, 3), true) : null,
        labelled(f.kind === "bug" ? t("fb.shots") : t("fb.shotsShort"), false, screenshots(f, a), true),
        h(
          "label",
          { class: "fb-check" },
          h("input", { type: "checkbox", checked: f.systemInfo, onchange: (e: Event) => a.fbSystemInfo((e.target as HTMLInputElement).checked) }),
          h("span", {}, t("fb.systemInfo")),
        ),
        f.systemInfo ? h("pre", { class: "fb-sysinfo" }, systemInfoText(ctx)) : null,
        // Stage 3 (relay) - built, hidden
        SHOW_RELAY_FIELDS
          ? h(
              "div",
              { class: "fb-grid", "data-stage": "3" },
              labelled(t("fb.contactName"), false, input("contactName", f.contactName, "", (v) => a.fbInput("contactName", v), false)),
              labelled(t("fb.contactEmail"), false, input("contactEmail", f.contactEmail, "", (v) => a.fbInput("contactEmail", v), false)),
              h("p", { class: "note wide" }, t("fb.privacy")),
            )
          : null,
        h("p", { class: "note" }, connected ? t("fb.whatIsSent", { login: gh.state === "connected" ? gh.login : "" }) : t("fb.whatIsSentAnon")),
      ),
      fb.missing.length ? h("p", { class: "warn fb-msg" }, led("red"), h("span", {}, t("fb.missing"))) : null,
      fb.error ? h("p", { class: "warn fb-msg" }, led(fb.error.kind === "offline" ? "amber" : "red"), h("span", {}, fb.error.message)) : null,
      h(
        "div",
        { class: "row modal-foot" },
        // the browser way only for connected testers (the private repo is a 404 for everybody else)
        connected ? h("button", { class: "linkish", type: "button", onclick: () => a.fbBrowser() }, t("fb.browser")) : null,
        h("span", { class: "spacer" }),
        btn(t("fb.cancel"), "secondary", a.fbClose),
        btn(fb.sending ? t("fb.sending") : t("fb.send"), "primary", a.fbSend, !connected || fb.sending),
      ),
    ),
  );
}
