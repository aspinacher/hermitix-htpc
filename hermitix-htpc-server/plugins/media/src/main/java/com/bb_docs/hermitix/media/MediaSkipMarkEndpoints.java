package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaSkipMarkMapper;
import com.bb_docs.hermitix.media.model.MediaItem;
import com.bb_docs.hermitix.media.model.MediaSkipMark;
import com.bb_docs.hermitix.media.net.MediaReply;
import com.bb_docs.hermitix.media.service.AuthFlow;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * MED-25 跳片头片尾（条目级标记，单位秒）。
 *
 * <p>「跳过」判定由客户端完成：有标记 → OSD 提示 + auto_skip（seek 到标记点）；
 * 无标记 → 降级「手动跳过点记忆」（每 Profile 每影片，客户端本地，见需求册 R3 §4.2 裁决说明）。
 * 服务端只存标记（intro_start/intro_end/outro_start/outro_end）。
 *
 * <p>PUT 语义：body 中**出现的键**才更新（null=清空该字段）；未出现的键保持原值。
 */
final class MediaSkipMarkEndpoints {

    private static final String[] FIELDS = { "intro_start", "intro_end", "outro_start", "outro_end" };

    private MediaSkipMarkEndpoints() {
    }

    static void register(Router router, MediaEndpoints.Ctx c) {
        Middleware guard = AuthFlow.guard(c.auth());
        router.get("/api/media/{id}/skip-mark", guard, e -> get(e, c));
        router.put("/api/media/{id}/skip-mark", guard, e -> put(e, c));
        router.delete("/api/media/{id}/skip-mark", guard, e -> remove(e, c));
    }

    /** 标记查询（未设置 → 200 全 null 平铺对象；条目不存在 → 404）。 */
    private static void get(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        if (PlayerSupport.findItem(e, c, id) == null) {
            return;
        }
        MediaReply.json(e.response(), shape(id, c.data().mapper(MediaSkipMarkMapper.class).findByItem(id)));
    }

    /** 标记设置（upsert；校验：非负、start<end、不得超过已知片长；归属者/admin）。 */
    private static void put(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        MediaItem item = PlayerSupport.requireWritable(e, c, id);
        if (item == null) {
            return;
        }
        Map<String, Object> body = PlayerSupport.readJson(e);
        MediaSkipMarkMapper mapper = c.data().mapper(MediaSkipMarkMapper.class);
        MediaSkipMark current = mapper.findByItem(id);
        Integer introStart = current == null ? null : current.getIntroStart();
        Integer introEnd = current == null ? null : current.getIntroEnd();
        Integer outroStart = current == null ? null : current.getOutroStart();
        Integer outroEnd = current == null ? null : current.getOutroEnd();
        for (String field : FIELDS) {
            if (!body.containsKey(field)) {
                continue; // 未出现的键保持原值
            }
            Object raw = body.get(field); // 显式 null = 清空该字段
            Integer value = raw == null ? null : PlayerSupport.integer(raw);
            if (raw != null && value == null) {
                MediaReply.badRequest(e.response(), field + " 须为整数秒");
                return;
            }
            if (value != null && value < 0) {
                MediaReply.badRequest(e.response(), field + " 不能为负");
                return;
            }
            switch (field) {
                case "intro_start" -> introStart = value;
                case "intro_end" -> introEnd = value;
                case "outro_start" -> outroStart = value;
                case "outro_end" -> outroEnd = value;
                default -> { }
            }
        }
        String pairError = validatePair("intro", introStart, introEnd);
        if (pairError == null) {
            pairError = validatePair("outro", outroStart, outroEnd);
        }
        if (pairError == null) {
            pairError = validateDuration(id, item, introStart, introEnd, outroStart, outroEnd);
        }
        if (pairError != null) {
            MediaReply.badRequest(e.response(), pairError);
            return;
        }
        MediaSkipMark mark = new MediaSkipMark();
        mark.setItemId(id);
        mark.setIntroStart(introStart);
        mark.setIntroEnd(introEnd);
        mark.setOutroStart(outroStart);
        mark.setOutroEnd(outroEnd);
        mapper.upsert(mark);
        MediaReply.json(e.response(), shape(id, mapper.findByItem(id)));
    }

    /** 标记删除（幂等：未设置也 204；条目不存在 404）。 */
    private static void remove(HttpExchange e, MediaEndpoints.Ctx c) {
        String id = e.request().pathVar("id");
        if (PlayerSupport.requireWritable(e, c, id) == null) {
            return;
        }
        c.data().mapper(MediaSkipMarkMapper.class).deleteByItem(id);
        MediaReply.noContent(e.response());
    }

    /** 平铺响应形状（未设置字段为 null；与实体平铺契约一致）。 */
    private static Map<String, Object> shape(String itemId, MediaSkipMark mark) {
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("item_id", itemId);
        out.put("intro_start", mark == null ? null : mark.getIntroStart());
        out.put("intro_end", mark == null ? null : mark.getIntroEnd());
        out.put("outro_start", mark == null ? null : mark.getOutroStart());
        out.put("outro_end", mark == null ? null : mark.getOutroEnd());
        out.put("updated_at", mark == null ? null : mark.getUpdatedAt());
        return out;
    }

    /** 区间校验：两端都在时 start 必须 < end；单端缺失不校验（允许只记起点）。 */
    private static String validatePair(String label, Integer start, Integer end) {
        if (start != null && end != null && start >= end) {
            return label + "_start 须小于 " + label + "_end";
        }
        return null;
    }

    /** 片长校验：条目已知时长（duration 秒）时标记不得超过它；duration 未知不校验（禁猜）。 */
    private static String validateDuration(String itemId, MediaItem item,
                                           Integer introStart, Integer introEnd,
                                           Integer outroStart, Integer outroEnd) {
        if (item.getDuration() == null) {
            return null;
        }
        for (Integer value : new Integer[]{ introStart, introEnd, outroStart, outroEnd }) {
            if (value != null && value > item.getDuration()) {
                return "标记秒数不得超过片长（duration=" + item.getDuration() + "s）";
            }
        }
        return null;
    }
}