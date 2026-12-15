package com.bb_docs.hermitix.book.service;

import java.util.Locale;
import java.util.Set;
import java.util.TreeSet;

/**
 * BOO-21 有声书准入面：音频格式白名单（mp3/m4a/m4b）+ 扩展名声明/字节内容双嗅探 + 内容类型。
 *
 * <p>口径：有声书格式不在 BOO-11 电子书渲染白名单（epub/pdf/cbz/txt/html/md，见 BookFormats）内，
 * 由 BOO-21 有声书播放独立准入（需求文档卷R3b：Should/P1/M5，SC-10 步 8「切到听有声书」；
 * SC-10 验收「章节末尾位置一致」依赖本准入面 + 章节结构端点）。两白名单互不隶属：
 * 本类不改 BookFormats（boo-p1 批冻结文件），双判粒度对齐其「内容族」口径：
 * <ul>
 *   <li>mp3 族：ID3v2 标签（"ID3"）或 MPEG 帧同步（0xFFEx）；</li>
 *   <li>mp4 族（m4a/m4b 容器）：字节序 4..8 = "ftyp"（ISO BMFF）；不细分 major brand
 *       ——m4a/m4b/普通 mp4 的边界属品牌细节，视频 mp4 归 media 域承载，此处只认音频容器族；</li>
 *   <li>声明 vs 嗅探：声明 mp3 必须实测 mp3 族、声明 m4a/m4b 必须实测 mp4 族，否则 422；
 *       音频族无文本族宽容面（书本内容嗅探结果一律不过音频准入）。</li>
 * </ul>
 *
 * <p>播放字节通道零新增端点：/read presign 直链（audio 标签不受 CORS 限制）与
 * /content 同源转发（内容类型经本类映射）。播放位置进度复用 book_progress.position
 * 不透明串（时间轴秒数，T-BOO-01 口径），零 schema 变更（契约测试见 BookAudioProgressSemanticsTest）。
 */
public final class BookAudioFormats {

    /** 上传白名单（BOO-21：章节有声书 m4b + 普通音频 mp3/m4a）。 */
    public static final Set<String> WHITELIST = Set.of("mp3", "m4a", "m4b");

    /** 嗅探结果常量：mp3 族 / mp4 族（unknown 复用 BookFormats.SNIFF_UNKNOWN）。 */
    public static final String SNIFF_MP3 = "mp3";
    public static final String SNIFF_MP4 = "mp4";

    private BookAudioFormats() {
    }

    /** 是否音频白名单格式（入参需已归一）。 */
    public static boolean isAudio(String format) {
        return format != null && WHITELIST.contains(format);
    }

    /** 扩展名归一（trim+小写）；音频白名单外返回 null（调用方回落 BookFormats）。 */
    public static String normalize(String v) {
        if (v == null) {
            return null;
        }
        String s = v.trim().toLowerCase(Locale.ROOT);
        return WHITELIST.contains(s) ? s : null;
    }

    /**
     * 上传 400 提示的合并准入文本（电子书六格式 + 音频三格式，稳定排序）——
     * BOO-11 与 BOO-21 共用一条准入面提示，避免「声明格式被拒但提示未列出」。
     */
    public static String acceptanceText() {
        TreeSet<String> all = new TreeSet<>();
        all.addAll(BookFormats.WHITELIST);
        all.addAll(WHITELIST);
        return String.join(", ", all);
    }

    /** 字节内容嗅探：mp3 族（ID3/帧同步）/ mp4 族（ftyp）/ 其余 unknown。 */
    public static String sniff(byte[] body) {
        if (body == null || body.length < 12) {
            return BookFormats.SNIFF_UNKNOWN;
        }
        if (body[0] == 'I' && body[1] == 'D' && body[2] == '3') {
            return SNIFF_MP3;
        }
        if ((body[0] & 0xFF) == 0xFF && (body[1] & 0xE0) == 0xE0) {
            return SNIFF_MP3; // MPEG 音频帧同步位（全 1 前 11 位）
        }
        if (body[4] == 'f' && body[5] == 't' && body[6] == 'y' && body[7] == 'p') {
            return SNIFF_MP4;
        }
        return BookFormats.SNIFF_UNKNOWN;
    }

    /**
     * 双判一致性：声明 mp3 ↔ mp3 族；声明 m4a/m4b ↔ mp4 族。
     * 音频族两侧严格——无文本族宽容面（书本内容嗅探结果一律不过音频准入）。
     */
    public static boolean consistent(String format, String sniffed) {
        return switch (sniffed) {
            case SNIFF_MP3 -> "mp3".equals(format);
            case SNIFF_MP4 -> "m4a".equals(format) || "m4b".equals(format);
            default -> false;
        };
    }

    /** 音频格式内容类型（白名单外 → octet-stream；电子书类型归 BookFormats 承载）。 */
    public static String contentTypeFor(String format) {
        if (format == null) {
            return "application/octet-stream";
        }
        return switch (format) {
            case "mp3" -> "audio/mpeg";
            // m4b 无广泛认可的官方 subtype，统一 audio/mp4（浏览器 <audio> 可播）
            case "m4a", "m4b" -> "audio/mp4";
            default -> "application/octet-stream";
        };
    }
}
