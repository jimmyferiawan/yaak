use rquickjs::{Context, Runtime};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use yaak_models::models::{HttpResponseTestResult, ScriptLog};
use yaak_templates::error::{Error, Result};

/// Everything a request script can read, and the subset it can change.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScriptContext {
    /// Active environment variables.
    #[serde(rename = "env")]
    pub env: BTreeMap<String, String>,
    /// Variables the script set with `pm.environment.set`, to apply afterwards.
    /// `None` means the script unset it.
    pub env_changed: BTreeMap<String, Option<String>>,
    pub method: String,
    pub url: String,
    pub headers: Vec<Vec<String>>,
    pub body: Option<String>,
    /// Response fields. Zero status means there is no response yet (pre-request).
    pub status: i32,
    pub status_text: String,
    pub response_headers: Vec<Vec<String>>,
    pub response_body: Option<String>,
    pub tests: Vec<HttpResponseTestResult>,
}

#[derive(Debug)]
pub struct ScriptRun {
    pub context: ScriptContext,
    /// Console output, in the order the script wrote it.
    pub logs: Vec<ScriptLog>,
}

// pm.environment.get/set, pm.request (pre), pm.response (post), pm.test/expect.
// Values go in and out as JSON, so nothing but strings crosses the boundary.
const PRELUDE: &str = r#"
const __out = { envChanged: {}, headers: __ctx.headers.slice(), headersTouched: false, url: null, method: null, body: null, tests: [], logs: [] };
const __ctxx = __ctx;
const __find = (arr, name) => {
  const row = arr.find(([n]) => n.toLowerCase() === String(name).toLowerCase());
  return row ? row[1] : undefined;
};
const __set = (arr, name, value) => {
  const row = arr.find(([n]) => n.toLowerCase() === String(name).toLowerCase());
  if (row) row[1] = String(value); else arr.push([String(name), String(value)]);
};
const __mkjson = (text) => () => {
  if (text == null) return null;
  try { return JSON.parse(text); } catch (e) { return null; }
};
const __fmt = (a) => a.map((x) => {
  if (typeof x === 'string') return x;
  if (typeof x === 'undefined') return 'undefined';
  try { const s = JSON.stringify(x); return s === undefined ? String(x) : s; } catch (e) { return String(x); }
}).join(' ');
const pm = {
  environment: {
    get: (k) => __out.envChanged.hasOwnProperty(k) ? (__out.envChanged[k] ?? undefined) : __ctxx.env[k],
    set: (k, v) => { __out.envChanged[k] = String(v); },
    unset: (k) => { __out.envChanged[k] = null; },
    has: (k) => pm.environment.get(k) !== undefined,
  },
  variables: {
    get: (k) => pm.environment.get(k),
    set: (k, v) => pm.environment.set(k, v),
  },
  request: {
    get url() { return __ctxx.url; },
    set url(v) { __out.url = String(v); },
    get method() { return __ctxx.method; },
    set method(v) { __out.method = String(v); },
    get headers() { return { get: (n) => __find(__out.headers, n), add: (n, v) => { __set(__out.headers, n, v); __out.headersTouched = true; } }; },
    get body() { return __ctxx.body; },
    set body(v) { __out.body = v == null ? null : String(v); },
  },
  response: {
    get code() { return __ctxx.status; },
    get status() { return __ctxx.status_text; },
    get headers() { return { get: (n) => __find(__ctxx.responseHeaders, n), has: (n) => __find(__ctxx.responseHeaders, n) !== undefined, all: () => __ctxx.responseHeaders.map(([n, v]) => ({ key: n, value: v })) }; },
    text: () => __ctxx.responseBody ?? '',
    json: __mkjson(__ctxx.responseBody),
  },
  test: (name, fn) => {
    try { fn(); __out.tests.push({ name: String(name), passed: true, error: null }); }
    catch (e) { __out.tests.push({ name: String(name), passed: false, error: String((e && e.message) || e) }); }
  },
  expect: (value) => {
    const fail = (m) => { throw new Error(m); };
    const ok = (cond, m) => { if (!cond) fail(m); return api; };
    const api = {
      to: null, be: null, an: null, have: null,
      equal: (e) => ok(value == e, `expected ${JSON.stringify(value)} to equal ${JSON.stringify(e)}`),
      eql: (e) => ok(JSON.stringify(value) === JSON.stringify(e), `expected deep equal`),
      include: (e) => ok(value != null && value.includes(e), `expected ${JSON.stringify(value)} to include ${JSON.stringify(e)}`),
      above: (n) => ok(value > n, `expected ${value} to be above ${n}`),
      least: (n) => ok(value >= n, `expected ${value} to be at least ${n}`),
      below: (n) => ok(value < n, `expected ${value} to be below ${n}`),
      most: (n) => ok(value <= n, `expected ${value} to be at most ${n}`),
      a: (t) => ok(typeof value === t, `expected type ${t}`),
    };
    api.to = api.be = api.an = api.have = api;
    return api;
  },
};
const console = {
  log: (...a) => __out.logs.push({ level: 'log', message: __fmt(a) }),
  info: (...a) => __out.logs.push({ level: 'info', message: __fmt(a) }),
  warn: (...a) => __out.logs.push({ level: 'warn', message: __fmt(a) }),
  error: (...a) => __out.logs.push({ level: 'error', message: __fmt(a) }),
};
"#;

#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Outcome {
    env_changed: BTreeMap<String, Option<String>>,
    headers: Option<Vec<Vec<String>>>,
    headers_touched: bool,
    url: Option<String>,
    method: Option<String>,
    body: Option<String>,
    tests: Vec<HttpResponseTestResult>,
    logs: Vec<ScriptLog>,
}

impl Default for Outcome {
    fn default() -> Self {
        Self {
            env_changed: BTreeMap::new(),
            headers: None,
            headers_touched: false,
            url: None,
            method: None,
            body: None,
            tests: Vec::new(),
            logs: Vec::new(),
        }
    }
}

pub struct ScriptEngine;

impl ScriptEngine {
    pub fn run(context: ScriptContext, script: &str) -> Result<ScriptRun> {
        let rt = Runtime::new().map_err(|e| Error::RenderError(e.to_string()))?;
        // A runaway script shouldn't be able to eat the app's memory.
        rt.set_memory_limit(64 * 1024 * 1024);
        rt.set_max_stack_size(512 * 1024);
        let ctx = Context::full(&rt).map_err(|e| Error::RenderError(e.to_string()))?;
        let json = serde_json::to_string(&context).map_err(|e| Error::RenderError(e.to_string()))?;

        ctx.with(|ctx| {
            let setup = format!("const __ctx = {json}; {PRELUDE}");
            ctx.eval::<(), _>(setup.as_str())
                .map_err(|e| Error::RenderError(format_script_error(&ctx, e)))?;
            // A failing script must not abort the request: its error is the
            // result, and the caller decides what to do with it.
            let script_error = ctx
                .eval::<(), _>(script)
                .err()
                .map(|e| format_script_error(&ctx, e));
            let out_json: String = ctx
                .eval("JSON.stringify(__out)")
                .map_err(|e| Error::RenderError(format_script_error(&ctx, e)))?;
            let outcome: Outcome =
                serde_json::from_str(&out_json).map_err(|e| Error::RenderError(e.to_string()))?;
            if let Some(err) = script_error {
                return Err(Error::RenderError(err));
            }
            Ok(ScriptRun {
                context: ScriptContext {
                    env: context.env,
                    env_changed: outcome.env_changed,
                    method: outcome.method.unwrap_or(context.method),
                    url: outcome.url.unwrap_or(context.url),
                    headers: if outcome.headers_touched {
                        outcome.headers.unwrap_or(context.headers)
                    } else {
                        context.headers
                    },
                    body: outcome.body.or(context.body),
                    status: context.status,
                    status_text: context.status_text,
                    response_headers: context.response_headers,
                    response_body: context.response_body,
                    tests: outcome.tests,
                },
                logs: outcome.logs,
            })
        })
    }
}

fn format_script_error(ctx: &rquickjs::Ctx<'_>, err: rquickjs::Error) -> String {
    if let rquickjs::Error::Exception = err
        && let Some(ex) = ctx.catch().into_exception()
        && let Some(msg) = ex.message()
    {
        return msg;
    }
    err.to_string()
}

/// The environment chain, flattened into what a script sees, plus the full
/// values so a `set` can land in the nearest environment that defines the name.
pub fn env_for_scripts(chain: &[yaak_models::models::Environment]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for env in chain {
        for v in env.variables.iter().filter(|v| v.enabled && !v.name.is_empty()) {
            out.insert(v.name.clone(), v.value.clone());
        }
    }
    out
}

/// Write the variables a script set or unset back into the environment that owns
/// them, creating them in the nearest environment when they are new.
///
/// Returns the environments that changed, so the caller can persist them.
pub fn apply_env_changes(
    chain: &[yaak_models::models::Environment],
    changes: &BTreeMap<String, Option<String>>,
) -> Vec<yaak_models::models::Environment> {
    if changes.is_empty() || chain.is_empty() {
        return Vec::new();
    }

    let mut updated: Vec<yaak_models::models::Environment> = Vec::new();
    for (name, value) in changes {
        // A script sees the chain flattened, so the nearest environment that
        // defines the name is the one a `set` should land in.
        let owner = chain
            .iter()
            .find(|env| env.variables.iter().any(|v| v.name == *name))
            .or_else(|| chain.first());

        let Some(owner) = owner else { continue };
        let mut next = updated
            .iter()
            .find(|e| e.id == owner.id)
            .cloned()
            .unwrap_or_else(|| owner.clone());

        match value {
            Some(v) => {
                if let Some(existing) = next.variables.iter_mut().find(|x| x.name == *name) {
                    existing.value = v.clone();
                    existing.enabled = true;
                } else {
                    let mut variable = yaak_models::models::EnvironmentVariable {
                        name: name.clone(),
                        value: v.clone(),
                        ..Default::default()
                    };
                    variable.enabled = true;
                    next.variables.push(variable);
                }
            }
            None => next.variables.retain(|x| x.name != *name),
        }

        match updated.iter_mut().find(|e| e.id == next.id) {
            Some(slot) => *slot = next,
            None => updated.push(next),
        }
    }

    updated
}

/// Run a request's pre-script against the outgoing request. A broken script is
/// reported, not fatal: the request still goes out with what it had.
pub fn run_pre_request(
    script: &str,
    request: &yaak_http::types::SendableHttpRequest,
    env: BTreeMap<String, String>,
) -> (ScriptContext, Vec<ScriptLog>, Option<String>) {
    let context = ScriptContext {
        env,
        method: request.method.clone(),
        url: request.url.clone(),
        headers: request.headers.iter().map(|(n, v)| vec![n.clone(), v.clone()]).collect(),
        body: body_as_text(request.body.as_ref()),
        ..Default::default()
    };
    match ScriptEngine::run(context.clone(), script) {
        Ok(run) => (run.context, tag_logs(run.logs, "pre"), None),
        Err(e) => (context, Vec::new(), Some(e.to_string())),
    }
}

fn tag_logs(logs: Vec<ScriptLog>, script: &str) -> Vec<ScriptLog> {
    logs.into_iter().map(|l| ScriptLog { script: script.to_string(), ..l }).collect()
}

/// Write the outgoing URL, method, headers and body a pre-script changed back
/// onto the request about to be sent.
pub fn apply_pre_request(request: &mut yaak_http::types::SendableHttpRequest, ctx: &ScriptContext) {
    request.url = ctx.url.clone();
    request.method = ctx.method.clone();
    request.headers =
        ctx.headers.iter().filter(|h| h.len() == 2).map(|h| (h[0].clone(), h[1].clone())).collect();
    if let Some(text) = &ctx.body {
        request.body = Some(yaak_http::types::SendableBody::Bytes(text.clone().into()));
    }
}

/// Run a request's post-script against the response, returning `pm.test` results.
pub fn run_post_response(
    script: &str,
    status: i32,
    status_text: String,
    headers: Vec<Vec<String>>,
    body: Option<String>,
    env: BTreeMap<String, String>,
) -> (Vec<HttpResponseTestResult>, Vec<ScriptLog>, BTreeMap<String, Option<String>>, Option<String>) {
    let context =
        ScriptContext { env, status, status_text, response_headers: headers, response_body: body, ..Default::default() };
    match ScriptEngine::run(context, script) {
        Ok(run) => (run.context.tests, tag_logs(run.logs, "post"), run.context.env_changed, None),
        Err(e) => (Vec::new(), Vec::new(), BTreeMap::new(), Some(e.to_string())),
    }
}

fn body_as_text(body: Option<&yaak_http::types::SendableBody>) -> Option<String> {
    match body {
        Some(yaak_http::types::SendableBody::Bytes(bytes)) => {
            Some(String::from_utf8_lossy(bytes).to_string())
        }
        Some(yaak_http::types::SendableBody::Stream { .. }) | None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> ScriptContext {
        ScriptContext {
            env: BTreeMap::from([("token".to_string(), "abc".to_string())]),
            ..Default::default()
        }
    }

    #[test]
    fn pre_request_can_set_variables_and_headers() {
        let run = ScriptEngine::run(
            context(),
            "pm.environment.set('x', 1); pm.request.headers.add('X-Test', pm.environment.get('token')); console.log('hi');",
        )
        .unwrap();
        assert_eq!(run.context.env_changed.get("x"), Some(&Some("1".to_string())));
        assert_eq!(
            run.context.headers,
            vec![vec!["X-Test".to_string(), "abc".to_string()]]
        );
        assert_eq!(run.logs.len(), 1);
        assert_eq!(run.logs[0].message, "hi");
    }

    #[test]
    fn environment_get_sees_a_value_the_same_script_set() {
        let run = ScriptEngine::run(
            context(),
            "pm.environment.set('tok', 'nyaa'); if (pm.environment.get('tok') !== 'nyaa') throw new Error('get did not see set');",
        )
        .unwrap();
        assert_eq!(run.context.env_changed.get("tok"), Some(&Some("nyaa".to_string())));
    }

    #[test]
    fn environment_unset_is_recorded_as_removal() {
        let run = ScriptEngine::run(context(), "pm.environment.unset('token');").unwrap();
        assert_eq!(run.context.env_changed.get("token"), Some(&None));
    }

    #[test]
    fn env_changes_land_in_the_environment_that_owns_the_name() {
        use yaak_models::models::{Environment, EnvironmentVariable};

        let var = |name: &str, value: &str| EnvironmentVariable {
            name: name.to_string(),
            value: value.to_string(),
            enabled: true,
            ..Default::default()
        };
        let sub = Environment {
            id: "ev_sub".to_string(),
            variables: vec![var("token", "old")],
            ..Default::default()
        };
        let base = Environment {
            id: "ev_base".to_string(),
            variables: vec![var("global", "g")],
            ..Default::default()
        };
        let chain = vec![sub, base];

        let changes = BTreeMap::from([
            ("token".to_string(), Some("new".to_string())),
            ("fresh".to_string(), Some("f".to_string())),
            ("global".to_string(), None),
        ]);
        let updated = apply_env_changes(&chain, &changes);

        let sub = updated.iter().find(|e| e.id == "ev_sub").expect("sub updated");
        assert_eq!(sub.variables.iter().find(|v| v.name == "token").unwrap().value, "new");
        // A name the sub does not define goes to the nearest environment (the sub)
        assert_eq!(sub.variables.iter().find(|v| v.name == "fresh").unwrap().value, "f");

        let base = updated.iter().find(|e| e.id == "ev_base").expect("base updated");
        assert!(!base.variables.iter().any(|v| v.name == "global"), "unset should remove it");
    }

    #[test]
    fn post_response_tests_report_pass_and_fail() {
        let run = ScriptEngine::run(
            ScriptContext { status: 201, response_body: Some(r#"{"id":7}"#.to_string()), ..context() },
            "pm.test('created', () => pm.expect(pm.response.code).to.equal(200)); pm.test('has id', () => pm.expect(pm.response.json().id).to.equal(7));",
        )
        .unwrap();
        assert_eq!(run.context.tests.len(), 2);
        assert!(!run.context.tests[0].passed);
        assert!(run.context.tests[1].passed);
    }

    #[test]
    fn post_response_body_is_visible_to_the_script() {
        let run = ScriptEngine::run(
            ScriptContext { status: 200, response_body: Some(r#"{"id":7}"#.to_string()), ..context() },
            "pm.test('id', () => pm.expect(pm.response.json().id).to.equal(7));",
        )
        .unwrap();
        assert!(run.context.tests[0].passed, "{:?}", run.context.tests);
    }

    #[test]
    fn console_methods_record_their_level() {
        let run = ScriptEngine::run(
            context(),
            "console.log('a', 1, {b: 2}); console.info('i'); console.warn('w'); console.error('e');",
        )
        .unwrap();
        let got: Vec<(&str, &str)> =
            run.logs.iter().map(|l| (l.level.as_str(), l.message.as_str())).collect();
        assert_eq!(
            got,
            vec![
                ("log", r#"a 1 {"b":2}"#),
                ("info", "i"),
                ("warn", "w"),
                ("error", "e"),
            ]
        );
    }

    #[test]
    fn scripts_tag_their_logs_with_their_origin() {
        let request = yaak_http::types::SendableHttpRequest {
            method: "GET".to_string(),
            url: "https://example.com".to_string(),
            ..Default::default()
        };
        let (_, pre_logs, _) =
            run_pre_request("console.log('p');", &request, BTreeMap::new());
        assert_eq!(pre_logs[0].script, "pre");

        let (_, post_logs, _, _) =
            run_post_response("console.log('q');", 200, "OK".to_string(), vec![], None, BTreeMap::new());
        assert_eq!(post_logs[0].script, "post");
    }

    #[test]
    fn script_errors_come_back_as_messages() {
        let err = ScriptEngine::run(context(), "nope();").unwrap_err();
        assert!(err.to_string().contains("nope"), "{err}");
    }
}
