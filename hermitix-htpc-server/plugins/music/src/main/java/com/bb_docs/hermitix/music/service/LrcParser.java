package com.bb_docs.hermitix.music.service;

import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.Charset;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;

/**
 * MUS-15 歌词同步 · LRC 解析/校验（纯函数，可单测；模式对齐 media SubtitleConverter）。
 *
 * <p>口径与客户端 hermitix-music player.rs parse_lrc 族一致（双轨同源纪律）：
 * <ul>
 *   <li>时间标签 {@code [mm:ss]} / {@code [mm:ss.x]} / {@code [mm:ss.xx]} / {@code [mm:ss.xxx]}：
 *       秒段 ≤2 位且 &lt;60；小数位截断/补足到 3 位（".5"→500、".50"→500、".5678"→567）；
 *       元数据标签（含冒号非时间形态：ti/ar/al/by/re/offset/la...）与非法标签返回 null；</li>
 *   <li>一行多时间标签共享文本；乱序行按 timeMs 稳定排序（同刻保持文件序）；</li>
 *   <li>读取（{@link #parse}）宽容：非法/空行静默跳过，不抛错（旧/脏数据仍可读，客户端同纪律）；</li>
 *   <li>写入（{@link #validate}）严格：无有效时间轴 / 非法行首标签 / 无标签文本行 → IllegalArgumentException（带行号）；</li>
 *   <li>解码 UTF-8 严格优先，失败回落 GBK（中文歌词常见旧编码）；双双失败显式报错（禁猜测）。</li>
 * </ul>
 *
 * <p>偏移口径：LRC 内 {@code [offset:]} 视为元数据忽略（客户端 parse_lrc 同口径）；校准偏移由 offset_ms 列承载，
 * 同步判定=客户端 position_ms - offset_ms（active_lrc_index），服务端不折入 timeMs。
 */
public final class LrcParser {

    /** 歌词格式闭集（与 music_track_lyric.format 列同口径）。 */
    public static final String FORMAT_LRC = "lrc";
    public static final String FORMAT_PLAIN = "plain";

    /** 歌词内联内容上限（UTF-8 字节）：256 KiB（单曲歌词典型 <50KB；超限端点层 413）。 */
    public static final int MAX_CONTENT_BYTES = 256 * 1024;

    /** 校准偏移范围（毫秒，±1 小时）：超限端点层 400（客户端 active_lrc_index 已饱和兜底，此为入口护栏）。 */
    public static final long MAX_OFFSET_MS = 3_600_000L;

    /** 歌词行（timeMs=行起始毫秒；text 原样保留，含行内残留的方括号/尖括号——禁解析语义，与客户端 LrcLine 同）。 */
    public record Line(long timeMs, String text) {
    }

    private LrcParser() {
    }

    /** 歌词字节解码：UTF-8 严格优先，失败回落 GBK；均失败抛 IllegalArgumentException（同 media SubtitleConverter.decode 口径）。 */
    public static String decode(byte[] bytes) {
        if (bytes == null || bytes.length == 0) {
            return "";
        }
        try {
            return StandardCharsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(bytes)).toString();
        } catch (CharacterCodingException first) {
            try {
                return Charset.forName("GBK").newDecoder()
                        .onMalformedInput(CodingErrorAction.REPORT)
                        .onUnmappableCharacter(CodingErrorAction.REPORT)
                        .decode(ByteBuffer.wrap(bytes)).toString();
            } catch (CharacterCodingException second) {
                throw new IllegalArgumentException("歌词内容编码无法识别（仅支持 UTF-8 / GBK）", second);
            }
        }
    }

    /**
     * 单时间标签 {@code [mm:ss.xx]} → 毫秒；元数据/非法标签/溢出 → null。
     * 客户端 parse_lrc_timestamp 同语义：秒段 ≤2 位且 <60；小数位截断/补足 3 位；折算溢出按非法。
     */
    public static Long parseTimestamp(String tag) {
        if (tag == null || tag.length() < 2 || !tag.startsWith("[") || !tag.endsWith("]")) {
            return null;
        }
        String inner = tag.substring(1, tag.length() - 1);
        int colon = inner.indexOf(':');
        if (colon < 0) {
            return null; // 元数据标签（ti/ar/al/by/offset/re/la...）→ 非时间行
        }
        String minutesPart = inner.substring(0, colon);
        String rest = inner.substring(colon + 1);
        if (minutesPart.isEmpty() || !allDigits(minutesPart)) {
            return null;
        }
        String secondsPart;
        String fraction = null;
        int dot = rest.indexOf('.');
        if (dot >= 0) {
            secondsPart = rest.substring(0, dot);
            fraction = rest.substring(dot + 1);
        } else {
            secondsPart = rest;
        }
        if (secondsPart.isEmpty() || !allDigits(secondsPart) || secondsPart.length() > 2) {
            return null; // 秒段超过两位非法（防 "1:234" 误吞）
        }
        long minutes;
        long seconds;
        try {
            minutes = Long.parseLong(minutesPart);
            seconds = Long.parseLong(secondsPart);
        } catch (NumberFormatException overflow) {
            return null;
        }
        if (seconds >= 60) {
            return null;
        }
        long millis = 0;
        if (fraction != null) {
            if (fraction.isEmpty() || !allDigits(fraction)) {
                return null;
            }
            String padded = fraction.length() > 3 ? fraction.substring(0, 3) : fraction;
            while (padded.length() < 3) {
                padded = padded + "0";
            }
            millis = Long.parseLong(padded);
        }
        // checked 链（同客户端）：任一折算溢出按非法行
        try {
            return Math.addExact(Math.multiplyExact(Math.addExact(
                    Math.multiplyExact(minutes, 60L), seconds), 1000L), millis);
        } catch (ArithmeticException overflow) {
            return null;
        }
    }

    /**
     * 解析 LRC 全文 → 时间行表（客户端 parse_lrc 同语义：一行多标签共享文本；稳定排序；
     * 非法/空行静默跳过；不抛错）。BOM/CRLF 归一。
     */
    public static List<Line> parse(String text) {
        List<Line> out = new ArrayList<>();
        if (text == null) {
            return out;
        }
        for (String raw : normalize(text).split("\n", -1)) {
            String line = raw.trim();
            if (line.isEmpty()) {
                continue;
            }
            List<Long> tags = new ArrayList<>();
            String rest = line;
            while (rest.startsWith("[")) {
                int end = rest.indexOf(']');
                if (end < 0) {
                    break;
                }
                Long ms = parseTimestamp("[" + rest.substring(1, end) + "]");
                if (ms != null) {
                    tags.add(ms);
                }
                rest = rest.substring(end + 1);
                while (rest.startsWith("]")) {
                    rest = rest.substring(1);
                }
            }
            String textPart = rest.trim();
            if (tags.isEmpty() || textPart.isEmpty()) {
                continue;
            }
            for (Long ms : tags) {
                out.add(new Line(ms, textPart));
            }
        }
        out.sort(Comparator.comparingLong(Line::timeMs)); // List.sort 稳定（同刻保持文件序）
        return out;
    }

    /**
     * 写入期严格校验（lrc 格式专用；plain 不走本方法）。任一命中抛 IllegalArgumentException（带行号）：
     * <ol>
     *   <li>内容为空；</li>
     *   <li>全文无任何有效时间轴标签（抓错文件上传：纯文本/内嵌标签文件等）；</li>
     *   <li>行首标签既非有效时间戳亦非元数据（如 [xx]、[1:99]、[01:60.5]）或标签未闭合；</li>
     *   <li>非空行无行首时间标签（无标签文本行——纯文本歌词应走 format=plain）。</li>
     * </ol>
     * 元数据判据：标签含冒号且冒号前为纯字母（1~16 位）：ti/ar/al/au/by/re/offset/ve/la 等。
     * 注：读取 parse() 保持宽容（静默跳过非法行）——严格只在写入边界，旧/脏数据仍可读。
     */
    public static void validate(String text) {
        if (text == null || text.isBlank()) {
            throw new IllegalArgumentException("歌词内容为空");
        }
        String[] lines = normalize(text).split("\n", -1);
        boolean anyTimestamp = false;
        for (int i = 0; i < lines.length; i++) {
            String line = lines[i].trim();
            if (line.isEmpty()) {
                continue;
            }
            int lineNo = i + 1;
            if (!line.startsWith("[")) {
                throw new IllegalArgumentException(
                        "第 " + lineNo + " 行：无标签文本行（LRC 为标签格式；纯文本歌词请用 format=plain 提交）");
            }
            String rest = line;
            boolean lineHasTimestamp = false;
            while (rest.startsWith("[")) {
                int end = rest.indexOf(']');
                if (end < 0) {
                    throw new IllegalArgumentException("第 " + lineNo + " 行：标签未闭合（缺 ]）");
                }
                String tag = rest.substring(1, end);
                if (parseTimestamp("[" + tag + "]") != null) {
                    lineHasTimestamp = true;
                } else if (!isMetadata(tag)) {
                    throw new IllegalArgumentException(
                            "第 " + lineNo + " 行：非法标签 [" + tag + "]（时间戳 mm:ss[.xxx] 或元数据 键:值）");
                }
                rest = rest.substring(end + 1);
                while (rest.startsWith("]")) {
                    rest = rest.substring(1);
                }
            }
            if (lineHasTimestamp) {
                anyTimestamp = true;
            }
        }
        if (!anyTimestamp) {
            throw new IllegalArgumentException("无有效时间轴标签（LRC 至少需一行 [mm:ss] 行首时间戳）");
        }
    }

    /** 元数据标签判据：含冒号且冒号前为纯字母（1~16 位）。 */
    static boolean isMetadata(String tag) {
        int colon = tag.indexOf(':');
        if (colon <= 0 || colon > 16) {
            return false;
        }
        for (int i = 0; i < colon; i++) {
            if (!Character.isLetter(tag.charAt(i))) {
                return false;
            }
        }
        return true;
    }

    private static boolean allDigits(String s) {
        if (s.isEmpty()) {
            return false;
        }
        for (int i = 0; i < s.length(); i++) {
            char ch = s.charAt(i);
            if (ch < '0' || ch > '9') {
                return false;
            }
        }
        return true;
    }

    /** BOM 去除 + CRLF/CR 归一为 LF（与客户端 str::lines 语义对齐）。 */
    static String normalize(String text) {
        String normalized = text.replace("\r\n", "\n").replace('\r', '\n');
        return normalized.startsWith("\uFEFF") ? normalized.substring(1) : normalized;
    }
}