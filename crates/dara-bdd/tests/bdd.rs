#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    middleware,
    routing::{get, post},
    Json, Router,
};
use cucumber::{given, then, when, World};
use dara_auth_jwt::{create_access_token, verify_access_token, JwtConfig, JwtSecret};
use dara_http_client::{validate_url, SsrfPolicy};
use dara_mcp_oauth::{
    compute_s256_challenge, generate_opaque_token, oauth_router, require_mcp_auth,
    InMemoryOAuthStore, McpAuthRejection, McpOAuthConfig, McpOAuthState, McpPrincipal, Scope,
    WriteGuard, WriteGuardConfig, WriteGuardError,
};
use dara_mcp_server::{
    mcp_router as mcp_server_router, BoxFuture as McpBoxFuture, McpRequestContext, McpServer,
    McpServerError, McpServerInfo, McpTool, ToolAnnotations, ToolDefinition, ToolName, ToolResult,
};
use dara_notify::{
    ChannelName, DeliveryOutcome, FanoutDispatcher, InMemoryNotifier, Notification, Severity,
};
use dara_rag::{chunk_markdown, ChunkConfig, DocPath, DocumentChunk};
use dara_rate_limit::{
    rate_limit_middleware, IpRateLimiter, ProxyTrust, RateLimitConfig, RateLimitState,
};
use dara_rules_dsl::{CodegenTarget, RuleSet, RuleValue};
use dara_sanitize::{escape_html, safe_json_ld};
use dara_seo_audit::{audit_ai_crawlers, parse_robots_txt, AiCrawlerStatus, RobotsRuleset};
use dara_service::{
    constant_time_eq_str, probes_router, ApiError, AuthRealm, BearerAuth, BearerSubject,
    ReadinessRegistry,
};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

#[derive(Debug, Default, World)]
struct DaraWorld {
    service_router: Option<Router>,
    bearer_router: Option<Router>,
    last_status: u16,
    last_json: Value,

    oauth_router: Option<Router>,
    client_id: String,
    redirect_uri: String,
    pkce_verifier: String,
    pkce_challenge: String,
    auth_code: String,
    access_token: String,
    refresh_token: String,
    stale_refresh_token: String,

    write_guard: Option<WriteGuard>,
    last_guard_err: Option<WriteGuardError>,
    guard_ids: Vec<u64>,

    markdown_doc: String,
    doc_path: Option<DocPath>,
    chunks_a: Vec<DocumentChunk>,
    chunks_b: Vec<DocumentChunk>,

    ruleset: Option<RuleSet>,
    verified_count: usize,
    eval_result: Option<RuleValue>,
    generated_js: String,

    mcp_srv_router: Option<Router>,
    rate_limit_router: Option<Router>,
    second_status: u16,
    dispatcher: Option<FanoutDispatcher>,
    recorded_notifiers: Vec<Arc<InMemoryNotifier>>,
    notify_outcomes: Vec<DeliveryOutcome>,

    jwt_config: Option<JwtConfig>,
    issued_jwt: String,
    sanitized_html: String,
    sanitized_json_ld: String,
    robots_rules: Option<RobotsRuleset>,
    ai_crawler_audit: Vec<AiCrawlerStatus>,
}

async fn send_req(app: &Router, req: Request<Body>) -> (u16, Value) {
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status().as_u16();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}));
    (status, body)
}

#[given(
    regex = r#"^a service router named "([^"]+)" with critical database health set to (true|false)$"#
)]
fn given_service_router(world: &mut DaraWorld, name: String, db_ok: bool) {
    let registry = ReadinessRegistry::new(name).with_critical_check("database", move || {
        Box::pin(async move { db_ok }) as Pin<Box<dyn Future<Output = bool> + Send>>
    });
    world.service_router = Some(probes_router(registry));
}

#[when(regex = r#"^I send a GET request to "([^"]+)"$"#)]
async fn when_get_probe(world: &mut DaraWorld, path: String) {
    let app = world.service_router.as_ref().unwrap();
    let req = Request::builder().uri(path).body(Body::empty()).unwrap();
    let (status, json_body) = send_req(app, req).await;
    world.last_status = status;
    world.last_json = json_body;
}

#[then(regex = r"^the HTTP response status is (\d+)$")]
fn then_http_status(world: &mut DaraWorld, expected: u16) {
    assert_eq!(world.last_status, expected);
}

#[then(regex = r#"^the JSON field "([^"]+)" equals "([^"]+)"$"#)]
fn then_json_str(world: &mut DaraWorld, field: String, expected: String) {
    assert_eq!(
        world.last_json.get(&field).and_then(Value::as_str),
        Some(expected.as_str())
    );
}

#[then(regex = r#"^the JSON field "([^"]+)" equals (\d+)$"#)]
fn then_json_num(world: &mut DaraWorld, field: String, expected: u64) {
    assert_eq!(
        world.last_json.get(&field).and_then(Value::as_u64),
        Some(expected)
    );
}

#[then(regex = r#"^the JSON field "([^"]+)" is (true|false)$"#)]
fn then_json_bool(world: &mut DaraWorld, field: String, expected: bool) {
    assert_eq!(
        world.last_json.get(&field).and_then(Value::as_bool),
        Some(expected)
    );
}

#[given(regex = r#"^a bearer-protected route requiring secret "([^"]+)" for subject "([^"]+)"$"#)]
fn given_bearer_route(world: &mut DaraWorld, secret: String, subject: String) {
    assert!(constant_time_eq_str(&secret, &secret));
    let auth = BearerAuth::named(subject, &secret)
        .unwrap()
        .with_realm(AuthRealm::try_new("acme-bdd").unwrap());
    let router = Router::new()
        .route(
            "/private",
            get(|sub: BearerSubject| async move {
                Ok::<_, ApiError>(Json(json!({ "subject": sub.0 })))
            }),
        )
        .layer(middleware::from_fn_with_state(auth, BearerAuth::middleware));
    world.bearer_router = Some(router);
}

#[when("I request the protected endpoint without credentials")]
async fn when_request_no_auth(world: &mut DaraWorld) {
    let app = world.bearer_router.as_ref().unwrap();
    let req = Request::builder()
        .uri("/private")
        .body(Body::empty())
        .unwrap();
    let (status, json_body) = send_req(app, req).await;
    world.last_status = status;
    world.last_json = json_body;
}

#[when(regex = r#"^I request the protected endpoint with bearer "([^"]+)"$"#)]
async fn when_request_with_auth(world: &mut DaraWorld, token: String) {
    let app = world.bearer_router.as_ref().unwrap();
    let req = Request::builder()
        .uri("/private")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let (status, json_body) = send_req(app, req).await;
    world.last_status = status;
    world.last_json = json_body;
}

#[given(regex = r#"^an MCP OAuth server at "([^"]+)" with passphrase "([^"]+)"$"#)]
fn given_mcp_oauth(world: &mut DaraWorld, issuer: String, passphrase: String) {
    let resource = format!("{issuer}/mcp");
    let config = McpOAuthConfig::try_new(
        &issuer,
        &resource,
        "Acme BDD MCP",
        vec![Scope::try_new("mcp:read").unwrap()],
    )
    .unwrap()
    .with_consent_secret(passphrase)
    .unwrap();

    let state =
        Arc::new(McpOAuthState::try_new(config, Arc::new(InMemoryOAuthStore::new())).unwrap());
    let protected = Router::new()
        .route(
            "/mcp",
            post(|principal: McpPrincipal| async move {
                Ok::<_, McpAuthRejection>(Json(json!({ "subject": principal.subject })))
            }),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_mcp_auth,
        ))
        .with_state(state.clone());

    world.oauth_router = Some(Router::new().merge(oauth_router(state)).merge(protected));
}

#[when(regex = r#"^an MCP client registers redirect URI "([^"]+)"$"#)]
async fn when_dcr_register(world: &mut DaraWorld, redirect_uri: String) {
    let app = world.oauth_router.as_ref().unwrap();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/register")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "client_name": "Acme BDD Client",
                "redirect_uris": [redirect_uri],
            })
            .to_string(),
        ))
        .unwrap();
    let (status, body) = send_req(app, req).await;
    world.last_status = status;
    world.redirect_uri = redirect_uri;
    world.client_id = body["client_id"].as_str().unwrap_or_default().to_string();
}

#[then("registration succeeds and returns a client ID")]
fn then_dcr_ok(world: &mut DaraWorld) {
    assert_eq!(world.last_status, 201);
    assert!(!world.client_id.is_empty());
}

#[when("the client authorizes with PKCE S256 and operator approves consent")]
async fn when_authorize_and_consent(world: &mut DaraWorld) {
    let app = world.oauth_router.as_ref().unwrap();
    let verifier = generate_opaque_token();
    let challenge = compute_s256_challenge(&verifier);

    let auth_req = Request::builder()
        .uri(format!(
            "/authorize?response_type=code&client_id={}&redirect_uri={}&code_challenge={}&code_challenge_method=S256&scope=mcp:read&state=bddstate",
            world.client_id, world.redirect_uri, challenge
        ))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(auth_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    let set_cookie = resp
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let loc = resp
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let nonce = loc
        .split('?')
        .nth(1)
        .unwrap()
        .split('&')
        .find_map(|kv| kv.strip_prefix("request="))
        .unwrap()
        .to_string();

    let consent_req = Request::builder()
        .method(Method::POST)
        .uri("/consent")
        .header(header::ORIGIN, "https://auth.example.test")
        .header(header::COOKIE, set_cookie)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!(
            "request={nonce}&secret=synthetic-passphrase&decision=approve"
        )))
        .unwrap();
    let consent_resp = app.clone().oneshot(consent_req).await.unwrap();
    assert_eq!(consent_resp.status(), StatusCode::SEE_OTHER);
    let callback_loc = consent_resp
        .headers()
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap();
    let code_param = callback_loc
        .split('?')
        .nth(1)
        .unwrap()
        .split('&')
        .find_map(|kv| kv.strip_prefix("code="))
        .unwrap()
        .to_string();

    world.pkce_verifier = verifier;
    world.pkce_challenge = challenge;
    world.auth_code = code_param;
}

#[then("an authorization code is issued")]
fn then_code_issued(world: &mut DaraWorld) {
    assert!(!world.auth_code.is_empty());
}

#[when("the client exchanges the authorization code with the PKCE verifier")]
async fn when_exchange_code(world: &mut DaraWorld) {
    let app = world.oauth_router.as_ref().unwrap();
    let form = format!(
        "grant_type=authorization_code&code={}&redirect_uri={}&client_id={}&code_verifier={}",
        world.auth_code, world.redirect_uri, world.client_id, world.pkce_verifier
    );
    let req = Request::builder()
        .method(Method::POST)
        .uri("/token")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form))
        .unwrap();
    let (status, body) = send_req(app, req).await;
    world.last_status = status;
    world.access_token = body["access_token"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    world.refresh_token = body["refresh_token"]
        .as_str()
        .unwrap_or_default()
        .to_string();
}

#[then("access and refresh tokens are returned")]
fn then_tokens_returned(world: &mut DaraWorld) {
    assert_eq!(world.last_status, 200);
    assert!(!world.access_token.is_empty());
    assert!(!world.refresh_token.is_empty());
}

#[when("the client calls the protected MCP route with the access token")]
async fn when_call_mcp(world: &mut DaraWorld) {
    let app = world.oauth_router.as_ref().unwrap();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", world.access_token),
        )
        .body(Body::empty())
        .unwrap();
    let (status, body) = send_req(app, req).await;
    world.last_status = status;
    world.last_json = body;
}

#[then(regex = r#"^the MCP call succeeds for subject "([^"]+)"$"#)]
fn then_mcp_ok(world: &mut DaraWorld, expected_sub: String) {
    assert_eq!(world.last_status, 200);
    assert_eq!(world.last_json["subject"], expected_sub);
}

#[when("the client rotates the refresh token")]
async fn when_rotate_refresh(world: &mut DaraWorld) {
    let app = world.oauth_router.as_ref().unwrap();
    world.stale_refresh_token = world.refresh_token.clone();
    let form = format!(
        "grant_type=refresh_token&refresh_token={}&client_id={}",
        world.refresh_token, world.client_id
    );
    let req = Request::builder()
        .method(Method::POST)
        .uri("/token")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form))
        .unwrap();
    let (status, body) = send_req(app, req).await;
    assert_eq!(status, 200);
    world.access_token = body["access_token"].as_str().unwrap().to_string();
    world.refresh_token = body["refresh_token"].as_str().unwrap().to_string();
}

#[then("a new refresh token is issued and replaying the old refresh token fails with 400")]
async fn then_replay_rejected(world: &mut DaraWorld) {
    assert_ne!(world.refresh_token, world.stale_refresh_token);
    let app = world.oauth_router.as_ref().unwrap();
    let form = format!(
        "grant_type=refresh_token&refresh_token={}&client_id={}",
        world.stale_refresh_token, world.client_id
    );
    let req = Request::builder()
        .method(Method::POST)
        .uri("/token")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form))
        .unwrap();
    let (status, _) = send_req(app, req).await;
    assert_eq!(status, 400);
}

#[when("the client revokes the active token")]
async fn when_revoke(world: &mut DaraWorld) {
    let app = world.oauth_router.as_ref().unwrap();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/revoke")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!("token={}", world.refresh_token)))
        .unwrap();
    let (status, _) = send_req(app, req).await;
    assert_eq!(status, 200);
}

#[then(regex = r"^calling the protected MCP route fails with (\d+)$")]
async fn then_mcp_fails(world: &mut DaraWorld, expected: u16) {
    let app = world.oauth_router.as_ref().unwrap();
    let req = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", world.access_token),
        )
        .body(Body::empty())
        .unwrap();
    let (status, _) = send_req(app, req).await;
    assert_eq!(status, expected);
}

#[given(regex = r"^a WriteGuard allowing at most (\d+) operations per (\d+) seconds$")]
fn given_write_guard(world: &mut DaraWorld, max_ops: usize, secs: u64) {
    world.write_guard = Some(WriteGuard::new(WriteGuardConfig {
        max_operations: max_ops,
        window: Duration::from_secs(secs),
        max_chars: 1000,
    }));
}

#[when(regex = r#"^a mutating payload "([^"]+)" is checked without confirmation$"#)]
fn when_unconfirmed_write(world: &mut DaraWorld, payload: String) {
    let guard = world.write_guard.as_mut().unwrap();
    world.last_guard_err = guard
        .check_and_record(&payload, false, Instant::now())
        .err();
}

#[then("WriteGuard rejects with ConfirmationRequired")]
fn then_confirm_required(world: &mut DaraWorld) {
    assert_eq!(
        world.last_guard_err,
        Some(WriteGuardError::ConfirmationRequired)
    );
}

#[when(regex = r"^(\d+) confirmed mutating payloads execute within the window$")]
fn when_confirmed_writes(world: &mut DaraWorld, count: usize) {
    let guard = world.write_guard.as_mut().unwrap();
    let now = Instant::now();
    for idx in 0..count {
        let id = guard
            .check_and_record(&format!("op-{idx}"), true, now)
            .unwrap();
        world.guard_ids.push(id);
    }
    world.last_guard_err = guard.check_and_record("overflow", true, now).err();
}

#[then("both operations receive strictly increasing IDs and a 3rd operation is rejected with RateLimited")]
fn then_guard_rate_limited(world: &mut DaraWorld) {
    assert_eq!(world.guard_ids.len(), 2);
    assert!(world.guard_ids[1] > world.guard_ids[0]);
    assert!(matches!(
        world.last_guard_err,
        Some(WriteGuardError::RateLimited { .. })
    ));
}

#[given(regex = r#"^a Markdown document at "([^"]+)" with two headed sections$"#)]
fn given_markdown(world: &mut DaraWorld, path: String) {
    world.doc_path = Some(DocPath::from(path));
    world.markdown_doc = "# Acme Architecture\n\nOverview paragraph for operators.\n\n## Security Controls\n\nAll tokens expire within fifteen minutes.\n".to_string();
}

#[when(regex = r"^I chunk the document twice with max_chars (\d+) and overlap (\d+)$")]
fn when_chunk_twice(world: &mut DaraWorld, max_chars: usize, overlap: usize) {
    let cfg = ChunkConfig::new(max_chars, overlap);
    let path = world.doc_path.as_ref().unwrap();
    world.chunks_a = chunk_markdown(path, &world.markdown_doc, &cfg);
    world.chunks_b = chunk_markdown(path, &world.markdown_doc, &cfg);
}

#[then("both runs yield identical chunk count, headings, content hashes, and point IDs")]
fn then_chunks_deterministic(world: &mut DaraWorld) {
    assert!(!world.chunks_a.is_empty());
    assert_eq!(world.chunks_a, world.chunks_b);
}

#[given("the embedded pricing ruleset definition")]
fn given_pricing_ruleset(world: &mut DaraWorld) {
    let json = include_str!("../../dara-rules-dsl/examples/pricing-rules.json");
    world.ruleset = Some(RuleSet::from_json_str(json).unwrap());
}

#[when(regex = r"^I verify all golden examples and evaluate (\d+) seats on an annual plan$")]
fn when_verify_and_eval(world: &mut DaraWorld, seats: i64) {
    let rs = world.ruleset.as_ref().unwrap();
    world.verified_count = rs.verify_examples().unwrap();
    let inputs = BTreeMap::from([
        ("seats".to_string(), RuleValue::Integer(seats)),
        ("annual_plan".to_string(), RuleValue::Boolean(true)),
    ]);
    world.eval_result = Some(rs.evaluate("effective_discount_bps", &inputs).unwrap());
}

#[then(regex = r"^all (\d+) examples pass and effective discount is (\d+) bps$")]
fn then_pricing_ok(world: &mut DaraWorld, count: usize, bps: i64) {
    assert_eq!(world.verified_count, count);
    assert_eq!(world.eval_result, Some(RuleValue::Integer(bps)));
}

#[when("I generate JavaScript ESM code from the ruleset")]
fn when_gen_js(world: &mut DaraWorld) {
    let rs = world.ruleset.as_ref().unwrap();
    world.generated_js = rs.generate(&CodegenTarget::JsEsm).unwrap();
}

#[then(regex = r#"^the emitted module exports "([^"]+)"$"#)]
fn then_js_exports(world: &mut DaraWorld, symbol: String) {
    assert!(world
        .generated_js
        .contains(&format!("export function {symbol}(")));
}

struct BddEchoTool {
    def: ToolDefinition,
}

impl McpTool for BddEchoTool {
    fn definition(&self) -> &ToolDefinition {
        &self.def
    }

    fn call<'a>(
        &'a self,
        _ctx: &'a McpRequestContext,
        arguments: Value,
    ) -> McpBoxFuture<'a, Result<ToolResult, McpServerError>> {
        Box::pin(async move { Ok(ToolResult::json(arguments)) })
    }
}

#[given(regex = r#"^an MCP server named "([^"]+)" with tool "([^"]+)"$"#)]
fn given_mcp_server(world: &mut DaraWorld, server_name: String, tool_name: String) {
    let info = McpServerInfo::try_new(&server_name, "Acme BDD MCP", "0.1.0").unwrap();
    let tool = Arc::new(BddEchoTool {
        def: ToolDefinition {
            name: ToolName::try_new(&tool_name).unwrap(),
            title: None,
            description: "Echo arguments".to_string(),
            input_schema: json!({ "type": "object" }),
            output_schema: None,
            annotations: Some(ToolAnnotations::read_only()),
        },
    });
    let server = Arc::new(McpServer::builder(info).tool(tool).build().unwrap());
    world.mcp_srv_router = Some(mcp_server_router(server));
}

#[when(
    regex = r#"^a client posts JSON-RPC initialize and invokes "([^"]+)" with message "([^"]+)"$"#
)]
async fn when_mcp_call(world: &mut DaraWorld, tool_name: String, message: String) {
    let app = world.mcp_srv_router.as_ref().unwrap();
    let init = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .body(Body::from(
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }).to_string(),
        ))
        .unwrap();
    let (init_status, _) = send_req(app, init).await;
    assert_eq!(init_status, 200);

    let call = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .body(Body::from(
            json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": tool_name, "arguments": { "message": message } }
            })
            .to_string(),
        ))
        .unwrap();
    let (status, body) = send_req(app, call).await;
    world.last_status = status;
    world.last_json = body;
}

#[then(regex = r#"^the MCP HTTP response status is (\d+) and tool result contains "([^"]+)"$"#)]
fn then_mcp_tool_ok(world: &mut DaraWorld, expected_status: u16, expected_msg: String) {
    assert_eq!(world.last_status, expected_status);
    assert_eq!(
        world.last_json["result"]["structuredContent"]["message"],
        expected_msg
    );
}

#[given(regex = r"^a rate-limited endpoint allowing (\d+) request per (\d+) seconds$")]
fn given_rate_limit(world: &mut DaraWorld, max_req: u32, secs: u64) {
    let cfg = RateLimitConfig::try_new(max_req, Duration::from_secs(secs)).unwrap();
    let state = RateLimitState::new(
        Arc::new(IpRateLimiter::new(cfg)),
        ProxyTrust::ForwardedHeadersOnly,
    );
    world.rate_limit_router = Some(
        Router::new()
            .route("/limited", get(|| async { Json(json!({ "ok": true })) }))
            .layer(middleware::from_fn_with_state(state, rate_limit_middleware)),
    );
}

#[when("the same client IP sends 2 requests in a row")]
async fn when_two_requests(world: &mut DaraWorld) {
    let app = world.rate_limit_router.as_ref().unwrap();
    let r1 = Request::builder()
        .uri("/limited")
        .header("x-real-ip", "198.51.100.25")
        .body(Body::empty())
        .unwrap();
    let (s1, _) = send_req(app, r1).await;
    world.last_status = s1;

    let r2 = Request::builder()
        .uri("/limited")
        .header("x-real-ip", "198.51.100.25")
        .body(Body::empty())
        .unwrap();
    let (s2, _) = send_req(app, r2).await;
    world.second_status = s2;
}

#[then("the first request succeeds with 200 and the second is rejected with 429")]
fn then_rate_limited(world: &mut DaraWorld) {
    assert_eq!(world.last_status, 200);
    assert_eq!(world.second_status, 429);
}

#[given("a FanoutDispatcher with 2 in-memory channels")]
fn given_fanout(world: &mut DaraWorld) {
    let n1 = Arc::new(InMemoryNotifier::new(
        ChannelName::try_new("chan-1").unwrap(),
    ));
    let n2 = Arc::new(InMemoryNotifier::new(
        ChannelName::try_new("chan-2").unwrap(),
    ));
    world.recorded_notifiers = vec![n1.clone(), n2.clone()];
    world.dispatcher = Some(FanoutDispatcher::new(vec![n1, n2]));
}

#[when(regex = r#"^a warning notification "([^"]+)" is dispatched across all channels$"#)]
async fn when_dispatch_notify(world: &mut DaraWorld, subject: String) {
    let dispatcher = world.dispatcher.as_ref().unwrap();
    let msg = Notification::new(subject, "Alice event triggered").with_severity(Severity::Warning);
    world.notify_outcomes = dispatcher.dispatch_all(&msg).await;
}

#[then("both channels succeed and record 1 notification")]
fn then_notify_recorded(world: &mut DaraWorld) {
    assert_eq!(world.notify_outcomes.len(), 2);
    assert!(world.notify_outcomes.iter().all(|o| o.result.is_ok()));
    assert!(world
        .recorded_notifiers
        .iter()
        .all(|n| n.recorded().len() == 1));
}

#[given(regex = r#"^a JWT configuration with issuer "([^"]+)" and audience "([^"]+)"$"#)]
fn given_jwt_config(world: &mut DaraWorld, issuer: String, audience: String) {
    let secret = JwtSecret::try_new("synthetic-bdd-jwt-signing-secret-32-bytes!").unwrap();
    world.jwt_config = Some(JwtConfig::try_new(secret, issuer, audience).unwrap());
}

#[when(regex = r#"^I issue an access token for subject "([^"]+)" with role "([^"]+)"$"#)]
fn when_issue_jwt(world: &mut DaraWorld, subject: String, role: String) {
    let cfg = world.jwt_config.as_ref().unwrap();
    world.issued_jwt = create_access_token(cfg, &subject, None, Some(role)).unwrap();
}

#[then(regex = r#"^verifying the issued token returns subject "([^"]+)" with role "([^"]+)"$"#)]
fn then_verify_jwt(world: &mut DaraWorld, expected_sub: String, expected_role: String) {
    let cfg = world.jwt_config.as_ref().unwrap();
    let claims = verify_access_token(cfg, &world.issued_jwt).unwrap();
    assert_eq!(claims.sub, expected_sub);
    assert!(claims.has_role(&expected_role));
}

#[then("verifying a tampered token is rejected")]
fn then_tampered_jwt_rejected(world: &mut DaraWorld) {
    let cfg = world.jwt_config.as_ref().unwrap();
    let mut tampered = world.issued_jwt.clone();
    tampered.push('x');
    assert!(verify_access_token(cfg, &tampered).is_err());
}

#[when("I sanitize an untrusted script breakout payload for HTML and JSON-LD")]
fn when_sanitize_payload(world: &mut DaraWorld) {
    let raw = r#"</script><script>alert("xss")</script> & ok"#;
    world.sanitized_html = escape_html(raw);
    world.sanitized_json_ld = safe_json_ld(&json!({ "text": raw })).unwrap();
}

#[then("neither sanitized output contains a raw closing script tag")]
fn then_sanitized_safe(world: &mut DaraWorld) {
    assert!(!world.sanitized_html.contains("</script>"));
    assert!(!world.sanitized_json_ld.contains("</script>"));
}

#[then(regex = r#"^SSRF policy blocks "([^"]+)" while allowing "([^"]+)"$"#)]
fn then_ssrf_policy(world: &mut DaraWorld, blocked: String, allowed: String) {
    let _ = world;
    let policy = SsrfPolicy::default();
    assert!(validate_url(&blocked, &policy).is_err());
    assert!(validate_url(&allowed, &policy).is_ok());
}

#[given(regex = r#"^a robots\.txt blocking "([^"]+)" and allowing "([^"]+)"$"#)]
fn given_robots_txt(world: &mut DaraWorld, blocked_bot: String, allowed_bot: String) {
    let raw =
        format!("User-agent: {blocked_bot}\nDisallow: /\n\nUser-agent: {allowed_bot}\nAllow: /\n");
    world.robots_rules = Some(parse_robots_txt(&raw));
}

#[when(regex = r#"^I audit AI crawlers on path "([^"]+)"$"#)]
fn when_audit_crawlers(world: &mut DaraWorld, path: String) {
    let rules = world.robots_rules.as_ref().unwrap();
    world.ai_crawler_audit = audit_ai_crawlers(rules, &path);
}

#[then(regex = r#"^crawler "([^"]+)" is disallowed and crawler "([^"]+)" is allowed$"#)]
fn then_crawler_audit(world: &mut DaraWorld, blocked_bot: String, allowed_bot: String) {
    let blocked = world
        .ai_crawler_audit
        .iter()
        .find(|s| s.user_agent == blocked_bot)
        .unwrap();
    let allowed = world
        .ai_crawler_audit
        .iter()
        .find(|s| s.user_agent == allowed_bot)
        .unwrap();
    assert!(!blocked.allowed);
    assert!(allowed.allowed);
}

#[tokio::main]
async fn main() {
    DaraWorld::cucumber()
        .fail_on_skipped()
        .run_and_exit(concat!(env!("CARGO_MANIFEST_DIR"), "/features"))
        .await;
}
