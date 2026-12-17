package com.bb_docs.hermitix.music;

/**
 * 测试专用参考实现——第279轮·BE-02 替换前的手搓容器头解析器逐字副本（git HEAD 原文，仅改类名；package 改为测试树包）。
 *
 * <p>唯一用途：MusicAudioDurationEquivalenceTest 的新旧等价性回归（同一输入新旧结果比对）。
 * 生产代码已切换 ffprobe 路线（MusicAudioDuration）；本类不进入生产装配、不参与任何运行时路径。
 */
import java.nio.charset.StandardCharsets;
import java.util.Locale;

/**
 * MUS-02 刮削完整率——duration 补全的纯函数解析器（零外部依赖；对齐 media「禁编造」纪律：
 * 解析不出=返回 null，由 enrich 计入 unsupported，绝不猜值）。
 *
 * <p>支持格式（家庭曲库主流）：wav（RIFF fmt/data）、flac（STREAMINFO 总采样数）、
 * m4a/mp4（moov/mvhd timescale）、mp3（ID3v2 跳过→首帧同步→Xing/Info/VBRI 权威帧数，
 * 无 VBR 标签时按 CBR 估算——ffprobe 对无标签 CBR 同口径）。
 * 不支持：ogg/oga/opus/wma/aac/ape（本批不建解析器，显式 unsupported；后续批扩展或接 ffprobe，media 先例）。
 *
 * <p>返回整秒（向下取整）；null=格式不支持/头部缺失/数值非法（0 采样数=流式未知，不猜）。
 */
public final class LegacyMusicAudioDuration {

    private LegacyMusicAudioDuration() {
    }

    /** MPEG1 LayerIII 码率表（kbps，索引 0=free/15=bad 已剔除）。 */
    private static final int[] L3_BITRATES_MPEG1 = {32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320};
    /** MPEG2/2.5 LayerIII 码率表（kbps）。 */
    private static final int[] L3_BITRATES_MPEG2 = {8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160};
    private static final int[] SAMPLE_RATES_MPEG1 = {44100, 48000, 32000};
    private static final int[] SAMPLE_RATES_MPEG2 = {22050, 24000, 16000};
    private static final int[] SAMPLE_RATES_MPEG25 = {11025, 12000, 8000};

    /** 按文件扩展名分派解析；format 为扫描落库的小写扩展名（mp3/flac/m4a/...）。 */
    public static Integer parseSeconds(String format, byte[] data) {
        if (data == null || data.length < 16) {
            return null;
        }
        String f = format == null ? "" : format.toLowerCase(Locale.ROOT);
        return switch (f) {
            case "wav" -> wav(data);
            case "flac" -> flac(data);
            case "m4a", "mp4" -> mp4(data);
            case "mp3" -> mp3(data);
            default -> null;
        };
    }

    // ---------- WAV：RIFF 块遍历，fmt 的 byteRate + data 块大小 ----------

    static Integer wav(byte[] d) {
        if (!ascii(d, 0, 4).equals("RIFF") || !ascii(d, 8, 4).equals("WAVE")) {
            return null;
        }
        long byteRate = -1;
        long dataSize = -1;
        int dataStart = -1;
        int pos = 12;
        while (pos + 8 <= d.length) {
            String id = ascii(d, pos, 4);
            long size = readU32LE(d, pos + 4);
            int body = pos + 8;
            if ("fmt ".equals(id) && size >= 16 && body + 12 <= d.length) {
                // fmt 块：audioFormat(2) channels(2) sampleRate(4) byteRate(4)
                byteRate = readU32LE(d, body + 8);
            } else if ("data".equals(id)) {
                dataSize = size;
                dataStart = body;
            }
            long next = body + size + (size % 2); // 块按字对齐（偶数补位）
            if (next <= pos) {
                break; // 非法块长，止损
            }
            pos = (int) Math.min(next, d.length);
            if (byteRate > 0 && dataStart > 0) {
                break;
            }
        }
        if (byteRate <= 0 || dataStart < 0) {
            return null;
        }
        // 流式 WAV（data 大小缺失/0xFFFFFFFF）：以剩余字节为准；正常文件以 data 块头声明为准
        long effective = (dataSize <= 0 || dataStart + dataSize > d.length)
                ? (long) d.length - dataStart : dataSize;
        if (effective <= 0) {
            return null;
        }
        return (int) (effective / byteRate);
    }

    // ---------- FLAC：fLaC 魔数 → STREAMINFO（block type 0）总采样数/采样率 ----------

    static Integer flac(byte[] d) {
        if (!ascii(d, 0, 4).equals("fLaC")) {
            return null;
        }
        int pos = 4;
        while (pos + 4 <= d.length) {
            int header = (int) readU32BE(d, pos);
            int type = (header >>> 24) & 0x7F;
            int length = header & 0x00FF_FFFF;
            int body = pos + 4;
            if (type == 0) { // STREAMINFO（首个元数据块；18 字节有效载荷）
                if (body + 18 > d.length) {
                    return null;
                }
                // 64bit 组：采样率 20bit | 声道 3bit | 位深 5bit | 总采样数 36bit（位于载荷第 10~16 字节）
                long sampleRate = ((d[body + 10] & 0xFFL) << 12)
                        | ((d[body + 11] & 0xFFL) << 4)
                        | ((d[body + 12] & 0xF0L) >>> 4);
                long totalSamples = ((long) (d[body + 12] & 0x0F) << 32)
                        | ((long) (d[body + 13] & 0xFF) << 24)
                        | ((long) (d[body + 14] & 0xFF) << 16)
                        | ((long) (d[body + 15] & 0xFF) << 8)
                        | (long) (d[body + 16] & 0xFF);
                if (sampleRate <= 0 || totalSamples <= 0) {
                    return null; // 0=流式未知（禁猜）
                }
                return (int) (totalSamples / sampleRate);
            }
            pos = body + length;
        }
        return null;
    }

    // ---------- MP4/M4A：顶层 moov 下沉找 mvhd（version 0/1 双形态） ----------

    static Integer mp4(byte[] d) {
        return mp4DurationIn(d, 0, d.length, 0);
    }

    private static final int MP4_MAX_DEPTH = 8;

    private static Integer mp4DurationIn(byte[] d, int from, int to, int depth) {
        if (depth > MP4_MAX_DEPTH) {
            return null;
        }
        int pos = from;
        while (pos + 8 <= to) {
            long size = readU32BE(d, pos);
            String type = ascii(d, pos + 4, 4);
            int header = 8;
            if (size == 1) { // 64-bit largesize
                if (pos + 16 > to) {
                    return null;
                }
                size = readU64BE(d, pos + 8);
                header = 16;
            } else if (size == 0) { // 延伸至容器尾
                size = to - pos;
            }
            if (size < header || pos + size > to) {
                break; // 非法/截断，止损
            }
            if ("moov".equals(type)) {
                Integer found = mp4Mvhd(d, pos + header, (int) (pos + size));
                if (found != null) {
                    return found;
                }
                // moov 内无 mvhd（损坏）：不继续下沉其他分支，按缺失处理
                return null;
            }
            if ("mvhd".equals(type)) { // 理论上 mvhd 只在 moov 内；防御性容忍
                Integer found = mvhdValue(d, pos + header, (int) (pos + size));
                if (found != null) {
                    return found;
                }
            }
            pos += (int) size;
        }
        return null;
    }

    private static Integer mp4Mvhd(byte[] d, int from, int to) {
        int pos = from;
        while (pos + 8 <= to) {
            long size = readU32BE(d, pos);
            String type = ascii(d, pos + 4, 4);
            if (size < 8 || pos + size > to) {
                break;
            }
            if ("mvhd".equals(type)) {
                return mvhdValue(d, pos + 8, (int) (pos + size));
            }
            pos += (int) size;
        }
        return null;
    }

    private static Integer mvhdValue(byte[] d, int body, int end) {
        if (body >= end || body + 4 > end) {
            return null;
        }
        int version = d[body] & 0xFF;
        long timescale;
        long duration;
        if (version == 0) {
            if (body + 20 > end) {
                return null;
            }
            timescale = readU32BE(d, body + 12);
            duration = readU32BE(d, body + 16);
        } else if (version == 1) {
            if (body + 32 > end) {
                return null;
            }
            timescale = readU32BE(d, body + 20);
            duration = readU64BE(d, body + 24);
        } else {
            return null;
        }
        if (timescale <= 0 || duration <= 0) {
            return null;
        }
        return (int) (duration / timescale);
    }

    // ---------- MP3：ID3v2 跳过 → 首帧同步 → Xing/Info/VBRI 权威帧数；无标签 CBR 估算 ----------

    static Integer mp3(byte[] d) {
        int pos = 0;
        if (d.length > 10 && d[0] == 'I' && d[1] == 'D' && d[2] == '3') {
            // ID3v2 头部：10 字节固定 + synchsafe 4 字节 body 大小
            int tagSize = ((d[6] & 0x7F) << 21) | ((d[7] & 0x7F) << 14)
                    | ((d[8] & 0x7F) << 7) | (d[9] & 0x7F);
            pos = 10 + tagSize;
            if (pos > d.length || pos < 0) {
                return null;
            }
        }
        while (pos + 4 <= d.length) {
            if ((d[pos] & 0xFF) == 0xFF && (d[pos + 1] & 0xE0) == 0xE0) {
                break;
            }
            pos++;
        }
        if (pos + 4 > d.length) {
            return null;
        }
        int header = (int) readU32BE(d, pos);
        int versionBits = (header >>> 19) & 0x03; // 11=MPEG1, 10=MPEG2, 00=MPEG2.5, 01=reserved
        if (versionBits == 1) {
            return null;
        }
        int layerBits = (header >>> 17) & 0x03; // 01=LayerIII
        if (layerBits != 1) {
            return null; // 本批仅 LayerIII（曲库主流；LayerI/II 不建解析器）
        }
        int bitrateIndex = (header >>> 12) & 0x0F;
        int sampleRateIndex = (header >>> 10) & 0x03;
        if (bitrateIndex == 0 || bitrateIndex == 15 || sampleRateIndex == 3) {
            return null;
        }
        boolean mpeg1 = versionBits == 3;
        int sampleRate = mpeg1 ? SAMPLE_RATES_MPEG1[sampleRateIndex]
                : (versionBits == 2 ? SAMPLE_RATES_MPEG2[sampleRateIndex] : SAMPLE_RATES_MPEG25[sampleRateIndex]);
        int bitrate = (mpeg1 ? L3_BITRATES_MPEG1[bitrateIndex - 1] : L3_BITRATES_MPEG2[bitrateIndex - 1]) * 1000;
        int samplesPerFrame = mpeg1 ? 1152 : 576;
        int channelMode = (header >>> 6) & 0x03; // 11=mono
        boolean mono = channelMode == 3;

        // Xing/Info/LAME 标签：4 字节帧头 + side information 之后（MPEG1 单声道 17/立体声 32；MPEG2/2.5 9/17）
        int sideInfo = mpeg1 ? (mono ? 17 : 32) : (mono ? 9 : 17);
        int tagPos = pos + 4 + sideInfo;
        if (tagPos + 12 <= d.length) {
            String tag = ascii(d, tagPos, 4);
            if ("Xing".equals(tag) || "Info".equals(tag) || "LAME".equals(tag)) {
                int flags = (int) readU32BE(d, tagPos + 4);
                if ((flags & 0x1) != 0 && tagPos + 12 <= d.length) { // bit0=帧数字段存在
                    long frames = readU32BE(d, tagPos + 8);
                    if (frames > 0) {
                        return (int) ((frames * (long) samplesPerFrame) / sampleRate);
                    }
                }
            } else if ("VBRI".equals(tag) && tagPos + 22 <= d.length) {
                // VBRI（Creative 等编码器）：'VBRI' version(2) delay(2) quality(2) bytes(4) frames(4)
                long frames = readU32BE(d, tagPos + 14);
                if (frames > 0) {
                    return (int) ((frames * (long) samplesPerFrame) / sampleRate);
                }
            }
        }

        // 无 VBR 标签 → CBR 估算（ffprobe 对无标签 CBR 同口径）：音频字节数 / 码率；扣除尾部 ID3v1（128B）
        long audioBytes = d.length - pos;
        if (d.length >= 128 && d[d.length - 128] == 'T' && d[d.length - 127] == 'A'
                && d[d.length - 126] == 'G' && d[d.length - 125] == '3') {
            audioBytes -= 128;
        }
        if (audioBytes <= 0 || bitrate <= 0) {
            return null;
        }
        return (int) ((audioBytes * 8L) / bitrate);
    }

    // ---------- 字节读取原语 ----------

    private static String ascii(byte[] d, int off, int len) {
        if (off < 0 || len < 0 || off + len > d.length) {
            return "";
        }
        return new String(d, off, len, StandardCharsets.ISO_8859_1);
    }

    private static long readU32LE(byte[] d, int off) {
        return (d[off] & 0xFFL) | ((d[off + 1] & 0xFFL) << 8)
                | ((d[off + 2] & 0xFFL) << 16) | ((d[off + 3] & 0xFFL) << 24);
    }

    private static long readU32BE(byte[] d, int off) {
        return ((d[off] & 0xFFL) << 24) | ((d[off + 1] & 0xFFL) << 16)
                | ((d[off + 2] & 0xFFL) << 8) | (d[off + 3] & 0xFFL);
    }

    private static long readU64BE(byte[] d, int off) {
        return (readU32BE(d, off) << 32) | readU32BE(d, off + 4);
    }
}