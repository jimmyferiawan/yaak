import { CompletionContext } from "@codemirror/autocomplete";
import { EditorState, type TransactionSpec } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { describe, expect, test } from "vite-plus/test";
import { scriptCompletions } from "./scriptCompletions";

type Field = "preRequestScript" | "postResponseScript";

/** Options offered at the `|` in `input` */
function optionsAt(input: string, field: Field = "preRequestScript") {
  const cursor = input.indexOf("|");
  const doc = input.replace("|", "");
  const source = scriptCompletions(field);
  const result = source(new CompletionContext(EditorState.create({ doc }), cursor, false));
  return result?.options.map((o) => o.label) ?? [];
}

/** Accept the suggestion labelled `label` at the `|` */
function complete(input: string, label: string, field: Field = "preRequestScript") {
  const cursor = input.indexOf("|");
  const doc = input.replace("|", "");
  let state = EditorState.create({ doc, selection: { anchor: cursor } });
  const result = scriptCompletions(field)(new CompletionContext(state, cursor, false));
  const option = result?.options.find((o) => o.label === label);
  expect(option, `no suggestion labelled ${label}`).toBeDefined();
  const view = {
    get state() {
      return state;
    },
    dispatch(spec: TransactionSpec) {
      state = state.update(spec).state;
    },
  } as unknown as EditorView;
  if (typeof option?.apply !== "function") throw new Error("Missing apply");
  option.apply(view, option, result!.from, cursor);
  return state;
}

describe("script completions", () => {
  test("offers namespaces while typing pm", () => {
    expect(optionsAt("pm|")).toContain("environment");
  });

  test("offers environment members after the dot", () => {
    expect(optionsAt("pm.environment.|").sort()).toEqual(["get", "has", "set", "unset"]);
  });

  test("appends parentheses and puts the caret inside", () => {
    const state = complete("pm.environment.get|", "get");
    expect(state.doc.toString()).toBe("pm.environment.get()");
    expect(state.selection.main.head).toBe("pm.environment.get(".length);
  });

  test("replaces only the typed word, not the whole chain", () => {
    expect(complete("pm.env|", "environment").doc.toString()).toBe("pm.environment");
  });

  test("hides response members in a pre-request script", () => {
    expect(optionsAt("pm.|")).not.toContain("response");
  });

  test("shows response members in a post-response script", () => {
    expect(optionsAt("pm.|", "postResponseScript")).toContain("response");
  });

  test("stays quiet for ordinary JavaScript", () => {
    for (const input of ["con|", "foo|", "myVar|"]) {
      expect(optionsAt(input), input).toEqual([]);
    }
  });

  test("offers the pm.test snippet only after a response", () => {
    expect(optionsAt("pm.test|")).not.toContain("pm.test(…)");
    expect(optionsAt("pm.test|", "postResponseScript")).toContain("pm.test(…)");
  });

  test("expands a snippet and lands the caret on the empty line", () => {
    const state = complete("pm.test|", "pm.test(…)", "postResponseScript");
    expect(state.doc.toString()).toBe("pm.test('name', () => {\n  \n})");
    expect(state.selection.main.head).toBe("pm.test('name', () => {\n  ".length);
  });
});
