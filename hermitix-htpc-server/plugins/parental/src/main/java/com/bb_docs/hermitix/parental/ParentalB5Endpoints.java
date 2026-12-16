package com.bb_docs.hermitix.parental;

import com.bb_docs.hermitix.parental.model.ContentRating;
import com.bb_docs.hermitix.parental.model.ParentalAuditEvent;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.LocalTime;
import java.time.format.DateTimeParseException;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * COM-12 B5 契约冻结批：客户端消费面端点 + 治理审计查询（设计分册1 §3.2/§3.3、分册2 §6；
 * lead 任务书 2026-12-16；B3 回报登记 deviation#9——分册1 §7.2 原列 B3 的客户端消费面端点归本批实施）。
 *
 * <p>三端点（信封纪律同 ParentalEndpoints：json() 只写 data，宿主叠加 {code,message,data,traceId}；camelCase）：</p>
 * <ul>
 *   <li>GET /api/parental/ratings/export — 客户端拉取分级注册表做本地过滤（MED-08 衔接，分册1 §4.2 案 A/§4.3）；
 *       仅 guard（注册表无 per-child 数据范围，任何登录用户可拉）；全量（无 sinceRev）+ 增量（sinceRev）两态。</li>
 *   <li>POST /api/parental/usage — 客户端使用上报（分册2 §6.3 outbox 离线补报重放）；仅 guard；
 *       缺省=本人上报；守护人代报（带 childUserId）需 admin 角色或 family_child active 管理范围，否则 404
 *       （G16，policy/me 同口径）；同 (child,date,domain) 覆盖语义=重放不重复计数（分册2 §6.3 幂等口径）；
 *       仅写域级秒数（批准提案①隐私口径：无 per-item 明细）。</li>
 *   <li>GET /api/parental/audit — 治理审计轨迹查询（分册1 §3.2）；guard + parental:policy:manage（audit 范式）；
 *       admin=全量；守护人=仅本人管理儿童的事件（rating_set 等 child_user_id NULL 的跨儿童事件不可见）。</li>
 * </ul>
 *
 * <p>强制执行语义边界（分册2 §6.1/§6.4）：服务端只存策略/收报告/验 PIN；列表过滤/到点锁定/域隐藏
 * 全在客户端（Rust，独立工件，范围外）。契约冻结文档=分册3《客户端批交接契约》。</p>
 */
final class ParentalB5Endpoints {

    private static final ObjectMapper JSON = new ObjectMapper();

    /** 使用秒数上限：单域单日 ≤86400（一天物理上限；超限=客户端 bug，422）。 */
    private static final int MAX_USAGE_SECONDS_PER_DAY = 86400;

    private ParentalB5Endpoints() {
    }

    static void register(Router router, ParentalStore store, AuthService auth) {
        Middleware guard = auth.guard();
        // 治理面组合范式（AuditEndpoints:26-32 / ParentalEndpoints.register 同款）：guard 绑定后校验权限点
        Middleware manage = (exchange, chain) -> guard.handle(exchange, authenticated -> {
            auth.requirePermission(ParentalEndpoints.PERMISSION_POLICY_MANAGE);
            chain.proceed(authenticated);
        });
        // 客户端消费面（分册1 §3.3）：仅 guard
        router.get("/api/parental/ratings/export", guard, e -> exportRatings(e, store, auth));
        router.post("/api/parental/usage", guard, e -> postUsage(e, store, auth));
        // 治理面：审计查询（分册1 §3.2；guard + parental:policy:manage）
        router.get("/api/parental/audit", manage, e -> queryAudit(e, store, auth));
    }
    // ---------------------------------------------------------------- GET /ratings/export（客户端分级拉取）

    /**
     * GET /api/parental/ratings/export?domain=&sinceRev= — 分级注册表批量拉取（客户端本地过滤，MED-08）。
     * 全量（无 sinceRev）：范围内全部行。增量（sinceRev=N≥0）：rev>N 或 rev=0 的行（新建未更新条目——超集口径，
     * 客户端幂等应用；代价=未更新条目重复下发，注册表人工设定规模下无害）；响应 rev=范围内 max rev=下次增量水位。
     * deleted 恒 []（v1 无 tombstone：分级删除=删行；删除语义经周期全量重拉收口——客户端登录时全量拉取，分册2 §6.2）。
     */
    private static void exportRatings(HttpExchange e, ParentalStore store, AuthService auth) {
        ParentalEndpoints.principalOf(e, auth); // 登录断言（客户端面=仅 guard；注册表无 per-child 范围）
        String domain = ParentalEndpoints.requireClosedDomainOrNull(e.request().queryParams().get("domain"));
        Integer sinceRev = parseSinceRev(e);
        List<ContentRating> rows = sinceRev == null
                ? store.listRatingsForExport(domain)
                : store.listRatingsIncremental(domain, sinceRev);
        List<Map<String, Object>> items = rows.stream().map(rating -> {
            Map<String, Object> item = new LinkedHashMap<>();
            item.put("domain", rating.getDomain());
            item.put("itemId", rating.getItemId());
            item.put("ageRating", rating.getAgeRating());
            item.put("rev", rating.getRev());
            item.put("updatedAt", rating.getUpdatedAt() == null ? null : rating.getUpdatedAt().toString());
            return item;
        }).toList();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("domain", domain);
        out.put("rev", store.maxRatingRev(domain));
        out.put("items", items);
        out.put("deleted", List.of());
        out.put("exportedAt", LocalDateTime.now().toString());
        e.response().json(200, out);
    }

    /** sinceRev 查询参数：缺省/空白=null（全量）；负数/非整数=422（分册1 §3.1）。 */
    private static Integer parseSinceRev(HttpExchange e) {
        String raw = e.request().queryParams().get("sinceRev");
        if (raw == null || raw.isBlank()) {
            return null;
        }
        int value;
        try {
            value = Integer.parseInt(raw.trim());
        } catch (NumberFormatException failure) {
            throw ApiException.validation("sinceRev 须为整数");
        }
        if (value < 0) {
            throw ApiException.validation("sinceRev 不得为负");
        }
        return value;
    }
    // ---------------------------------------------------------------- POST /usage（客户端使用上报）

    /**
     * POST /api/parental/usage — 客户端使用上报（分册2 §6.3；离线期间入 outbox 重放）。
     * 请求体两形状（二选一，并存=422）：① {childUserId?, date, perDomainSeconds:{domain:seconds}}（分册1 §3.3 原形）；
     * ② {childUserId?, date, domain, seconds}（单域简写）。date 必填 ISO 且禁未来（422）；域闭集（422）；
     * seconds 整数 0~86400（422）。幂等=同 (child,date,domain) 覆盖语义（客户端为计数权威，服务端是报告镜像；
     * outbox 重放同报文不重复计数——分册2 §6.3；纠正报告=覆盖新值）。childUserId 缺省=本人；显式=代报：
     * admin 角色放行，守护人需 family_child active 管理范围，否则 404（G16）。
     * 静默（不审计）：周期上报为高频事件流，parental_audit 职责=治理动作（分册1 §2.2）；usage 行自身即记录。
     */
    private static void postUsage(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = ParentalEndpoints.principalOf(e, auth);
        JsonNode body = ParentalEndpoints.jsonBody(e);
        String target = resolveUsageTarget(principal, store, body.get("childUserId"));
        LocalDate date = requireUsageDate(body.get("date"));
        Map<String, Integer> entries = parseUsageEntries(body);
        LocalDateTime now = LocalDateTime.now();
        for (Map.Entry<String, Integer> entry : entries.entrySet()) {
            store.upsertUsage(target, date, entry.getKey(), entry.getValue(), now);
        }
        e.response().json(200, Map.of("ok", true));
    }

    /** 代报目标：缺省=本人；显式=本人放行，他人需管理范围（admin 全量/守护人 active/其余 404，G16）。 */
    private static String resolveUsageTarget(Principal principal, ParentalStore store, JsonNode childNode) {
        if (childNode == null || childNode.isNull()) {
            return principal.userId();
        }
        if (!childNode.isTextual() || childNode.asText().isBlank()) {
            throw ApiException.validation("childUserId 须为非空字符串");
        }
        String childUserId = childNode.asText().trim();
        if (childUserId.length() > 64) {
            throw ApiException.validation("childUserId 超出长度上限 64");
        }
        if (childUserId.equals(principal.userId())) {
            return childUserId;
        }
        ParentalEndpoints.requireManageScope(principal, store, childUserId);
        return childUserId;
    }

    /** date：必填 ISO（yyyy-MM-dd）；未来日期 422（分册1 §3.3「date 禁未来」）。 */
    private static LocalDate requireUsageDate(JsonNode node) {
        if (node == null || node.isNull() || !node.isTextual()) {
            throw ApiException.validation("缺少 date");
        }
        LocalDate date;
        try {
            date = LocalDate.parse(node.asText().trim());
        } catch (DateTimeParseException failure) {
            throw ApiException.validation("date 须为 ISO 日期（yyyy-MM-dd）");
        }
        if (date.isAfter(LocalDate.now())) {
            throw ApiException.validation("date 不得为未来日期");
        }
        return date;
    }

    /** 上报条目解析：perDomainSeconds（分册1 §3.3 原形）或单域简写 domain+seconds；并存=422；至少一条目。 */
    private static Map<String, Integer> parseUsageEntries(JsonNode body) {
        JsonNode perDomain = body.get("perDomainSeconds");
        boolean hasSingle = body.has("domain") || body.has("seconds");
        Map<String, Integer> entries = new LinkedHashMap<>();
        if (perDomain != null && !perDomain.isNull()) {
            if (hasSingle) {
                throw ApiException.validation("perDomainSeconds 与 domain/seconds 不得同时提供");
            }
            if (!perDomain.isObject()) {
                throw ApiException.validation("perDomainSeconds 须为对象");
            }
            Iterator<Map.Entry<String, JsonNode>> fields = perDomain.fields();
            while (fields.hasNext()) {
                Map.Entry<String, JsonNode> field = fields.next();
                String domain = ParentalEndpoints.requireClosedDomain(field.getKey());
                entries.put(domain, requireUsageSeconds(field.getValue(), domain));
            }
            if (entries.isEmpty()) {
                throw ApiException.validation("perDomainSeconds 不得为空");
            }
            return entries;
        }
        if (!hasSingle) {
            throw ApiException.validation("缺少 perDomainSeconds 或 domain/seconds");
        }
        JsonNode domainNode = body.get("domain");
        if (domainNode == null || domainNode.isNull() || !domainNode.isTextual()) {
            throw ApiException.validation("缺少 domain 或 domain 非字符串");
        }
        String domain = ParentalEndpoints.requireClosedDomain(domainNode.asText());
        entries.put(domain, requireUsageSeconds(body.get("seconds"), domain));
        return entries;
    }

    /** seconds：整数 0~86400（域级单日秒数上限=一天物理上限；超限=客户端 bug，422）。 */
    private static int requireUsageSeconds(JsonNode node, String domain) {
        if (node == null || node.isNull()) {
            throw ApiException.validation("缺少 " + domain + " 秒数");
        }
        if (!node.isIntegralNumber()) {
            throw ApiException.validation(domain + " 秒数须为整数");
        }
        int value = node.asInt();
        if (value < 0 || value > MAX_USAGE_SECONDS_PER_DAY) {
            throw ApiException.validation(domain + " 秒数超出范围 0~" + MAX_USAGE_SECONDS_PER_DAY);
        }
        return value;
    }
    // ---------------------------------------------------------------- GET /audit（治理审计查询）

    /**
     * GET /api/parental/audit?childUserId=&action=&from=&to=&page=&size= — 治理审计轨迹（分册1 §3.2）。
     * 范围：admin=全量（含 rating_set 等 child_user_id NULL 的跨儿童事件）；守护人=仅本人管理儿童（family_child active）；
     * 显式 childUserId 越管理范围=404（G16）。from/to=ISO 日期（含当日；非法 422；from 晚于 to 422）；
     * 分页钳制 1~200（audit 范式 AuditEndpoints:36-39）；occurred_at 倒序。
     */
    private static void queryAudit(HttpExchange e, ParentalStore store, AuthService auth) {
        Principal principal = ParentalEndpoints.principalOf(e, auth);
        long page = ParentalEndpoints.queryLong(e, "page", 1L);
        int size = (int) ParentalEndpoints.queryLong(e, "size", 50L);
        int limit = Math.min(Math.max(size, 1), 200);
        String childParam = trimToNull(e.request().queryParams().get("childUserId"));
        List<String> scope;
        if (childParam != null) {
            if (!principal.hasRole("admin")) {
                ParentalEndpoints.requireManageScope(principal, store, childParam);
            }
            scope = List.of(childParam);
        } else if (principal.hasRole("admin")) {
            scope = null; // admin 无显式儿童=全量
        } else {
            scope = store.listManagedChildIds(principal.userId());
            if (scope.isEmpty()) {
                e.response().json(200, auditPage(page, limit, 0, List.of()));
                return;
            }
        }
        String action = trimToNull(e.request().queryParams().get("action"));
        LocalDate fromParam = optionalQueryDate(e, "from");
        LocalDate toParam = optionalQueryDate(e, "to");
        if (fromParam != null && toParam != null && fromParam.isAfter(toParam)) {
            throw ApiException.validation("from 不得晚于 to");
        }
        LocalDateTime from = fromParam == null ? null : fromParam.atStartOfDay();
        LocalDateTime to = toParam == null ? null : toParam.atTime(LocalTime.MAX);
        long total = store.countAuditFiltered(scope, action, from, to);
        long offset = Math.max(page - 1, 0) * limit;
        List<Map<String, Object>> events = offset >= total ? List.of()
                : store.queryAudit(scope, action, from, to, offset, limit).stream()
                        .map(ParentalB5Endpoints::auditDto).toList();
        e.response().json(200, auditPage(page, limit, total, events));
    }

    private static Map<String, Object> auditPage(long page, int size, long total, List<Map<String, Object>> events) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("page", page);
        out.put("size", size);
        out.put("total", total);
        out.put("events", events);
        return out;
    }

    /** 审计行 DTO：action/actor/target(childUserId)/detail(解析对象)/occurredAt；detail 损坏行回落空对象（不 500）。 */
    private static Map<String, Object> auditDto(ParentalAuditEvent event) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("id", event.getId());
        out.put("childUserId", event.getChildUserId());
        out.put("actorUserId", event.getActorUserId());
        out.put("action", event.getAction());
        out.put("detail", parseDetail(event.getDetailJson()));
        out.put("occurredAt", event.getOccurredAt() == null ? null : event.getOccurredAt().toString());
        return out;
    }

    @SuppressWarnings("unchecked")
    private static Object parseDetail(String detailJson) {
        if (detailJson == null || detailJson.isBlank()) {
            return Map.of();
        }
        try {
            return JSON.convertValue(JSON.readTree(detailJson), Map.class);
        } catch (Exception failure) {
            return Map.of();
        }
    }

    /** 可选查询日期（ISO）；非法格式 422（requireQueryDate 同口径，缺省 null）。 */
    private static LocalDate optionalQueryDate(HttpExchange e, String name) {
        String raw = e.request().queryParams().get(name);
        if (raw == null || raw.isBlank()) {
            return null;
        }
        try {
            return LocalDate.parse(raw.trim());
        } catch (DateTimeParseException failure) {
            throw ApiException.validation(name + " 须为 ISO 日期（yyyy-MM-dd）");
        }
    }

    private static String trimToNull(String raw) {
        if (raw == null) {
            return null;
        }
        String trimmed = raw.trim();
        return trimmed.isEmpty() ? null : trimmed;
    }
}
