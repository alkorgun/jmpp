import { expect, it } from "vitest";
import { tokenize } from "./richtext";

const brief = (source: string) => tokenize(source).map((token) => `${token.kind}:${token.text}`);

it("keeps plain text whole", () => {
  expect(brief("2 * 3 * 4 = snake_case_name")).toEqual(["text:2 * 3 * 4 = snake_case_name"]);
  expect(brief("<b>hi</b> & bye")).toEqual(["text:<b>hi</b> & bye"]);
  expect(brief("")).toEqual([]);
});

it("finds links without the punctuation around them", () => {
  expect(brief("see https://a.test/x, ok")).toEqual([
    "text:see ",
    "link:https://a.test/x",
    "text:, ok",
  ]);
  expect(brief("(https://a.test/x_(y))")).toEqual([
    "text:(",
    "link:https://a.test/x_(y)",
    "text:)",
  ]);
  expect(brief("javascript:alert(1)")).toEqual(["text:javascript:alert(1)"]);
});

it("understands a little formatting", () => {
  expect(brief("*bold* _it_ ~no~ `a*b*c`")).toEqual([
    "bold:bold",
    "text: ",
    "italic:it",
    "text: ",
    "strike:no",
    "text: ",
    "code:a*b*c",
  ]);
  expect(brief("**bold** too")).toEqual(["bold:bold", "text: too"]);
  expect(brief("```go\nx := 1\n```")).toEqual(["block:x := 1"]);
});
