import type { HttpResponseTestResult, ScriptLog } from "@yaakapp-internal/models";
import classNames from "classnames";
import { Icon, VStack } from "@yaakapp-internal/ui";

interface Props {
  results: HttpResponseTestResult[];
  logs: ScriptLog[];
}

/** Results of `pm.test()` calls and `console.*` output from the request's scripts. */
export function ScriptTests({ results, logs }: Props) {
  if (results.length === 0 && logs.length === 0) {
    return (
      <p className="p-3 text-text-subtle text-sm">
        No tests or console output. Add a script with <code>pm.test()</code> or{" "}
        <code>console.log()</code> to see results here.
      </p>
    );
  }

  return (
    <VStack className="p-3 gap-2 overflow-y-auto h-full" alignItems="stretch">
      {results.map((r) => (
        <div className="flex items-start gap-2 text-sm" key={`${r.name}::${r.error ?? ""}`}>
          <Icon
            className={r.passed ? "text-success mt-0.5" : "text-danger mt-0.5"}
            icon={r.passed ? "check" : "x"}
            size="sm"
          />
          <div className="grid gap-0.5 min-w-0">
            <span className="text-text break-words">{r.name}</span>
            {r.error != null && r.error !== "" && (
              <span className="text-danger text-xs break-words">{r.error}</span>
            )}
          </div>
        </div>
      ))}

      {logs.length > 0 && (
        <>
          <h3 className="text-xs font-medium text-text-subtle mt-2">Console</h3>
          {logs.map((l, i) => (
            <div className="flex items-start gap-2 text-sm" key={`${i}::${l.script}::${l.message}`}>
              <span className="text-text-subtlest text-xs mt-0.5 uppercase">{l.script}</span>
              <span
                className={classNames("font-mono text-xs break-words whitespace-pre-wrap", {
                  "text-danger": l.level === "error",
                  "text-warning": l.level === "warn",
                  "text-text": l.level !== "error" && l.level !== "warn",
                })}
              >
                {l.message}
              </span>
            </div>
          ))}
        </>
      )}
    </VStack>
  );
}
