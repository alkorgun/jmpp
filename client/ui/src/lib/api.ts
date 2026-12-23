// Requests to jmpp-web. The session is in a cookie that scripts cannot see.

import { newId, type Data, type Failure, type FileInfo, type Stanza } from "./protocol";

export class ApiError extends Error implements Failure {
  constructor(
    readonly code: number,
    readonly reason: string,
    readonly text: string,
  ) {
    super(text);
  }

  /** Whether the same request may succeed later. */
  get transient(): boolean {
    return this.code === 0 || this.code === 429 || (this.code >= 500 && this.code !== 501);
  }
}

export interface Config {
  domain: string;
  api: string;
  registration: boolean;
  limits: { stanza: number; file: number };
}

async function request<T>(
  method: string,
  path: string,
  body?: BodyInit,
  type?: string,
): Promise<T> {
  let response: Response;
  try {
    response = await fetch(`/api${path}`, {
      method,
      body,
      headers: type ? { "Content-Type": type } : undefined,
    });
  } catch {
    throw new ApiError(0, "offline", "no connection");
  }
  if (response.status === 204) return undefined as T;
  const answer = await response.json().catch(() => null);
  if (response.ok && answer) return answer as T;
  const data = answer?.data as Failure | undefined;
  throw new ApiError(response.status, data?.reason ?? "http", data?.text ?? response.statusText);
}

const post = <T>(path: string, body: unknown) =>
  request<T>("POST", path, JSON.stringify(body), "application/json");

export const getConfig = () => request<Config>("GET", "/config");

export const enter = (how: "login" | "register", user: string, password: string) =>
  post<{ address: string }>(`/${how}`, { user, password, resource: device() });

export const logout = () => post<void>("/logout", {});

export const send = (stanza: Stanza) => post<Stanza>("/stanzas", stanza);

/** Asks for something, or changes it, and returns the outcome. */
export async function iq<T>(kind: "get" | "set", struct: string, target?: string, data: Data = {}) {
  const answer = await send({
    id: newId(),
    type: "iq",
    struct,
    target,
    data: { ...data, type: kind },
  });
  return answer.data.this as T;
}

export async function upload(
  purpose: "file" | "avatar",
  file: Blob,
  name: string,
): Promise<FileInfo> {
  const query = new URLSearchParams({ type: purpose, name });
  return request("POST", `/upload?${query}`, file, file.type || "application/octet-stream");
}

function device(): string {
  const agent = navigator.userAgent;
  const find = (names: [RegExp, string][]) => names.find(([pattern]) => pattern.test(agent))?.[1];
  const browser = find([
    [/Firefox/, "Firefox"],
    [/Edg\//, "Edge"],
    [/OPR\//, "Opera"],
    [/Chrome/, "Chrome"],
    [/Safari/, "Safari"],
  ]);
  const system = find([
    [/Android/, "Android"],
    [/iPhone|iPad/, "iOS"],
    [/Windows/, "Windows"],
    [/Mac OS/, "macOS"],
    [/Linux/, "Linux"],
  ]);
  return [browser ?? "Web", system].filter(Boolean).join(", ");
}
