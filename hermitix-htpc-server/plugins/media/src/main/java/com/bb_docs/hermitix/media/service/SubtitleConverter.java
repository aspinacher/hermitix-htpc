package com.bb_docs.hermitix.media.service;

import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.Charset;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * MED-13 字幕格式转换（纯函数，可单测）：SRT → WebVTT 服务端转换。
 *
 * <p>口径：
 * <ul>
 *   <li>WebVTT 要求 {@code WEBVTT} 头；时间轴毫秒分隔符由 {@code ,} 改 {@code .}；亚秒补足 3 位；</li>
 *   <li>换行统一 \n（CRLF/CR 归一）、去 BOM、连续空行收敛（VTT 块分隔习惯）；</li>
 *   <li>解码 UTF-8 优先，失败回落 GBK（中文 SRT 常见旧编码）；双双失败 → 显式错误（禁猜测）；</li>
 *   <li>ASS/SSA 不转换（富样式字幕无通用 VTT 映射）：原样下发由前端处理。</li>
 * </ul>
 */
public final class SubtitleConverter {

    /** 支持的字幕格式（小写口径）。 */
    public static final String FORMAT_SRT = "srt";
    public static final String FORMAT_VTT = "vtt";
    public static final String FORMAT_ASS = "ass";

    /** SRT 时间轴行：``00:01:02,345 --> 00:01:05,000``（逗号/点毫秒、小时 1~2 位均容忍）。 */
    private static final Pattern SRT_TIME = Pattern.compile(
            "(\\d{1,2}:\\d{2}:\\d{2}[.,]\\d{1,3})\\s*-->\\s*(\\d{1,2}:\\d{2}:\\d{2}[.,]\\d{1,3})");

    private SubtitleConverter() {
    }

    /** 格式是否受支持（srt/vtt/ass；大小写不敏感由调用方归一后判定）。 */
    public static boolean isSupported(String format) {
        return FORMAT_SRT.equals(format) || FORMAT_VTT.equals(format) || FORMAT_ASS.equals(format);
    }

    /**
     * 解码字幕字节：UTF-8 严格优先，失败回落 GBK；均失败抛 {@link IllegalArgumentException}（显式，禁猜测）。
     */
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
                throw new IllegalArgumentException("字幕内容编码无法识别（仅支持 UTF-8 / GBK）", second);
            }
        }
    }

    /**
     * SRT → WebVTT（幂等友好：已含 WEBVTT 头不重复加）。null/空 → 空串。
     */
    public static String srtToVtt(String srt) {
        if (srt == null) {
            return "";
        }
        String normalized = srt.replace("\r\n", "\n").replace('\r', '\n');
        if (normalized.startsWith("\uFEFF")) {
            normalized = normalized.substring(1);
        }
        Matcher matcher = SRT_TIME.matcher(normalized);
        StringBuilder out = new StringBuilder();
        while (matcher.find()) {
            String replacement = toVttTime(matcher.group(1)) + " --> " + toVttTime(matcher.group(2));
            matcher.appendReplacement(out, Matcher.quoteReplacement(replacement));
        }
        matcher.appendTail(out);
        String converted = out.toString();
        if (!converted.startsWith("WEBVTT")) {
            converted = "WEBVTT\n\n" + converted;
        }
        converted = converted.replaceAll("\n{3,}", "\n\n");
        return converted;
    }

    /** ``00:01:02,345`` → ``00:01:02.345``；``00:01:02,5`` → ``00:01:02.500``（亚秒补足 3 位）。 */
    private static String toVttTime(String raw) {
        String dotted = raw.replace(',', '.');
        int dot = dotted.indexOf('.');
        String fraction = dotted.substring(dot + 1);
        if (fraction.length() == 1) {
            fraction = fraction + "00";
        } else if (fraction.length() == 2) {
            fraction = fraction + "0";
        }
        return dotted.substring(0, dot) + "." + fraction;
    }
}