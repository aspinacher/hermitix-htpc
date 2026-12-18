package com.bb_docs.hermitix.docs;

import com.bb_docs.hermitix.docs.mapper.DocMapper;
import com.bb_docs.hermitix.docs.model.DocItem;
import com.bb_docs.hermitix.docs.service.DocsConfig;
import com.bb_docs.hermitix.docs.service.DocsGuard;
import com.bb_docs.hermitix.docs.service.DocsStorage;
import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.spi.DataAccess;
import org.flywaydb.core.api.output.MigrateResult;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import javax.sql.DataSource;
import java.lang.reflect.Proxy;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.function.Supplier;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * 第298轮·seed-3y D1：docs q 检索规模化失效回归（修复=LIKE 优先 + MATCH 回落）。
 *
 * 缺陷实证（dev01 600 篇在体，2026-12-18，探针=.localdata/docs-d1-fix/）：
 * - q=SEED-Doc-07（在体标题）limit=500 → n=500 全噪声、pos(exact)=-1（缺陷报告的 q=SEED-Doc-007
 *   为 3 位补位标题——600 篇态下不存在：种子 pad(2) 产 SEED-Doc-01..99/100..600；本测试按在体真实形态）；
 * - q=SEED-Doc-600 → pos=18、q=SEED-Doc-123 类中段标题 → pos=478（精确项被 MATCH 噪声压到尾部）；
 * - q=Modest → 混入不相关 "The Art of War (Sun Tzu)"。
 * 机制：ngram MATCH boolean 噪声命中 601/602 篇，ORDER BY created_at DESC LIMIT 截断精确项。
 *
 * 测试面（MATCH 为 MySQL 专属，H2 无该语法——回落决策以桩 mapper 在端点层断言；
 * MATCH 段本身源码级实证，dev01 部署后复核）：
 * A. H2 真实库大集合 LIKE 段（判据①：精确子串必命中；判据③：空 q 列表不变）；
 * B. 端点桩 mapper（mysqlFulltext=true）：判据②——精确命中 → MATCH 段零触发（噪声不可能混入
 *    精确结果集）；无精确命中 → MATCH 回落（保留 EN-1）+ 参数契约；空 q → 零触 MATCH；
 *    qLike 转义契约（轮233：q=% 曾匹配全部文档）；
 * C. 端点 H2 真实库 + mysqlFulltext=true：两段真实 SQL 精确命中/空 q 列表（H2 下第 2 段不可达
 *    ——若路由误触发，缺 MATCH 语法的报错会暴露误路由）。
 */
class DocsSearchScaleTest {

    private static final int SET_SIZE = 120;

    private DocsH2DataAccess data;
    private DocMapper docs;
    private DocsTestRouter routerFulltext; // mysqlFulltext=true（两段路由）
    private DocsTestRouter routerLikeOnly; // mysqlFulltext=false（H2 兜底路径回归）
    private final Map<String, String> idsByTitle = new LinkedHashMap<>();

    record Inv(int status, Object body) {
    }

    @BeforeEach
    void setUp() {
        data = DocsH2DataAccess.start();
        data.migrate(List.of(DocsH2DataAccess.MIGRATION_LOCATION), DocsH2DataAccess.HISTORY_TABLE);
        data.registerMappers(com.bb_docs.hermitix.docs.mapper.DocsMappers.all());
        docs = data.mapper(DocMapper.class);
        // 120 篇仿 dev01 种子形态（pad(2)：SEED-Doc-01..99 + SEED-Doc-100..120），
        // createdAt 严格递增——SEED-Doc-07 为第 7 老（dev01 噪声 + created_at DESC LIMIT 场景下被截断）。
        LocalDateTime base = LocalDateTime.of(2026, 1, 1, 0, 0);
        for (int i = 0; i < SET_SIZE; i++) {
            String title = "SEED-Doc-" + String.format("%02d", i + 1);
            String content = (i == SET_SIZE - 1) ? "unique-keyword-xyz 内容正文" : null;
            idsByTitle.put(title, seedDoc("u1", title, content, base.plusMinutes(i)));
        }
        routerFulltext = routerWithFulltext(true);
        routerLikeOnly = routerWithFulltext(false);
    }

    private String seedDoc(String userId, String title, String content, LocalDateTime createdAt) {
        DocItem d = new DocItem();
        d.setId(UUID.randomUUID().toString());
        d.setUserId(userId);
        d.setTitle(title);
        d.setFormat("md");
        d.setObjectKey("docs/" + userId + "/" + UUID.randomUUID() + ".md");
        d.setFileSize(content == null ? 4096L : (long) content.length());
        d.setContentText(content);
        d.setCreatedAt(createdAt);
        docs.insert(d);
        return d.getId();
    }

    private DocsTestRouter routerWithFulltext(boolean mysqlFulltext) {
        DocsTestRouter router = new DocsTestRouter();
        DocsEndpoints.register(router, new DocsEndpoints.Ctx(data, DocsConfig.empty(),
                DocsStorage.degraded(DocsConfig.empty()), new DocsTestAuthService(), mysqlFulltext, null, null));
        return router;
    }

    // ---------- A. H2 真实库：LIKE 段大集合（修复后主段 SQL） ----------

    @Test
    @DisplayName("A1 判据①：120 篇大集合精确子串必命中（dev01 缺陷：limit=500 仍 pos=-1）")
    void exactSubstringHitInLargeSet() {
        // dev01 实况失败 q（在体标题）：SEED-Doc-07 第 7 老，噪声 + created_at DESC LIMIT 下被截断
        List<DocItem> hits = docs.searchVisible("u1", "SEED-Doc-07", null, 500, 0);
        assertEquals(1, hits.size(), "LIKE 段应只含精确一项: " + titlesOf(hits));
        assertEquals(idsByTitle.get("SEED-Doc-07"), hits.get(0).getId());
        // 小 limit 亦不丢（缺陷曾 limit=500 仍 miss → 去噪声后任意 limit≥1 必中）
        assertEquals(idsByTitle.get("SEED-Doc-07"), docs.searchVisible("u1", "SEED-Doc-07", null, 1, 0).get(0).getId());
        // 中段标题（非最老/最新）
        assertEquals(List.of(idsByTitle.get("SEED-Doc-42")), idsOf(docs.searchVisible("u1", "SEED-Doc-42", null, 500, 0)));
    }

    @Test
    @DisplayName("A2：MD 内容子串命中（标题不含 q）")
    void contentSubstringHit() {
        List<DocItem> hits = docs.searchVisible("u1", "unique-keyword-xyz", null, 500, 0);
        assertEquals(1, hits.size());
        assertEquals(idsByTitle.get("SEED-Doc-120"), hits.get(0).getId(), "内容命中最新篇");
    }

    @Test
    @DisplayName("A3 判据③：空 q 列表不变——全量返回、created_at DESC（最新在前最老在尾）")
    void emptyQListingUnchanged() {
        List<DocItem> all = docs.searchVisible("u1", null, null, 500, 0);
        assertEquals(SET_SIZE, all.size());
        assertEquals("SEED-Doc-120", all.get(0).getTitle(), "最新在前");
        assertEquals("SEED-Doc-01", all.get(SET_SIZE - 1).getTitle(), "最老在尾（dev01 噪声下该位被截断）");
        // 请求者作用域不变（SEC 缺口1 回归）
        assertEquals(0, docs.searchVisible("u2", null, null, 500, 0).size());
        assertEquals(0, docs.searchVisible("u2", "SEED-Doc-07", null, 500, 0).size());
    }

    // ---------- B. 端点层路由决策（桩 mapper，mysqlFulltext=true） ----------

    record StubCall(String method, List<Object> args) {
    }

    private final List<StubCall> stubCalls = new ArrayList<>();
    private List<DocItem> likeStageResult = List.of();
    private List<DocItem> matchStageResult = List.of();

    private DocsTestRouter fulltextStubRouter() {
        DocMapper stub = (DocMapper) Proxy.newProxyInstance(DocMapper.class.getClassLoader(),
                new Class<?>[]{DocMapper.class}, (proxy, method, args) -> {
                    // Arrays.asList 允许 null 元素（无 tag 时 tagFilter=null）——List.of 会 NPE
                    stubCalls.add(new StubCall(method.getName(), args == null ? List.of() : java.util.Arrays.asList(args)));
                    return switch (method.getName()) {
                        case "searchVisible" -> likeStageResult;
                        case "searchFulltextVisible" -> matchStageResult;
                        default -> throw new UnsupportedOperationException("stub 未接线: " + method.getName());
                    };
                });
        DataAccess stubData = new DataAccess() {
            @Override public void registerMappers(Collection<Class<?>> mapperClasses) { }
            @Override public void assertMappersRegistered(Collection<Class<?>> declaredMappers) { }
            @Override public MigrateResult migrate(Collection<String> locations, String historyTable) { throw new UnsupportedOperationException(); }
            @Override public DataSource dataSource() { throw new UnsupportedOperationException(); }
            @SuppressWarnings("unchecked")
            @Override public <T> T mapper(Class<T> mapperType) {
                if (mapperType == DocMapper.class) return (T) stub;
                throw new UnsupportedOperationException("stub mapper: " + mapperType.getName());
            }
            @Override public void inTx(Runnable body) { throw new UnsupportedOperationException(); }
            @Override public <T> T inTxReturning(Supplier<T> body) { throw new UnsupportedOperationException(); }
            @Override public void close() { }
        };
        DocsTestRouter router = new DocsTestRouter();
        DocsEndpoints.register(router, new DocsEndpoints.Ctx(stubData, DocsConfig.empty(),
                DocsStorage.degraded(DocsConfig.empty()), new DocsTestAuthService(), true, null, null));
        return router;
    }

    @Test
    @DisplayName("B1 判据②：精确命中 → MATCH 段零触发（噪声不可能混入精确结果集）")
    void exactHitNeverConsultsMatchStage() throws Exception {
        likeStageResult = List.of(stubDoc("doc-exact", "A Modest Proposal (Jonathan Swift)"));
        matchStageResult = List.of(stubDoc("doc-noise", "The Art of War (Sun Tzu)")); // 若 MATCH 段触发即带入噪声——不得被调用
        stubCalls.clear();
        Inv inv = invoke(fulltextStubRouter(), "u1", "limit=100&q=Modest");
        List<DocItem> items = itemsOf(inv);
        assertEquals(1, items.size(), "精确结果集应只含精确项: " + titlesOf(items));
        assertEquals("doc-exact", items.get(0).getId());
        assertEquals(0, callsTo("searchFulltextVisible"), "MATCH 段不得触发: " + stubCalls);
        assertEquals(1, callsTo("searchVisible"));
    }

    @Test
    @DisplayName("B2：无精确命中 → MATCH 回落（保留 EN-1 模糊）+ 参数契约（MATCH 原值/LIKE 转义值）")
    void noExactMatchFallsBackToMatchStage() throws Exception {
        likeStageResult = List.of();
        matchStageResult = List.of(stubDoc("doc-fuzzy", "模糊命中"));
        stubCalls.clear();
        Inv inv = invoke(fulltextStubRouter(), "u1", "limit=100&q=Moest");
        assertEquals(List.of("doc-fuzzy"), idsOf(itemsOf(inv)));
        StubCall like = onlyCall("searchVisible");
        assertEquals("u1", like.args().get(0));
        assertEquals("Moest", like.args().get(1), "LIKE 段收转义值");
        assertNull(like.args().get(2), "无 tag → null");
        assertEquals(100, like.args().get(3));
        assertEquals(0, like.args().get(4));
        // searchFulltextVisible 六参：(userId, q原值, qLike转义值, tag, limit, offset)——比 searchVisible 多 qLike 支
        StubCall match = onlyCall("searchFulltextVisible");
        assertEquals("u1", match.args().get(0));
        assertEquals("Moest", match.args().get(1), "MATCH 段收原值（轮234 两套语义）");
        assertEquals("Moest", match.args().get(2), "LIKE 回落支收转义值");
        assertNull(match.args().get(3), "无 tag → null");
        assertEquals(100, match.args().get(4));
        assertEquals(0, match.args().get(5));
    }

    @Test
    @DisplayName("B3：qLike 通配符转义契约（轮233：q=% 曾匹配全部文档）")
    void wildcardEscapingContract() throws Exception {
        likeStageResult = List.of();
        matchStageResult = List.of();
        stubCalls.clear();
        Inv inv = invoke(fulltextStubRouter(), "u1", "limit=50&q=" + enc("50%_off#"));
        assertEquals(200, inv.status());
        assertEquals("50#%#_off##", onlyCall("searchVisible").args().get(1), "LIKE 段收转义值");
        StubCall match = onlyCall("searchFulltextVisible");
        assertEquals("50%_off#", match.args().get(1), "MATCH 段收原值");
        assertEquals("50#%#_off##", match.args().get(2));
    }

    @Test
    @DisplayName("B4 判据③：空 q → 列表直走，MATCH 段零触及")
    void emptyQNeverTouchesMatchStage() throws Exception {
        likeStageResult = List.of(stubDoc("doc-1", "t1"));
        matchStageResult = List.of(stubDoc("doc-noise", "噪声"));
        stubCalls.clear();
        Inv inv = invoke(fulltextStubRouter(), "u1", "limit=100");
        assertEquals(List.of("doc-1"), idsOf(itemsOf(inv)));
        assertEquals(0, callsTo("searchFulltextVisible"), "空 q 不得触 MATCH 段: " + stubCalls);
        assertNull(onlyCall("searchVisible").args().get(1), "空 q → q=null（列表语义）");
    }

    // ---------- C. 端点 H2 真实库 + mysqlFulltext=true：两段真实 SQL ----------

    @Test
    @DisplayName("C1：fulltext 模式端点精确命中——两段真实 SQL（第 2 段误触发会因 H2 缺 MATCH 语法暴露）")
    void fulltextModeEndpointExactHit() throws Exception {
        Inv inv = invoke(routerFulltext, "u1", "limit=500&q=SEED-Doc-07");
        List<DocItem> items = itemsOf(inv);
        assertEquals(1, items.size(), "精确结果集应只含精确项: " + titlesOf(items));
        assertEquals(idsByTitle.get("SEED-Doc-07"), items.get(0).getId());
        // LIKE-only 路径同构（H2 兜底路径零回归）
        assertEquals(1, itemsOf(invoke(routerLikeOnly, "u1", "limit=500&q=SEED-Doc-07")).size());
    }

    @Test
    @DisplayName("C2：fulltext 模式空 q 列表不变（判据③端点层）")
    void fulltextModeEndpointEmptyQ() throws Exception {
        List<DocItem> items = itemsOf(invoke(routerFulltext, "u1", "limit=500"));
        assertEquals(SET_SIZE, items.size());
        assertEquals("SEED-Doc-120", items.get(0).getTitle());
    }

    // ---------- 工具 ----------

    private Inv invoke(DocsTestRouter router, String userId, String query) throws Exception {
        DocsTestRouter.Route route = router.route("GET", "/api/docs");
        assertNotNull(route, "路由未注册: GET /api/docs");
        DocsTestExchange ex = new DocsTestExchange("GET", "/api/docs", query, Map.of(), null);
        if (userId != null) {
            ex.attr(DocsGuard.PRINCIPAL_ATTR, DocsTestAuthService.principalOf(userId));
        }
        try {
            route.handler().handle(ex);
        } catch (ApiException failure) {
            return new Inv(failure.httpStatus(), failure.getMessage());
        }
        DocsTestExchange.CapturedResponse res = (DocsTestExchange.CapturedResponse) ex.response();
        return new Inv(res.status(), res.body());
    }

    @SuppressWarnings("unchecked")
    private List<DocItem> itemsOf(Inv inv) {
        assertEquals(200, inv.status(), "HTTP 状态应为 200: " + inv.body());
        Map<String, Object> body = (Map<String, Object>) inv.body();
        assertNotNull(body, "200 响应应有信封 data");
        return (List<DocItem>) body.get("items");
    }

    private static DocItem stubDoc(String id, String title) {
        DocItem d = new DocItem();
        d.setId(id);
        d.setUserId("u1");
        d.setTitle(title);
        d.setFormat("md");
        d.setObjectKey("docs/u1/" + id + ".md");
        d.setFileSize(10L);
        d.setContentText("content-" + id);
        d.setCreatedAt(LocalDateTime.now());
        return d;
    }

    private long callsTo(String method) {
        return stubCalls.stream().filter(call -> call.method().equals(method)).count();
    }

    private StubCall onlyCall(String method) {
        List<StubCall> matched = stubCalls.stream().filter(call -> call.method().equals(method)).toList();
        assertEquals(1, matched.size(), "应恰被调用一次: " + method + " calls=" + stubCalls);
        return matched.get(0);
    }

    private static List<String> idsOf(List<DocItem> items) {
        return items.stream().map(DocItem::getId).toList();
    }

    private static List<String> titlesOf(List<DocItem> items) {
        return items.stream().map(DocItem::getTitle).toList();
    }

    private static String enc(String raw) {
        return java.net.URLEncoder.encode(raw, java.nio.charset.StandardCharsets.UTF_8);
    }
}
