// seed/seed-api.mjs — 播种 API 客户端：信封解包（{code:"ok",data}）、登录、分页列表、裸体上传、错误显式化。
// 端点事实源=plugins/**/​*Endpoints.java 源码核读（2026-12-18 播种批），禁猜纪律已执行。
export class SeedApiError extends Error {
  constructor(status, code, message, path) {
    super(`HTTP ${status} ${code || ""} ${message || ""} @ ${path}`);
    this.status = status; this.code = code; this.body = message;
  }
}

export class SeedApi {
  constructor(base, user, pass) {
    this.base = String(base).replace(/\/+$/, "");
    this.user = user; this.pass = pass;
    this.token = null;
  }

  async login() {
    const r = await this.raw("POST", "/api/auth/login", { json: { username: this.user, password: this.pass, device: "seed-testdata" } });
    if (r.status !== 200) throw new SeedApiError(r.status, r.parsed && r.parsed.code, r.parsed && r.parsed.message, "/api/auth/login");
    this.token = r.data && r.data.access;
    if (!this.token) throw new SeedApiError(200, "NO_TOKEN", "登录响应缺 access 字段", "/api/auth/login");
    return this.token;
  }

  async raw(method, path, opts = {}) {
    const url = new URL(this.base + path);
    if (opts.query) for (const [k, v] of Object.entries(opts.query)) if (v != null) url.searchParams.set(k, String(v));
    const headers = {};
    if (this.token) headers["Authorization"] = "Bearer " + this.token;
    let body;
    if (opts.rawBody != null) { body = opts.rawBody; headers["Content-Type"] = opts.contentType || "application/octet-stream"; }
    else if (opts.json != null) { body = JSON.stringify(opts.json); headers["Content-Type"] = "application/json"; }
    const res = await fetch(url, { method, headers, body });
    const text = await res.text();
    let parsed = null;
    try { parsed = JSON.parse(text); } catch (e) { /* 非 JSON 体（204 等） */ }
    let data = parsed;
    // 信封解包：{code:"ok",data:...} → data；错误信封保留 parsed 供报错
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed) && parsed.code === "ok" && "data" in parsed) data = parsed.data;
    return { status: res.status, data, parsed, text };
  }

  async req(method, path, opts = {}, okStatus = null) {
    const r = await this.raw(method, path, opts);
    const ok = okStatus != null ? okStatus.includes(r.status) : (r.status >= 200 && r.status < 300);
    if (!ok) {
      const code = r.parsed && (r.parsed.code || (r.parsed.data && r.parsed.data.code));
      const msg = r.parsed && (r.parsed.message || (r.parsed.data && r.parsed.data.message));
      throw new SeedApiError(r.status, code, msg || r.text.slice(0, 200), method + " " + path);
    }
    return r.data;
  }

  get(path, query) { return this.req("GET", path, { query }); }
  post(path, json) { return this.req("POST", path, { json: json || {} }); }
  put(path, json) { return this.req("PUT", path, { json: json || {} }); }
  del(path, query) { return this.req("DELETE", path, { query }); }
  postRaw(path, query, bytes, contentType) { return this.req("POST", path, { query, rawBody: bytes, contentType }); }

  /** 分页拉全列表：pageParam="offset"（offset 系）或 "page"（media 系）；itemsOf 取行数组。 */
  async listAll(path, { pageParam = "offset", limit = 500, maxPages = 60, itemsOf = null } = {}) {
    const out = [];
    for (let p = 1; p <= maxPages; p++) {
      const query = pageParam === "page" ? { page: p, size: limit } : { limit, offset: (p - 1) * limit };
      const data = await this.get(path, query);
      let items = data;
      if (itemsOf) items = itemsOf(data);
      else if (Array.isArray(data)) items = data;
      else if (data && Array.isArray(data.items)) items = data.items;
      else if (data && Array.isArray(data.data)) items = data.data;
      if (!Array.isArray(items)) items = [];
      out.push(...items);
      const total = data && typeof data.total === "number" ? data.total : null;
      if (items.length < limit || (total != null && out.length >= total)) break;
    }
    return out;
  }
}

export const sleep = (ms) => new Promise(r => setTimeout(r, ms));