package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaItemMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.fasterxml.jackson.databind.JsonNode;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/**
 * COM-04 全局搜索 video 域数据面：GET /api/media 增补 q 文本检索（title_raw/object_key LIKE，ESCAPE '#'）。
 *
 * <p>口径：q 命名/trim/空白=全量对齐 music/books/docs/vision 各域 list 端点 q 形态（实读 2026-12-16）；
 * LIKE 转义采 docs 轮233/vision 轮192 同款（# 为 ESCAPE 字符）；权限=对齐 listMedia 现状
 * （guard 鉴权 + 现有行集——media_item 无用户行过滤，家庭共享媒体库口径，见回报披露）。
 * 响应信封=media 契约平铺 {page,size,total,items}（MediaReply raw 直出，04 §2.1 冻结）。
 */
class MediaSearchTest {

    private static MediaItem item(String id, String userId, String titleRaw, String objectKey) {
        MediaItem m = new MediaItem();
        m.setId(id);
        m.setUserId(userId);
        m.setObjectKey(objectKey);
        m.setTitleRaw(titleRaw);
        m.setFileSize(1024L);
        m.setCreatedAt(LocalDateTime.now());
        return m;
    }

    private static void seed(MediaPlayerTestFixture fx, MediaItem... items) {
        MediaItemMapper mapper = fx.data.mapper(MediaItemMapper.class);
        for (MediaItem m : items) {
            assertEquals(1, mapper.insert(m), "seed 插入 " + m.getId());
        }
    }

    private static MediaTestExchange get(MediaPlayerTestFixture fx, String query, Principal p) throws Exception {
        MediaTestRouter router = new MediaTestRouter();
        MediaEndpoints.register(router, fx.ctx);
        MediaTestExchange ex = fx.exchange("GET", "/api/media", null, query, null);
        if (p != null) {
            ex.withPrincipal(p);
        }
        router.dispatch(ex);
        return ex;
    }

    private static String enc(String s) {
        return java.net.URLEncoder.encode(s, StandardCharsets.UTF_8);
    }

    @Test
    @DisplayName("q 命中：title_raw 与 object_key 子串检索独立生效，total 正确")
    void qHitsTitleAndObjectKey() throws Exception {
        try (MediaPlayerTestFixture fx = MediaPlayerTestFixture.start()) {
            seed(fx,
                    item("m-title", "u1", "avatar 之路", "videos/a.mp4"),
                    item("m-key", "u1", "普通标题", "videos/avatar-final.mp4"),
                    item("m-other", "u1", "不相干影片", "videos/z.mp4"));
            MediaTestExchange ex = get(fx, "q=avatar", MediaPlayerTestFixture.principal("u1"));
            assertEquals(200, ex.captured().status());
            JsonNode body = fx.json(ex);
            assertEquals(2, body.get("total").asInt(), "title/object_key 各命中一条");
            List<String> ids = new ArrayList<>();
            body.get("items").forEach(n -> ids.add(n.get("id").asText()));
            assertTrue(ids.contains("m-title"), "title_raw 路径须命中");
            assertTrue(ids.contains("m-key"), "object_key 路径须独立命中");
            assertFalse(ids.contains("m-other"), "未命中条目不得混入");
        }
    }

    @Test
    @DisplayName("q 未命中：200 + items 空 + total=0（禁假数据）")
    void qMissReturnsEmpty() throws Exception {
        try (MediaPlayerTestFixture fx = MediaPlayerTestFixture.start()) {
            seed(fx, item("m1", "u1", "盗梦空间", "videos/inception.mp4"));
            MediaTestExchange ex = get(fx, "q=zzz-no-match", MediaPlayerTestFixture.principal("u1"));
            assertEquals(200, ex.captured().status());
            JsonNode body = fx.json(ex);
            assertEquals(0, body.get("total").asInt());
            assertEquals(0, body.get("items").size());
        }
    }

    @Test
    @DisplayName("空 q=全量：无 q/空白 q 回落既有 listRecent 全量路径（零回归）")
    void blankQFallsBackToFullList() throws Exception {
        try (MediaPlayerTestFixture fx = MediaPlayerTestFixture.start()) {
            seed(fx,
                    item("m1", "u1", "甲", "videos/1.mp4"),
                    item("m2", "u2", "乙", "videos/2.mp4"),
                    item("m3", "local", "丙", "videos/3.mp4"));
            MediaTestExchange none = get(fx, null, MediaPlayerTestFixture.principal("u1"));
            MediaTestExchange blank = get(fx, "q=%20%20", MediaPlayerTestFixture.principal("u1"));
            JsonNode noneBody = fx.json(none);
            JsonNode blankBody = fx.json(blank);
            assertEquals(3, noneBody.get("total").asInt(), "无 q=全量（现状基线）");
            assertEquals(3, noneBody.get("items").size());
            assertEquals(3, blankBody.get("total").asInt(), "空白 q 同全量");
        }
    }

    @Test
    @DisplayName("特殊字符转义：%/_/# 按字面量检索（docs 轮233/vision 轮192 同款，禁通配全匹配）")
    void wildcardCharactersAreEscaped() throws Exception {
        try (MediaPlayerTestFixture fx = MediaPlayerTestFixture.start()) {
            seed(fx,
                    item("m-pct", "u1", "完成度100%", "videos/pct.mp4"),
                    item("m-und", "u1", "under_score", "videos/und.mp4"),
                    item("m-hash", "u1", "话题#1", "videos/hash.mp4"),
                    item("m-plain", "u1", "plain-title", "videos/plain.mp4"));
            MediaTestExchange pct = get(fx, "q=%25", MediaPlayerTestFixture.principal("u1"));
            JsonNode pctBody = fx.json(pct);
            assertEquals(1, pctBody.get("total").asInt(), "q=% 只命中标题含字面 % 的一条（未转义将通配全匹配 4 条）");
            assertEquals("m-pct", pctBody.get("items").get(0).get("id").asText());
            MediaTestExchange und = get(fx, "q=_", MediaPlayerTestFixture.principal("u1"));
            JsonNode undBody = fx.json(und);
            assertEquals(1, undBody.get("total").asInt(), "q=_ 只命中标题含字面 _ 的一条（未转义将通配全匹配）");
            assertEquals("m-und", undBody.get("items").get(0).get("id").asText());
            MediaTestExchange hash = get(fx, "q=%23", MediaPlayerTestFixture.principal("u1"));
            assertEquals(1, fx.json(hash).get("total").asInt(), "q=# 只命中标题含字面 # 的一条（ESCAPE 字符自身双写转义）");
        }
    }

    @Test
    @DisplayName("用户可见性基线：q 检索行集=listMedia 现状（无用户行过滤；跨用户条目同集，不放大不缩小）")
    void visibilityBaselineUnchangedByQ() throws Exception {
        try (MediaPlayerTestFixture fx = MediaPlayerTestFixture.start()) {
            seed(fx,
                    item("m-u1", "u1", "家庭影院合集", "videos/1.mp4"),
                    item("m-u2", "u2", "家庭影院续篇", "videos/2.mp4"),
                    item("m-local", "local", "家庭影院前传", "videos/3.mp4"));
            MediaTestExchange base = get(fx, null, MediaPlayerTestFixture.principal("u1"));
            MediaTestExchange q = get(fx, "q=" + enc("家庭影院"), MediaPlayerTestFixture.principal("u2"));
            JsonNode baseBody = fx.json(base);
            JsonNode qBody = fx.json(q);
            assertEquals(3, baseBody.get("total").asInt(), "现状基线：无用户行过滤（全量）");
            assertEquals(3, qBody.get("total").asInt(), "q 检索与现状同集——权限对齐 listMedia 现状（guard 鉴权+现有行集）");
            assertEquals(3, qBody.get("items").size());
        }
    }

    @Test
    @DisplayName("分页与 limit 别名：q 路径 total=命中数；page/size 与 limit 参数生效")
    void paginationAndLimitAliasWithQ() throws Exception {
        try (MediaPlayerTestFixture fx = MediaPlayerTestFixture.start()) {
            for (int i = 1; i <= 5; i++) {
                seed(fx, item("m" + i, "u1", "剧集第" + i + "集", "videos/ep" + i + ".mp4"));
            }
            MediaTestExchange p2 = get(fx, "q=" + enc("剧集") + "&page=2&size=2",
                    MediaPlayerTestFixture.principal("u1"));
            JsonNode p2Body = fx.json(p2);
            assertEquals(5, p2Body.get("total").asInt(), "total=命中全量非分页后数量");
            assertEquals(2, p2Body.get("items").size());
            assertEquals(2, p2Body.get("page").asInt());
            MediaTestExchange lim = get(fx, "q=" + enc("剧集") + "&limit=3",
                    MediaPlayerTestFixture.principal("u1"));
            JsonNode limBody = fx.json(lim);
            assertEquals(3, limBody.get("items").size(), "limit 别名（前端扇出 SEARCH_LIMIT 口径）生效");
            assertEquals(5, limBody.get("total").asInt());
        }
    }

    @Test
    @DisplayName("q 优先于 facet：q 存在时走全局检索分支（facet 不参与 q 检索——现状契约注记）")
    void qTakesPrecedenceOverFacets() throws Exception {
        try (MediaPlayerTestFixture fx = MediaPlayerTestFixture.start()) {
            seed(fx,
                    item("m-1", "u1", "某影片", "videos/1.mp4"),
                    item("m-2", "u1", "某影片", "videos/2.mp4"));
            // library_id 指向不存在的库（findById=null → 无锁门禁）；q 分支优先 → 跨库全命中
            MediaTestExchange ex = get(fx, "q=" + enc("某影片") + "&library_id=lib-none",
                    MediaPlayerTestFixture.principal("u1"));
            assertEquals(200, ex.captured().status());
            assertEquals(2, fx.json(ex).get("total").asInt(), "q 分支优先（facet 不参与 q 检索——现状契约）");
        }
    }
}
