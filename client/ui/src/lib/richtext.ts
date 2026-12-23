// Turns a message into tokens. Components render them as elements, so no HTML is ever built from
// what people write.

export type Token =
  | { kind: "text" | "code" | "block" | "bold" | "italic" | "strike"; text: string }
  | { kind: "link"; text: string; href: string };

const PATTERN = new RegExp(
  [
    /```(?:[\w-]*\n)?([\s\S]+?)```/.source, // 1: block of code
    /`([^`\n]+)`/.source, // 2: code
    /(https?:\/\/[^\s<>"'`]+)/.source, // 3: link
    /(?<![\w*])\*\*?(\S(?:[^*\n]*[^\s*])?)\*\*?(?![\w*])/.source, // 4: bold
    /(?<![\w_])_(\S(?:[^_\n]*[^\s_])?)_(?![\w_])/.source, // 5: italic
    /(?<![\w~])~~?(\S(?:[^~\n]*[^\s~])?)~~?(?![\w~])/.source, // 6: strike
  ].join("|"),
  "g",
);

export function tokenize(source: string): Token[] {
  const tokens: Token[] = [];
  let end = 0;
  const plain = (until: number) => {
    if (until > end) tokens.push({ kind: "text", text: source.slice(end, until) });
  };
  for (const match of source.matchAll(PATTERN)) {
    let length = match[0].length;
    let token: Token;
    if (match[1] !== undefined) token = { kind: "block", text: match[1].replace(/\n$/, "") };
    else if (match[2] !== undefined) token = { kind: "code", text: match[2] };
    else if (match[3] !== undefined) {
      const href = trimLink(match[3]);
      length = href.length;
      token = { kind: "link", text: href, href };
    } else if (match[4] !== undefined) token = { kind: "bold", text: match[4] };
    else if (match[5] !== undefined) token = { kind: "italic", text: match[5] };
    else token = { kind: "strike", text: match[6] ?? "" };
    plain(match.index);
    tokens.push(token);
    end = match.index + length;
  }
  plain(source.length);
  return tokens;
}

/** Punctuation after a link belongs to the sentence, and so does an unmatched parenthesis. */
function trimLink(link: string): string {
  for (;;) {
    const last = link.at(-1) ?? "";
    const unmatched = last === ")" && link.split("(").length < link.split(")").length;
    if (!unmatched && !/[.,:;!?*_~]/.test(last)) return link;
    link = link.slice(0, -1);
  }
}
