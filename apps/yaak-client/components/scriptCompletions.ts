import type { Completion, CompletionContext, CompletionResult } from "@codemirror/autocomplete";

type ScriptField = "preRequestScript" | "postResponseScript";

interface ApiMember {
  /** Dotted path, e.g. "pm.environment.get" */
  name: string;
  type: "namespace" | "method" | "property";
  info: string;
}

const COMMON: ApiMember[] = [
  { name: "pm.environment", type: "namespace", info: "Active environment variables" },
  { name: "pm.environment.get", type: "method", info: "Read a variable" },
  { name: "pm.environment.set", type: "method", info: "Write a variable for this send" },
  { name: "pm.environment.unset", type: "method", info: "Remove a variable for this send" },
  { name: "pm.environment.has", type: "method", info: "Whether a variable exists" },
  {
    name: "pm.variables",
    type: "namespace",
    info: "Variables, read and written like the environment",
  },
  { name: "pm.variables.get", type: "method", info: "Read a variable" },
  { name: "pm.variables.set", type: "method", info: "Write a variable for this send" },
  { name: "pm.request", type: "namespace", info: "The outgoing request" },
  { name: "pm.request.url", type: "property", info: "Request URL (read/write)" },
  { name: "pm.request.method", type: "property", info: "Request method (read/write)" },
  { name: "pm.request.body", type: "property", info: "Request body text (read/write)" },
  { name: "pm.request.headers", type: "namespace", info: "Outgoing request headers" },
  { name: "pm.request.headers.get", type: "method", info: "Read a header value" },
  { name: "pm.request.headers.add", type: "method", info: "Set a header on the outgoing request" },
  { name: "console", type: "namespace", info: "Output appears in the response's Tests tab" },
  { name: "console.log", type: "method", info: "Log values; view them in the Tests tab" },
  { name: "console.info", type: "method", info: "Log values at info level" },
  { name: "console.warn", type: "method", info: "Log values at warn level" },
  { name: "console.error", type: "method", info: "Log values at error level" },
];

const POST_ONLY: ApiMember[] = [
  { name: "pm.response", type: "namespace", info: "The response that just arrived" },
  { name: "pm.response.code", type: "property", info: "Numeric status, e.g. 200" },
  { name: "pm.response.status", type: "property", info: "Status text, e.g. OK" },
  { name: "pm.response.text", type: "method", info: "Body as text" },
  { name: "pm.response.json", type: "method", info: "Body parsed as JSON" },
  { name: "pm.response.headers", type: "namespace", info: "Response headers" },
  { name: "pm.response.headers.get", type: "method", info: "Read a header value" },
  { name: "pm.response.headers.has", type: "method", info: "Whether a header exists" },
  { name: "pm.response.headers.all", type: "method", info: "All headers as {key, value} pairs" },
  { name: "pm.test", type: "method", info: "Record a named assertion" },
  { name: "pm.expect", type: "method", info: "Assertion builder used inside pm.test()" },
  { name: "pm.expect.to.equal", type: "method", info: "Loose equality" },
  { name: "pm.expect.to.eql", type: "method", info: "Deep equality" },
  { name: "pm.expect.to.include", type: "method", info: "Contains a value" },
  { name: "pm.expect.to.above", type: "method", info: "Greater than" },
  { name: "pm.expect.to.least", type: "method", info: "Greater than or equal" },
  { name: "pm.expect.to.below", type: "method", info: "Less than" },
  { name: "pm.expect.to.most", type: "method", info: "Less than or equal" },
  { name: "pm.expect.to.a", type: "method", info: "typeof check, e.g. .a('string')" },
];

/** Snippets fill in the shape of a call; `$0` marks where the caret lands */
const SNIPPETS: { name: string; label: string; template: string; postOnly?: boolean }[] = [
  {
    name: "pm.test",
    label: "pm.test(…)",
    template: "pm.test('name', () => {\n  $0\n})",
    postOnly: true,
  },
  {
    name: "pm.environment.set",
    label: "pm.environment.set(…)",
    template: "pm.environment.set('key', $0)",
  },
  {
    name: "pm.environment.get",
    label: "pm.environment.get(…)",
    template: "pm.environment.get('key')$0",
  },
  {
    name: "pm.request.headers.add",
    label: "pm.request.headers.add(…)",
    template: "pm.request.headers.add('name', 'value')$0",
  },
  { name: "console.log", label: "console.log(…)", template: "console.log($0)" },
];

const lastSegment = (name: string) => name.slice(name.lastIndexOf(".") + 1);
const parentOf = (name: string) => name.slice(0, name.lastIndexOf("."));

function membersFor(field: ScriptField): ApiMember[] {
  return field === "postResponseScript" ? [...COMMON, ...POST_ONLY] : COMMON;
}

function snippetsFor(field: ScriptField) {
  return SNIPPETS.filter((s) => !s.postOnly || field === "postResponseScript");
}

/** `pm.environment.` immediately before the cursor, or "" when not in a chain */
function chainBefore(before: string): string {
  const match = /(?:^|[^\w$.])((?:pm|console)(?:\.[\w$]*)*\.)$/.exec(before);
  return match === null ? "" : (match[1] ?? "");
}

/** The longest part of `chain` that is a namespace we can list children of */
function containerFor(chain: string, members: ApiMember[]): string | null {
  const containers = new Set<string>(["pm", "console"]);
  for (const m of members) if (m.type === "namespace") containers.add(m.name);

  let current = chain;
  while (current !== "") {
    if (containers.has(current)) return current;
    const dot = current.lastIndexOf(".");
    if (dot < 0) return null;
    current = current.slice(0, dot);
  }
  return null;
}

/**
 * `pm.*` and `console.*` completions for request scripts. Fires only inside a
 * chain being typed, so ordinary JavaScript is never interrupted.
 */
export function scriptCompletions(field: ScriptField) {
  const members = membersFor(field);
  const snippets = snippetsFor(field);

  return function complete(context: CompletionContext): CompletionResult | null {
    const word = context.matchBefore(/[\w$]*/);
    if (word === null) return null;

    const before = context.state.sliceDoc(Math.max(0, word.from - 120), word.from);
    const prefix = chainBefore(before);
    const chain = prefix + word.text;

    // At a bare word with no chain, only an explicit request gets the roots
    if (prefix === "" && word.text === "") {
      if (!context.explicit) return null;
      return {
        from: word.from,
        options: [
          {
            label: "pm",
            detail: "namespace",
            info: "Postman-compatible scripting API",
            type: "namespace",
          },
          { label: "console", detail: "namespace", info: "Console output", type: "namespace" },
        ],
      };
    }

    if (prefix === "" && !/^(pm|console)(\.|$)/.test(word.text)) return null;

    const container = containerFor(chain, members);
    if (container === null) return null;

    const options: Completion[] = [];

    // Snippets replace the whole chain, so only offer one the chain names exactly
    for (const s of snippets) {
      if (s.name !== chain) continue;
      options.push({
        label: s.label,
        detail: "snippet",
        info: s.template.replace(/\n\s*/g, " ").replace("$0", ""),
        type: "text",
        apply: (view, _completion, _from, to) => {
          const start = to - chain.length;
          const caret = s.template.indexOf("$0");
          const insert = s.template.replace("$0", "");
          view.dispatch({
            changes: { from: start, to, insert },
            selection: { anchor: start + (caret < 0 ? insert.length : caret) },
          });
        },
      });
    }

    for (const m of members) {
      if (parentOf(m.name) !== container) continue;
      const label = lastSegment(m.name);
      options.push({
        label,
        detail: m.type,
        info: m.info,
        type: m.type === "method" ? "function" : m.type === "namespace" ? "namespace" : "property",
        apply: (view, _completion, from, to) => {
          const insert = m.type === "method" ? `${label}()` : label;
          view.dispatch({
            changes: { from, to, insert },
            selection: { anchor: from + insert.length - (m.type === "method" ? 1 : 0) },
          });
        },
      });
    }

    if (options.length === 0) return null;
    return { from: word.from, options, validFor: /^[\w$]*$/ };
  };
}
