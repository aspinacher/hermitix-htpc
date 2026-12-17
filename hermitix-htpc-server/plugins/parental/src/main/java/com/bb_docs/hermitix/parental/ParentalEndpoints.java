package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.parental.model.ContentRating;
import com.bb_docs.hermitix.parental.model.FamilyChild;
import com.bb_docs.hermitix.parental.model.ParentalPolicy;
import com.bb_docs.hermitix.parental.model.ParentalUsageDaily;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.format.DateTimeParseException;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * COM-12 家长控制端点（分册1 §3.2 治理端点族 + §3.3 客户端面端点；B2 批）。

 * <p>信封纪律：json() 只写 data，宿主叠加 {code,message,data,traceId}（fe-fm 批教训；LearnEndpoints:28 同口径）。
 * 鉴权：治理面=guard + requirePermission("parental:policy:manage")（audit AuditEndpoints:26-32 同范式，
 * 权限不足=403 显式语义）；客户端面=仅 guard。G16：非管理范围的儿童策略一律 404 不泄露
 * （LearnEndpoints:30-33 口径；守护人判定=family_child active，批准提案④）。camelCase 字段。</p>
 * <p>B2 范围：策略 CRUD/PIN + policy/me + pin/verify。分级/使用/audit 查询端点属 B3（表与 mapper 已就位）。</p>
 * <p>B3 范围（lead 任务书 2026-12-16）：分级端点族（GET/PUT/DELETE ratings，rating:manage）+ 使用报告
 * （GET usage，usage:read，批准提案①隐私口径：仅域级秒数/守护人+admin）+ family_child 管理端点（设计补强，
 * B1 偏差#7 可用性缺口：GET/POST family-children + DELETE family-children/{childUserId}，policy:manage）。
 * 设计分册1 §7.2 B3 原列的 ratings/export、POST usage 上报、audit 查询不在本批任务书范围（登记后续批）。</p>
 * <p>B5（契约冻结批，lead 任务书 2026-12-16）：客户端消费面 ratings/export 与 POST usage、治理面 audit 查询
 * 由 ParentalB5Endpoints 实施；本类共享校验/范围工具对其包内开放（requireManageScope/requireClosedDomain/
 * requireClosedDomainOrNull/queryLong/jsonBody/principalOf）。</p>
 */
final class ParentalEndpoints {

    /** 测试注入键：测试路由表直接预置 Principal（notification/vision 同款模式）。 */
    static final String PRINCIPAL_ATTR = "parental.principal";

    /** 治理面权限点（V2 种子仅授 admin；命名规范 <plugin>:<resource>:<action>）。 */
    static final String PERMISSION_POLICY_MANAGE = "parental:policy:manage";

    /** B3 权限点（V2 种子 B1 预置仅授 admin；2026-12-17 V3 迁移补授 user 角色 usage:read——守护人 403 缺口修复，
     *  COM-12 未决#7；数据范围仍=family_child active 端点层判定，policy/rating:manage 两点保持仅 admin）。 */
    static final String PERMISSION_RATING_MANAGE = "parental:rating:manage";
    static final String PERMISSION_USAGE_READ = "parental:usage:read";

    private static final ObjectMapper JSON = new ObjectMapper();

    /** 域闭集（分册1 §2.3 content_rating.domain 注释同款；allowedDomains 同口径校验）。 */
    private static final Set<String> DOMAIN_CLOSED_SET =
            Set.of("media", "book", "music", "vision", "learn", "docs", "office", "games");

    /** PIN 口径（批准提案③）：4~6 位数字。 */
    private static final int PIN_MIN_LENGTH = 4;
    private static final int PIN_MAX_LENGTH = 6;

    /** Q9 终签默认（R4:127；policy/me 无策略行回落——与客户端 q9_policy() 对偶，分册2 §6.2）。
     * 总开关关/每日 60min/周末 10:00-21:00（ISO 日 6=周六/7=周日；600/1260=当日分钟数）。 */
    private static final int Q9_DAILY_LIMIT_MINUTES = 60;
    private static final String Q9_WINDOWS_JSON = "[{\"days\":[6,7],\"startMin\":600,\"endMin\":1260}]";

    /** windows_json/allowed_domains_json 列宽（DDL VARCHAR(512)）。 */
    private static final int JSON_COLUMN_MAX = 512;

    private ParentalEndpoints() {
    }

    static void register(Router router, ParentalStore store, AuthService auth) {
        Middleware guard = auth.guard();
        // 组合范式（AuditEndpoints:26-32 同款）：先 guard 绑定 Principal，再校验权限点
        Middleware manage = (exchange, chain) -> guard.handle(exchange, authenticated -> {
            auth.requirePermission(PERMISSION_POLICY_MANAGE);
            chain.proceed(authenticated);
        });
        // B3：分级管理（guard + parental:rating:manage）与使用报告（guard + parental:usage:read）同 audit 范式
        Middleware ratingManage = (exchange, chain) -> guard.handle(exchange, authenticated -> {
            auth.requirePermission(PERMISSION_RATING_MANAGE);
            chain.proceed(authenticated);
        });
        Middleware usageRead = (exchange, chain) -> guard.handle(exchange, authenticated -> {
            auth.requirePermission(PERMISSION_USAGE_READ);
            chain.proceed(authenticated);
        });
        // 治理面（家长/管理面；guard + parental:policy:manage）
        router.get("/api/parental/policies", manage, e -> listPolicies(e, store, auth));
        router.get("/api/parental/policies/{childUserId}", manage, e -> getPolicy(e, store, auth));
        router.put("/api/parental/policies/{childUserId}", manage, e -> putPolicy(e, store, auth));
        router.delete("/api/parental/policies/{childUserId}", manage, e -> deletePolicy(e, store, auth));
        router.put("/api/parental/policies/{childUserId}/pin", manage, e -> setPin(e, store, auth));
        // B3 治理面：内容分级注册表（分册1 §3.2；跨域无 per-child 范围，仅权限点门槛）
        router.get("/api/parental/ratings", ratingManage, e -> listRatings(e, store, auth));
        router.put("/api/parental/ratings/{domain}/{itemId}", ratingManage, e -> putRating(e, store, auth));
        router.delete("/api/parental/ratings/{domain}/{itemId}", ratingManage, e -> deleteRatingRoute(e, store, auth));
        // B3 治理面：使用报告（批准提案①：仅域级秒数/90 天保留期口径/守护人+admin 可见）
        router.get("/api/parental/usage", usageRead, e -> getUsage(e, store, auth));
        // B3 设计补强（B1 偏差#7）：family_child 管理端点（guard + parental:policy:manage）
        router.get("/api/parental/family-children", manage, e -> listFamilyChildren(e, store, auth));
        router.post("/api/parental/family-children", manage, e -> createFamilyChild(e, store, auth));
        router.delete("/api/parental/family-children/{childUserId}", manage, e -> deleteFamilyChild(e, store, auth));
        // 客户端面（guard；儿童本人或守护人代理调用）
        router.get("/api/parental/policy/me", guard, e -> policyMe(e, store, auth));
        router.post("/api/parental/pin/verify", guard, e -> pinVerify(e, store, auth));
    }
    // ---------------------------------------------------------------- 治理面（分册1 §3.2）

    /** GET /api/parental/policies — admin 回全量；守护人只回自己管理儿童（family_child active）。 */
    private static void listPolicies(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = principalOf(e, auth);
        List<ParentalPolicy> rows;
        if (principal.hasRole("admin")) {
            rows = store.listAllPolicies();
        } else {
            rows = store.listPoliciesByChildIds(store.listManagedChildIds(principal.userId()));
        }
        List<Map<String, Object>> policies = rows.stream().map(ParentalEndpoints::policyDto).toList();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("policies", policies);
        e.response().json(200, out);
    }

    /** GET /api/parental/policies/{childUserId} — 单条；非管理范围/无行=404（G16）。 */
    private static void getPolicy(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = principalOf(e, auth);
        String childUserId = pathVar(e, "childUserId");
        requireManageScope(principal, store, childUserId);
        ParentalPolicy policy = store.getPolicy(childUserId);
        if (policy == null) {
            throw ApiException.notFound("策略不存在");
        }
        e.response().json(200, policyDto(policy));
    }

    /**
     * PUT /api/parental/policies/{childUserId} — 全量 upsert；rev+1；审计 policy_update；422 校验。
     * 字段缺省语义：新建行缺省=Q9 终签默认；既有行缺省=保留原值；显式 null（windows/allowedDomains/
     * maxAgeRating）=清除。pin_* 列不受本端点影响（mapper upsert 仅策略字段）。
     */
    private static void putPolicy(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = principalOf(e, auth);
        String childUserId = pathVar(e, "childUserId");
        requireManageScope(principal, store, childUserId);
        JsonNode body = jsonBody(e);
        ParentalPolicy existing = store.getPolicy(childUserId);
        boolean enabled = body.has("enabled")
                ? requireBoolean(body.get("enabled"), "enabled")
                : existing != null && Integer.valueOf(1).equals(existing.getEnabled());
        int dailyLimit = body.has("dailyLimitMinutes")
                ? requireIntInRange(body.get("dailyLimitMinutes"), "dailyLimitMinutes", 0, 1440)
                : existing != null && existing.getDailyLimitMinutes() != null
                        ? existing.getDailyLimitMinutes() : Q9_DAILY_LIMIT_MINUTES;
        int extension = body.has("extensionMinutes")
                ? requireIntInRange(body.get("extensionMinutes"), "extensionMinutes", 0, 1440)
                : existing != null && existing.getExtensionMinutes() != null
                        ? existing.getExtensionMinutes() : ParentalStore.DEFAULT_EXTENSION_MINUTES;
        String windowsJson = body.has("windows")
                ? (body.get("windows").isNull() ? null : serializeWindows(body.get("windows")))
                : existing != null ? existing.getWindowsJson() : null;
        String domainsJson = body.has("allowedDomains")
                ? (body.get("allowedDomains").isNull() ? null : serializeDomains(body.get("allowedDomains")))
                : existing != null ? existing.getAllowedDomainsJson() : null;
        Integer maxAgeRating = body.has("maxAgeRating")
                ? (body.get("maxAgeRating").isNull()
                        ? null : requireIntInRange(body.get("maxAgeRating"), "maxAgeRating", 1, 3))
                : existing != null ? existing.getMaxAgeRating() : null;
        ParentalPolicy saved = store.putPolicy(childUserId,
                new ParentalStore.PolicyDraft(enabled, dailyLimit, extension, windowsJson, domainsJson,
                        maxAgeRating),
                principal.userId(), LocalDateTime.now());
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("policy", policyDto(saved));
        out.put("rev", saved.getRev());
        e.response().json(200, out);
    }

    /** DELETE /api/parental/policies/{childUserId} — 幂等删策略=停治理（保留 usage/audit/family_child）。 */
    private static void deletePolicy(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = principalOf(e, auth);
        String childUserId = pathVar(e, "childUserId");
        requireManageScope(principal, store, childUserId);
        store.deletePolicy(childUserId, principal.userId(), LocalDateTime.now());
        e.response().json(200, Map.of("ok", true));
    }

    /**
     * PUT /api/parental/policies/{childUserId}/pin — 设/改/重置同口；4~6 位数字；argon2id 服务端校验
     * （批准提案③/B-17）；限流态归零；审计 pin_set。明文 PIN 永不回显、不落日志（凭据纪律）。
     */
    private static void setPin(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = principalOf(e, auth);
        String childUserId = pathVar(e, "childUserId");
        requireManageScope(principal, store, childUserId);
        if (store.getPolicy(childUserId) == null) {
            throw ApiException.notFound("策略不存在");
        }
        String pin = requirePin(jsonBody(e).get("pin"));
        String pinHash = PinHasher.hash(pin);
        LocalDateTime now = LocalDateTime.now();
        store.setPin(childUserId, principal.userId(), pinHash, now);
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true);
        out.put("pinUpdatedAt", now.toString());
        e.response().json(200, out);
    }
    // ---------------------------------------------------------------- B3：内容分级注册表（分册1 §3.2/§4；批准提案②）

    /**
     * GET /api/parental/ratings?domain=&page=&size= — 分级注册表列表（跨域无 per-child 数据范围；
     * domain 可选闭集过滤，缺省=全域）。分页钳制同 audit 范式（AuditEndpoints:36-39：size 1~200，非法回落缺省）。
     */
    private static void listRatings(HttpExchange e, ParentalStore store, AuthService auth) {
        principalOf(e, auth); // 登录断言（权限点由中间件保证）
        String domain = requireClosedDomainOrNull(e.request().queryParams().get("domain"));
        long page = queryLong(e, "page", 1L);
        int size = (int) queryLong(e, "size", 50L);
        int limit = Math.min(Math.max(size, 1), 200);
        long offset = Math.max(page - 1, 0) * limit;
        List<ContentRating> rows = store.listRatings(domain, offset, limit);
        List<Map<String, Object>> items = rows.stream().map(rating -> {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("domain", rating.getDomain());
            item.put("itemId", rating.getItemId());
            item.put("ageRating", rating.getAgeRating());
            item.put("updatedAt", rating.getUpdatedAt() == null ? null : rating.getUpdatedAt().toString());
            return item;
        }).toList();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("page", page);
        out.put("size", limit);
        out.put("total", store.countRatings(domain));
        out.put("items", items);
        e.response().json(200, out);
    }

    /**
     * PUT /api/parental/ratings/{domain}/{itemId} — 设分级（1~3 闭集，422）；新建 rev=0/更新 rev+1；审计 rating_set。
     * 未分级 fail-open 语义由消费方（客户端过滤）承载：无行=不拦截（批准提案②/G6 误拦截 0）。
     */
    private static void putRating(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = principalOf(e, auth);
        String domain = requireClosedDomain(pathVar(e, "domain"));
        String itemId = requireItemId(pathVar(e, "itemId"));
        JsonNode body = jsonBody(e);
        int ageRating = requireIntInRange(body.get("ageRating"), "ageRating", 1, 3);
        int rev = store.setRating(domain, itemId, ageRating, principal.userId(), LocalDateTime.now());
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true);
        out.put("rev", rev);
        e.response().json(200, out);
    }

    /** DELETE /api/parental/ratings/{domain}/{itemId} — 移除分级=回落 fail-open（无行=未分级=不拦截）。幂等；审计 rating_delete。 */
    private static void deleteRatingRoute(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = principalOf(e, auth);
        String domain = requireClosedDomain(pathVar(e, "domain"));
        String itemId = requireItemId(pathVar(e, "itemId"));
        store.deleteRating(domain, itemId, principal.userId(), LocalDateTime.now());
        e.response().json(200, Map.of("ok", true));
    }
    // ---------------------------------------------------------------- B3：使用报告（批准提案①隐私口径）

    /**
     * GET /api/parental/usage?childUserId=&from=&to= — 按域日聚合秒数（仅域级，无 per-item；批准提案①）。
     * 可见范围：admin 全量任意儿童；守护人仅 family_child active 在管儿童（否则 404 不泄露，G16）。
     * from/to 缺省近 7 天（含当日；设计「待验证口径」登记）；保留期 90 天=清理 job 口径，查询只读现存行。
     */
    private static void getUsage(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = principalOf(e, auth);
        String childUserId = e.request().queryParams().get("childUserId");
        if (childUserId == null || childUserId.isBlank()) {
            throw ApiException.validation("缺少 childUserId");
        }
        childUserId = childUserId.trim();
        if (!principal.hasRole("admin")) {
            requireManageScope(principal, store, childUserId);
        }
        LocalDate today = LocalDate.now();
        LocalDate from = requireQueryDate(e, "from", today.minusDays(6));
        LocalDate to = requireQueryDate(e, "to", today);
        if (from.isAfter(to)) {
            throw ApiException.validation("from 不得晚于 to");
        }
        List<ParentalUsageDaily> rows = store.listUsage(childUserId, from, to);
        List<Map<String, Object>> days = rows.stream().map(row -> {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("date", row.getUsageDate() == null ? null : row.getUsageDate().toString());
            item.put("domain", row.getDomain());
            item.put("seconds", row.getSeconds());
            return item;
        }).toList();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("childUserId", childUserId);
        out.put("from", from.toString());
        out.put("to", to.toString());
        out.put("days", days);
        e.response().json(200, out);
    }
    // ---------------------------------------------------------------- B3：family_child 管理（设计补强；B1 偏差#7 可用性缺口）

    /**
     * GET /api/parental/family-children — 在管儿童列表（B4 治理 UI 儿童选择器数据源）。
     * admin=全量（含 revoked，管理视图）；守护人=本人关联（不限 status）。
     */
    private static void listFamilyChildren(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = principalOf(e, auth);
        List<FamilyChild> rows = principal.hasRole("admin")
                ? store.listAllLinks()
                : store.listLinksByGuardian(principal.userId());
        List<Map<String, Object>> children = rows.stream().map(link -> {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("childUserId", link.getChildUserId());
            item.put("guardianUserId", link.getGuardianUserId());
            item.put("status", link.getStatus());
            item.put("createdAt", link.getCreatedAt() == null ? null : link.getCreatedAt().toString());
            item.put("updatedAt", link.getUpdatedAt() == null ? null : link.getUpdatedAt().toString());
            return item;
        }).toList();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("children", children);
        e.response().json(200, out);
    }

    /**
     * POST /api/parental/family-children — {childUserId} 建联（admin/守护人，guard+parental:policy:manage）。
     * uk=child_user_id（一儿童一守护人，分册1 §2.3）：既有 active 同守护人=幂等 ok；异守护人=409；
     * revoked=再关联（reactivate，守护人可变更）；无行=新建 active。self-guardianship（childUserId=本人）=422。
     */
    private static void createFamilyChild(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = principalOf(e, auth);
        String childUserId = requireChildUserId(jsonBody(e).get("childUserId"));
        if (childUserId.equals(principal.userId())) {
            throw ApiException.validation("不能将自己设为被管理儿童");
        }
        LocalDateTime now = LocalDateTime.now();
        FamilyChild existing = store.findLinkByChild(childUserId);
        Map<String, Object> out = new LinkedHashMap<>();
        if (existing != null && "active".equals(existing.getStatus())) {
            if (!principal.userId().equals(existing.getGuardianUserId())) {
                throw ApiException.conflict("该儿童已有守护人（一儿童一守护人）");
            }
            out.put("ok", true);
            out.put("status", "active");
            out.put("existed", true);
        } else if (existing != null) {
            store.reactivateFamilyLink(existing.getId(), childUserId, principal.userId(), now);
            out.put("ok", true);
            out.put("status", "active");
            out.put("existed", true);
            out.put("reactivated", true);
        } else {
            store.addFamilyLink(principal.userId(), childUserId, now);
            out.put("ok", true);
            out.put("status", "active");
        }
        e.response().json(200, out);
    }

    /**
     * DELETE /api/parental/family-children/{childUserId} — 解关联（revoked 语义：软删保留行供审计/再关联）。
     * admin 任意；守护人仅本人关联（他人关联=404 不泄露）；无关联=404；已 revoked=幂等 ok。
     */
    private static void deleteFamilyChild(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = principalOf(e, auth);
        String childUserId = pathVar(e, "childUserId");
        FamilyChild existing = store.findLinkByChild(childUserId);
        if (existing == null) {
            throw ApiException.notFound("关联不存在");
        }
        if (!principal.hasRole("admin") && !principal.userId().equals(existing.getGuardianUserId())) {
            throw ApiException.notFound("关联不存在");
        }
        if ("active".equals(existing.getStatus())) {
            store.revokeFamilyLink(existing.getId(), childUserId, principal.userId(), LocalDateTime.now());
        }
        e.response().json(200, Map.of("ok", true));
    }
    // ---------------------------------------------------------------- 客户端面（分册1 §3.3）

    /**
     * GET /api/parental/policy/me — 按 principal.userId 查儿童策略；无策略行=回落 Q9 终签默认
     *（enabled=false/60min/周末 10:00-21:00，与客户端 q9_policy() 对偶，两侧口径一致，分册2 §6.2）。
     * 守护人代理传 ?childUserId= 需管理范围校验（否则 404，未决项#7 之 B2 定稿：守护人=family_child active）。
     */
    private static void policyMe(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = principalOf(e, auth);
        String proxyChild = e.request().queryParams().get("childUserId");
        String target;
        if (proxyChild != null && !proxyChild.isBlank()) {
            target = proxyChild.trim();
            if (!principal.hasRole("admin")) {
                requireManageScope(principal, store, target);
            }
        } else {
            target = principal.userId();
        }
        ParentalPolicy policy = store.getPolicy(target);
        e.response().json(200, policy == null ? q9DefaultPolicy() : policyDtoClient(policy));
    }

    /**
     * POST /api/parental/pin/verify — 校验对象=调用者绑定策略的 PIN（kid 设备流程=儿童本人会话；
     * 守护人代理校验=未决项#7，本批不实现）。成功发放 grant{type=extension,minutes=策略 extensionMinutes
     * （默认 30）,validUntil}（恰 30min 不漂移，R2:95）；审计 pin_verify_ok + extension_grant；
     * 失败按限流语义（403/429，状态落库）。离线 fail-closed=客户端侧语义（批准提案③）。
     */
    private static void pinVerify(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = principalOf(e, auth);
        String pin = requirePin(jsonBody(e).get("pin"));
        ParentalStore.VerifyOutcome outcome = store.verifyPin(principal.userId(), pin, LocalDateTime.now());
        Map<String, Object> grant = new LinkedHashMap<>();
        grant.put("type", outcome.grantType());
        grant.put("minutes", outcome.minutes());
        grant.put("validUntil", outcome.validUntil().toString());
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("ok", true);
        out.put("grant", grant);
        e.response().json(200, out);
    }

    // ---------------------------------------------------------------- DTO（camelCase；pin 明文/哈希永不出）

    /** 治理面 DTO（列表/单条）：childUserId + 策略字段 + pinSet/pinUpdatedAt + rev。 */
    private static Map<String, Object> policyDto(ParentalPolicy policy) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("childUserId", policy.getChildUserId());
        putBasePolicyFields(out, policy);
        out.put("pinUpdatedAt", policy.getPinUpdatedAt() == null ? null : policy.getPinUpdatedAt().toString());
        return out;
    }

    /** 客户端面 DTO（policy/me）：分册1 §3.3 形状（无 childUserId/pinUpdatedAt）。 */
    private static Map<String, Object> policyDtoClient(ParentalPolicy policy) {
        Map<String, Object> out = new LinkedHashMap<>();
        putBasePolicyFields(out, policy);
        return out;
    }

    private static void putBasePolicyFields(Map<String, Object> out, ParentalPolicy policy) {
        out.put("enabled", policy.getEnabled() != null && policy.getEnabled() == 1);
        out.put("dailyLimitMinutes", policy.getDailyLimitMinutes());
        out.put("extensionMinutes", policy.getExtensionMinutes());
        out.put("windows", parseJsonList(policy.getWindowsJson()));
        out.put("allowedDomains", parseJsonList(policy.getAllowedDomainsJson()));
        out.put("maxAgeRating", policy.getMaxAgeRating());
        out.put("pinSet", policy.getPinHash() != null && !policy.getPinHash().isBlank());
        out.put("rev", policy.getRev());
    }

    /** Q9 终签默认回落（无策略行；R4:127：总开关关/60min 每日/周末 10:00-21:00）。 */
    private static Map<String, Object> q9DefaultPolicy() {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("enabled", false);
        out.put("dailyLimitMinutes", Q9_DAILY_LIMIT_MINUTES);
        out.put("extensionMinutes", ParentalStore.DEFAULT_EXTENSION_MINUTES);
        out.put("windows", parseJsonList(Q9_WINDOWS_JSON));
        out.put("allowedDomains", List.of());
        out.put("maxAgeRating", null);
        out.put("pinSet", false);
        out.put("rev", 0);
        return out;
    }
    // ---------------------------------------------------------------- 工具（鉴权/范围/校验/JSON）

    /** 当前用户：测试预置 attr 优先（测试路由表不执行 guard 绑定），回落 guard 的 ScopedValue 绑定；无则 401。 */
    static Principal principalOf(HttpExchange e, AuthService auth) {
        Principal principal = e.attr(PRINCIPAL_ATTR, Principal.class);
        if (principal == null && auth != null) {
            principal = auth.current();
        }
        if (principal == null) {
            throw ApiException.unauthorized("当前请求未认证");
        }
        return principal;
    }

    /** G16 管理范围：admin=全量；守护人=family_child active（分册1 §2.4）；其余=404 不泄露。 */
    static void requireManageScope(Principal principal, ParentalStore store, String childUserId) {
        if (principal.hasRole("admin")) {
            return;
        }
        if (!store.isManagedBy(childUserId, principal.userId())) {
            throw ApiException.notFound("策略不存在");
        }
    }

    /** 域闭集校验（422；分册1 §2.3 content_rating.domain 同款闭集）。 */
    static String requireClosedDomain(String raw) {
        String domain = raw == null ? "" : raw.trim();
        if (!DOMAIN_CLOSED_SET.contains(domain)) {
            throw ApiException.validation("domain 非法（闭集 media/book/music/vision/learn/docs/office/games）");
        }
        return domain;
    }

    /** 域闭集可选（GET /ratings?domain=：缺省/空白=null=全域；非空须闭集否则 422）。 */
    static String requireClosedDomainOrNull(String raw) {
        if (raw == null || raw.isBlank()) {
            return null;
        }
        return requireClosedDomain(raw);
    }

    /** itemId 校验：非空且 ≤64（列宽 VARCHAR(64)；越界 422 而非 DB 层崩）。 */
    private static String requireItemId(String raw) {
        String itemId = raw == null ? "" : raw.trim();
        if (itemId.isEmpty()) {
            throw ApiException.validation("缺少 itemId");
        }
        if (itemId.length() > 64) {
            throw ApiException.validation("itemId 超出长度上限 64");
        }
        return itemId;
    }

    /** childUserId 校验（family_child 建联：非空且 ≤64=列宽）。 */
    private static String requireChildUserId(JsonNode node) {
        if (node == null || node.isNull() || !node.isTextual() || node.asText().isBlank()) {
            throw ApiException.validation("缺少 childUserId");
        }
        String value = node.asText().trim();
        if (value.length() > 64) {
            throw ApiException.validation("childUserId 超出长度上限 64");
        }
        return value;
    }

    /** 查询日期参数：ISO（yyyy-MM-dd）；缺省=默认值；非法格式 422（分册1 §3.1）。 */
    private static LocalDate requireQueryDate(HttpExchange e, String name, LocalDate def) {
        String raw = e.request().queryParams().get(name);
        if (raw == null || raw.isBlank()) {
            return def;
        }
        try {
            return LocalDate.parse(raw.trim());
        } catch (DateTimeParseException failure) {
            throw ApiException.validation(name + " 须为 ISO 日期（yyyy-MM-dd）");
        }
    }

    /** 查询整数参数：非法/缺失回落默认值（audit parseLong 同范式，AuditEndpoints:43-52）。 */
    static long queryLong(HttpExchange e, String name, long def) {
        String raw = e.request().queryParams().get(name);
        if (raw == null || raw.isBlank()) {
            return def;
        }
        try {
            return Long.parseLong(raw.trim());
        } catch (NumberFormatException failure) {
            return def;
        }
    }

    private static String pathVar(HttpExchange e, String name) {
        String raw = e.request().pathVar(name);
        if (raw == null || raw.isBlank()) {
            throw ApiException.validation("缺少 " + name);
        }
        return raw.trim();
    }

    static JsonNode jsonBody(HttpExchange e) {
        String raw = e.request().bodyText();
        if (raw == null || raw.isBlank()) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体为空");
        }
        try {
            return JSON.readTree(raw);
        } catch (Exception failure) {
            throw new ApiException(ErrorCode.BAD_REQUEST, "请求体不是合法 JSON");
        }
    }

    private static boolean requireBoolean(JsonNode node, String field) {
        if (node == null || !node.isBoolean()) {
            throw ApiException.validation(field + " 须为布尔");
        }
        return node.asBoolean();
    }

    /** 整数 + 闭区间校验（分册1 §3.1：422 参数越界；分钟数 0-1440/分级 1-3）。 */
    private static int requireIntInRange(JsonNode node, String field, int min, int max) {
        if (node == null || node.isNull()) {
            throw ApiException.validation("缺少 " + field);
        }
        if (!node.isIntegralNumber()) {
            throw ApiException.validation(field + " 须为整数");
        }
        int value = node.asInt();
        if (value < min || value > max) {
            throw ApiException.validation(field + " 超出范围 " + min + "~" + max);
        }
        return value;
    }

    /** PIN 4~6 位数字（批准提案③；分册1 §3.1 422）。 */
    private static String requirePin(JsonNode node) {
        if (node == null || node.isNull() || !node.isTextual()) {
            throw ApiException.validation("缺少 pin");
        }
        String pin = node.asText();
        if (!pin.matches("\\d{" + PIN_MIN_LENGTH + "," + PIN_MAX_LENGTH + "}")) {
            throw ApiException.validation("PIN 须为 " + PIN_MIN_LENGTH + "~" + PIN_MAX_LENGTH + " 位数字");
        }
        return pin;
    }

    /**
     * 时段窗校验+紧凑序列化：[{days:[1~7 ISO],startMin:0-1440,endMin:0-1440,endMin>=startMin}]。
     * 结构为 Q9 口径（R4:127：周末 10:00-21:00=600/1260 当日分钟数）；结构细节待客户端批对偶确认（登记）。
     */
    private static String serializeWindows(JsonNode node) {
        if (!node.isArray()) {
            throw ApiException.validation("windows 须为数组");
        }
        List<Map<String, Object>> windows = new ArrayList<>();
        for (JsonNode window : node) {
            if (!window.isObject()) {
                throw ApiException.validation("windows 元素须为对象");
            }
            JsonNode days = window.get("days");
            if (days == null || !days.isArray() || days.isEmpty()) {
                throw ApiException.validation("windows.days 须为非空数组");
            }
            List<Integer> dayList = new ArrayList<>();
            for (JsonNode day : days) {
                if (!day.isIntegralNumber() || day.asInt() < 1 || day.asInt() > 7) {
                    throw ApiException.validation("windows.days 取值 1~7（ISO 周一~周日）");
                }
                dayList.add(day.asInt());
            }
            int startMin = requireIntInRange(window.get("startMin"), "windows.startMin", 0, 1440);
            int endMin = requireIntInRange(window.get("endMin"), "windows.endMin", 0, 1440);
            if (endMin < startMin) {
                throw ApiException.validation("windows.endMin 不得小于 startMin");
            }
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("days", dayList);
            item.put("startMin", startMin);
            item.put("endMin", endMin);
            windows.add(item);
        }
        return writeJsonWithinLimit(windows, "windows");
    }

    /** 允许域校验+紧凑序列化（闭集；空数组=enabled 时全不放行，分册1 §2.3）。 */
    private static String serializeDomains(JsonNode node) {
        if (!node.isArray()) {
            throw ApiException.validation("allowedDomains 须为数组");
        }
        List<String> domains = new ArrayList<>();
        for (JsonNode domain : node) {
            if (!domain.isTextual() || !DOMAIN_CLOSED_SET.contains(domain.asText())) {
                throw ApiException.validation("allowedDomains 含非法域（闭集 media/book/music/vision/learn/docs/office/games）");
            }
            domains.add(domain.asText());
        }
        return writeJsonWithinLimit(domains, "allowedDomains");
    }

    private static String writeJsonWithinLimit(Object value, String field) {
        String json;
        try {
            json = JSON.writeValueAsString(value);
        } catch (Exception failure) {
            throw ApiException.internal(field + " JSON 序列化失败");
        }
        if (json.length() > JSON_COLUMN_MAX) {
            throw ApiException.validation(field + " 超出存储上限 " + JSON_COLUMN_MAX + " 字符");
        }
        return json;
    }

    /** 存储 JSON → 响应列表（空/损坏回落空数组——损坏行属运营事故，端点不 500）。 */
    private static Object parseJsonList(String json) {
        if (json == null || json.isBlank()) {
            return List.of();
        }
        try {
            JsonNode node = JSON.readTree(json);
            return node.isArray() ? JSON.convertValue(node, List.class) : List.of();
        } catch (Exception failure) {
            return List.of();
        }
    }
}
