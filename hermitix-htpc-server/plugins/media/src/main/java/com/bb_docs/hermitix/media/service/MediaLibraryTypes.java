package com.bb_docs.hermitix.media.service;

import java.util.Locale;

/**
 * 媒体库类型口径（㊼轮 · Q-P17a-1）。
 *
 * <p>事实基线：`media_library.type` 列**早已存在**（V1 迁移 `VARCHAR(50) NULL`），但此前
 * **取值完全未约束**（建库时任意字符串直写，服务端不校验也不消费）→ 本类给出**唯一口径**：
 *
 * <ul>
 *   <li>`movie` = 电影库；`tv` = 剧集库（与 TMDB 媒体类型同名 → 零歧义）；</li>
 *   <li>**新建**库：type 空 → 默认 `movie`（明确口径，禁存 null）；非法值 → **显式失败**
 *       （由调用方转 400，不静默接受未知类型）；</li>
 *   <li>**既有**库：type 可能是历史任意值 → **null 容忍**（不崩、不迁移、不改既有行）。
 * </ul>
 *
 * <p>说明：按 type 分流刮削（movie → `/search/movie`，tv → `/search/tv`）与 season/episode
 * 抽取属 **Q-P17a-2**，依赖 TMDB 结果字段形态的权威核实（外部核验受阻）→ 本轮**不落**。
 */
public final class MediaLibraryTypes {

    /** 媒体库类型。 */
    public enum Type {
        /** 电影库。 */
        MOVIE("movie"),
        /** 剧集库。 */
        TV("tv");

        private final String key;

        Type(String key) {
            this.key = key;
        }

        /** 类型键（与 TMDB 媒体类型同名）。 */
        public String key() {
            return key;
        }
    }

    /** 新建库时 type 为空 → 默认值（电影）。 */
    public static final String DEFAULT_TYPE = Type.MOVIE.key();

    private MediaLibraryTypes() {
    }

    /**
     * 解析类型（严格）：命中返回类型；空 → 默认电影；非法 → 抛异常（供调用方转 400）。
     */
    public static Type parse(String raw) {
        String value = raw == null ? "" : raw.trim().toLowerCase(Locale.ROOT);
        if (value.isEmpty()) {
            return Type.MOVIE;
        }
        for (Type type : Type.values()) {
            if (type.key.equals(value)) {
                return type;
            }
        }
        throw new IllegalArgumentException("未知媒体库类型: " + raw + "（可用: movie|tv）");
    }

    /**
     * 解析类型（宽容）：既有库 type 可能是历史任意值 → 命中返回类型，未命中/空返回 {@code null}
     * （**不崩、不迁移**；调用方按现状兜底）。
     */
    public static Type parseOrNull(String raw) {
        String value = raw == null ? "" : raw.trim().toLowerCase(Locale.ROOT);
        if (value.isEmpty()) {
            return null;
        }
        for (Type type : Type.values()) {
            if (type.key.equals(value)) {
                return type;
            }
        }
        return null;
    }
}
