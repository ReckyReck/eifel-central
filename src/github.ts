// Feedback from inside Central (0.5.0): calls to the app's Rust side (src-tauri/src/github.rs). The window never
// sees a token: connecting, renewing and sending all happen in Rust, the token stays in the system keychain.

export interface GhStatus {
  connected: boolean;
  login: string | null;
}

export interface DeviceStart {
  userCode: string;
  verificationUri: string;
  expiresIn: number;
  interval: number;
}

export type PollResult =
  | { state: "pending"; interval: number }
  | { state: "connected"; login: string }
  | { state: "expired" }
  | { state: "denied" }
  | { state: "failed"; message: string };

export type FeedbackKind = "bug" | "feature" | "idea";

/** What goes to Rust's FeedbackEntry (same field names). */
export interface FeedbackEntry {
  kind: FeedbackKind;
  about: string;
  aboutLabel: string | null;
  title: string;
  version: string;
  daw: string;
  pluginFormat: string;
  text: string;
  why: string;
  frequency: string;
  importance: string;
  systemInfo: string | null;
  attachments: Array<{ name: string; data: string }>;
  contactName: string | null;
  contactEmail: string | null;
}

export type SendOutcome =
  | { kind: "ok"; number: number; url: string }
  | { kind: "offline" | "auth" | "noAccess" | "invalid" | "failed"; message: string };

const invoke = <T>(cmd: string, args?: Record<string, unknown>): Promise<T> => {
  const i = window.__TAURI__?.core.invoke;
  if (!i) return Promise.reject({ kind: "failed", message: "This works only in the app." });
  return i<T>(cmd, args);
};

export const inApp = (): boolean => !!window.__TAURI__;

export async function ghStatus(): Promise<GhStatus> {
  try {
    return await invoke<GhStatus>("gh_status");
  } catch {
    return { connected: false, login: null };
  }
}

export async function ghConnectStart(): Promise<DeviceStart | { error: string }> {
  try {
    return await invoke<DeviceStart>("gh_connect_start");
  } catch (e) {
    return { error: typeof e === "string" ? e : "Connecting does not work right now." };
  }
}

export async function ghConnectPoll(): Promise<PollResult> {
  try {
    return await invoke<PollResult>("gh_connect_poll");
  } catch (e) {
    return { state: "failed", message: typeof e === "string" ? e : "Connecting does not work right now." };
  }
}

export async function ghConnectCancel(): Promise<void> {
  try {
    await invoke("gh_connect_cancel");
  } catch {
    /* ignore */
  }
}

export async function ghDisconnect(): Promise<void> {
  try {
    await invoke("gh_disconnect");
  } catch {
    /* ignore */
  }
}

export async function sendFeedback(entry: FeedbackEntry): Promise<SendOutcome> {
  try {
    const r = await invoke<{ number: number; url: string }>("feedback_send", { entry });
    return { kind: "ok", number: r.number, url: r.url };
  } catch (e) {
    const err = e as { kind?: string; message?: string };
    const kinds = ["offline", "auth", "noAccess", "invalid", "failed"] as const;
    const kind = kinds.find((k) => k === err?.kind) ?? "failed";
    return { kind, message: err?.message ?? (typeof e === "string" ? e : "Sending did not work.") };
  }
}

export async function loadDraft(): Promise<string | null> {
  try {
    return (await invoke<string | null>("feedback_draft_load")) ?? null;
  } catch {
    return null;
  }
}

export async function saveDraft(json: string): Promise<boolean> {
  try {
    await invoke("feedback_draft_save", { draft: json });
    return true;
  } catch {
    return false;
  }
}

export async function clearDraft(): Promise<void> {
  try {
    await invoke("feedback_draft_clear");
  } catch {
    /* ignore */
  }
}

/** Copies text; the clipboard API first, the old way if the webview refuses it. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.append(ta);
    ta.select();
    let ok = false;
    try {
      ok = document.execCommand("copy");
    } catch {
      ok = false;
    }
    ta.remove();
    return ok;
  }
}
