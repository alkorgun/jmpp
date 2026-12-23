<script lang="ts">
  import * as api from "../lib/api";
  import { chat } from "../lib/chat.svelte";
  import { bytes, t } from "../lib/i18n.svelte";
  import { authorOf, text, type FileInfo } from "../lib/protocol";
  import type { Item } from "../lib/timeline";
  import Icon from "./Icon.svelte";

  export interface Intent {
    kind: "reply" | "edit";
    item: Item;
  }

  interface Props {
    address: string;
    intent: Intent | null;
    ondone: () => void;
    /** The arrow up in an empty field edits the last message. */
    onrecall: () => void;
  }
  let { address, intent, ondone, onrecall }: Props = $props();

  // The component is created anew for every conversation, so the address does not change.
  // svelte-ignore state_referenced_locally
  const key = `draft ${address}`;
  let draft = $state(sessionStorage.getItem(key) ?? "");
  let uploading = $state(0);
  let field: HTMLTextAreaElement;
  let picker: HTMLInputElement;

  $effect(() => {
    if (intent?.kind === "edit") draft = text(intent.item, "this");
    field.focus();
  });

  function save() {
    if (intent?.kind !== "edit") sessionStorage.setItem(key, draft);
  }

  function cancel() {
    if (intent?.kind === "edit") draft = "";
    ondone();
  }

  function submit() {
    const body = draft.trim();
    if (!body) return;
    if (intent?.kind === "edit") {
      if (body !== text(intent.item, "this")) void chat.edit(intent.item, body);
    } else {
      void chat.post(address, body, [], intent?.item.id);
    }
    draft = "";
    sessionStorage.removeItem(key);
    chat.stoppedTyping();
    ondone();
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      submit();
    } else if (event.key === "Escape" && intent) {
      cancel();
    } else if (event.key === "ArrowUp" && !draft) {
      event.preventDefault();
      onrecall();
    }
  }

  export async function attach(list: FileList | null | undefined) {
    const limit = chat.config?.limits.file ?? Infinity;
    const files = [...(list ?? [])].filter((file) => {
      if (file.size <= limit) return file.size > 0;
      chat.say(t("tooBig", { name: file.name, limit: bytes(limit) }));
      return false;
    });
    if (files.length === 0) return;
    uploading++;
    try {
      const sent: FileInfo[] = [];
      for (const file of files.slice(0, 10)) {
        sent.push({ ...(await api.upload("file", file, file.name)), ...(await dimensions(file)) });
      }
      const caption = intent?.kind === "edit" ? "" : draft.trim();
      if (caption) {
        draft = "";
        sessionStorage.removeItem(key);
      }
      void chat.post(address, caption, sent, intent?.kind === "reply" ? intent.item.id : undefined);
      if (intent?.kind === "reply") ondone();
    } catch (error) {
      chat.complain(error);
    } finally {
      uploading--;
    }
  }

  async function dimensions(file: File): Promise<{ width?: number; height?: number }> {
    if (!file.type.startsWith("image/")) return {};
    try {
      const { width, height } = await createImageBitmap(file);
      return { width, height };
    } catch {
      return {};
    }
  }

  function onpaste(event: ClipboardEvent) {
    if (event.clipboardData?.files.length) {
      event.preventDefault();
      void attach(event.clipboardData.files);
    }
  }
</script>

<form
  onsubmit={(event) => {
    event.preventDefault();
    submit();
  }}
>
  {#if intent}
    <div class="intent">
      <Icon name={intent.kind === "edit" ? "pencil" : "reply"} size={18} />
      <strong>
        {intent.kind === "edit"
          ? t("writeEdit")
          : text(intent.item, "nick") || chat.name(authorOf(intent.item))}
      </strong>
      <span class="ellipsis muted">{chat.preview({ ...intent.item, source: "" })}</span>
      <button type="button" class="icon" aria-label={t("cancel")} onclick={cancel}>
        <Icon name="close" size={18} />
      </button>
    </div>
  {/if}
  {#if uploading > 0}<div class="intent" role="status">{t("uploading")}</div>{/if}
  <div class="line">
    <button
      type="button"
      class="icon"
      aria-label={t("attach")}
      title={t("attach")}
      onclick={() => picker.click()}
    >
      <Icon name="clip" />
    </button>
    <input
      bind:this={picker}
      type="file"
      multiple
      hidden
      onchange={() => {
        void attach(picker.files).then(() => (picker.value = ""));
      }}
    />
    <textarea
      bind:this={field}
      bind:value={draft}
      rows="1"
      placeholder={t("write")}
      aria-label={t("write")}
      {onkeydown}
      {onpaste}
      oninput={() => {
        save();
        if (draft.trim()) chat.typed(address);
      }}></textarea>
    <button class="icon send" aria-label={t("send")} title={t("send")} disabled={!draft.trim()}>
      <Icon name="send" />
    </button>
  </div>
</form>

<style>
  form {
    padding: 0 1rem 1rem;
  }
  .line {
    display: flex;
    align-items: end;
    gap: 0.25rem;
    padding: 0.3rem;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--panel);
  }
  .line:focus-within {
    border-color: var(--muted);
  }
  textarea {
    field-sizing: content;
    min-height: 2.25rem;
    max-height: 40dvh;
    padding: 0.4rem;
    border: 0;
    background: none;
    outline: none;
    resize: none;
  }
  .send:not(:disabled) {
    background: var(--lamp);
    color: var(--lamp-ink);
  }
  .send:hover:not(:disabled) {
    background: color-mix(in oklab, var(--lamp), white 18%);
    color: var(--lamp-ink);
  }
  .intent {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    min-width: 0;
    padding: 0.2rem 0.5rem;
    font-size: 0.9rem;
  }
  .intent strong {
    flex: none;
  }
  .intent .icon {
    margin-left: auto;
  }
</style>
