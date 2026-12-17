package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.service.MusicAudioDuration;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * MUS-02 duration 解析器——禁猜纪律测试（仅 null 语义）。
 *
 * <p>第279轮·BE-02：解析器由手搓容器头切换为 ffprobe 路线；新旧等价性与正向样本移至
 * MusicAudioDurationEquivalenceTest（需 ffprobe 二进制，缺失时跳过）。
 * 本类保留「解析不出=null」负向语义：无论 ffprobe 在位与否，非法输入都必须返回 null
 * （ffprobe 缺失时解析器诚实降级同样返回 null）。
 */
class MusicAudioDurationTest {

    @Test
    @DisplayName("null/空/超短数据：null（禁猜）")
    void nullAndTooShort() {
        assertNull(MusicAudioDuration.parseSeconds("wav", null));
        assertNull(MusicAudioDuration.parseSeconds("wav", new byte[0]));
        assertNull(MusicAudioDuration.parseSeconds("wav", new byte[8]));
    }

    @Test
    @DisplayName("垃圾字节/缺头部：null（禁猜）")
    void garbageAndBadHeaders() {
        assertNull(MusicAudioDuration.parseSeconds("wav", new byte[64]));
        assertNull(MusicAudioDuration.parseSeconds("m4a", new byte[64]));
        assertNull(MusicAudioDuration.parseSeconds("mp3", new byte[4096]));
    }

    @Test
    @DisplayName("流式 FLAC（总采样数=0 未知）：null 不猜")
    void flacUnknownTotalSamples() {
        assertNull(MusicAudioDuration.parseSeconds("flac", flac(44100, 0)));
    }

    @Test
    @DisplayName("未知格式标签/垃圾字节：null（ffprobe 按内容探测，垃圾仍不支持）")
    void unsupportedLabels() {
        assertNull(MusicAudioDuration.parseSeconds(null, new byte[64]));
        assertNull(MusicAudioDuration.parseSeconds("wma", new byte[64]));
        assertNull(MusicAudioDuration.parseSeconds("ogg", new byte[64]));
        assertNull(MusicAudioDuration.parseSeconds("opus", new byte[64]));
        assertNull(MusicAudioDuration.parseSeconds("ape", new byte[64]));
    }

    // ---------- 合成样本构造（wav()/flac() 亦为等价性测试复用） ----------

    /** RIFF/WAVE：fmt(byteRate) + data(dataBytes)；RIFF size 如实。 */
    static byte[] wav(int byteRate, int dataBytes) {
        int total = 12 + 24 + 8 + dataBytes;
        byte[] d = new byte[total];
        ascii(d, 0, "RIFF");
        putU32LE(d, 4, total - 8);
        ascii(d, 8, "WAVE");
        ascii(d, 12, "fmt ");
        putU32LE(d, 16, 16);
        putU16LE(d, 20, 1);      // PCM
        putU16LE(d, 22, 1);      // mono
        putU32LE(d, 24, byteRate / 2); // sampleRate=byteRate/2（16bit）
        putU32LE(d, 28, byteRate);
        putU16LE(d, 32, 2);      // blockAlign
        putU16LE(d, 34, 16);     // bits
        ascii(d, 36, "data");
        putU32LE(d, 40, dataBytes);
        return d;
    }

    /** fLaC + STREAMINFO（采样率/总采样数可注 0=流式未知）。 */
    static byte[] flac(int sampleRate, long totalSamples) {
        byte[] d = new byte[4 + 4 + 18 + 32];
        ascii(d, 0, "fLaC");
        // 块头：末块标志 0 + 类型 0（STREAMINFO）+ 长度 18
        d[4] = 0x00; d[5] = 0x00; d[6] = 0x00; d[7] = 0x12;
        int body = 8;
        d[body + 10] = (byte) ((sampleRate >>> 12) & 0xFF);
        d[body + 11] = (byte) ((sampleRate >>> 4) & 0xFF);
        d[body + 12] = (byte) (((sampleRate & 0x0F) << 4) | ((totalSamples >>> 32) & 0x0F));
        d[body + 13] = (byte) ((totalSamples >>> 24) & 0xFF);
        d[body + 14] = (byte) ((totalSamples >>> 16) & 0xFF);
        d[body + 15] = (byte) ((totalSamples >>> 8) & 0xFF);
        d[body + 16] = (byte) (totalSamples & 0xFF);
        return d;
    }

    // ---------- 字节原语 ----------

    static void ascii(byte[] d, int off, String s) {
        for (int i = 0; i < s.length(); i++) {
            d[off + i] = (byte) s.charAt(i);
        }
    }

    static void putU16LE(byte[] d, int off, int v) {
        d[off] = (byte) v; d[off + 1] = (byte) (v >>> 8);
    }

    static void putU32LE(byte[] d, int off, long v) {
        d[off] = (byte) v;
        d[off + 1] = (byte) (v >>> 8);
        d[off + 2] = (byte) (v >>> 16);
        d[off + 3] = (byte) (v >>> 24);
    }
}