import type { HttpRequest } from "@yaakapp-internal/models";
import { patchModelDebounced } from "@yaakapp-internal/models";
import { javascriptLanguage } from "@codemirror/lang-javascript";
import type { EditorProps } from "./core/Editor/Editor";
import { Editor } from "./core/Editor/LazyEditor";
import { scriptCompletions } from "./scriptCompletions";

interface Props extends Pick<EditorProps, "forceUpdateKey" | "heightMode"> {
  request: HttpRequest;
  field: "preRequestScript" | "postResponseScript";
  placeholder: string;
}

/**
 * The JavaScript the send runs. `pm` is provided by the engine, so its API is
 * completed from a hand-written catalogue rather than from types.
 */
export function ScriptEditor({ request, field, placeholder, ...editorProps }: Props) {
  return (
    <Editor
      language="javascript"
      stateKey={`${field}.${request.id}`}
      defaultValue={request[field]}
      placeholder={placeholder}
      onChange={(value) => patchModelDebounced(request, { [field]: value })}
      autocompleteVariables
      extraExtensions={javascriptLanguage.data.of({ autocomplete: scriptCompletions(field) })}
      {...editorProps}
    />
  );
}
