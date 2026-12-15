package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.service.MusicAudioDuration;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * MUS-02 duration 解析器纯函数单测（合成字节样本；不依赖真实音频文件/外部二进制）。
 * 正反覆盖：wav/flac/mp4(v0+v1)/mp3(Xing+MPEG2+CBR) 正解析；坏头部/截断/不支持格式/空数据 → null（禁猜）。
 */
class MusicAudioDurationTest {

    // ---------- WAV ----------

    @Test
    @DisplayName("WAV：fmt byteRate + data 块大小 → 整秒")
    void wavParsed() {
        // 8000Hz 16bit 单声道 → byteRate=16000；data=32000B → 2s
        byte[] wav = wav(16000, 32000);
        assertEquals(2, MusicAudioDuration.parseSeconds("wav", wav));
    }

    @Test
    @DisplayName("WAV 流式（data 大小缺失）：按剩余字节估算")
    void wavStreamingUsesRemainingBytes() {
        byte[] wav = wav(16000, 16000);
        // 篡改 data 块大小为 0（流式形态；data 块大小位于偏移 40）→ 有效时长=剩余字节
        putU32LE(wav, 40, 0);
        assertEquals(1, MusicAudioDuration.parseSeconds("wav", wav));
    }

    @Test
    @DisplayName("WAV 坏头部：非 RIFF/WAVE → null")
    void wavBadHeader() {
        assertNull(MusicAudioDuration.parseSeconds("wav", new byte[64]));
    }

    // ---------- FLAC ----------

    @Test
    @DisplayName("FLAC：STREAMINFO 采样率+总采样数 → 整秒")
    void flacParsed() {
        byte[] flac = flac(44100, 44100 * 3);
        assertEquals(3, MusicAudioDuration.parseSeconds("flac", flac));
    }

    @Test
    @DisplayName("FLAC 流式（总采样数=0 未知）：null 不猜")
    void flacUnknownTotalSamples() {
        byte[] flac = flac(44100, 0);
        assertNull(MusicAudioDuration.parseSeconds("flac", flac));
    }

    // ---------- MP4/M4A ----------

    @Test
    @DisplayName("MP4：mvhd v0 timescale/duration → 整秒")
    void mp4Version0Parsed() {
        byte[] mp4 = mp4(false, 1000, 5000);
        assertEquals(5, MusicAudioDuration.parseSeconds("m4a", mp4));
    }

    @Test
    @DisplayName("MP4：mvhd v1（64 位 duration）→ 整秒")
    void mp4Version1Parsed() {
        byte[] mp4 = mp4(true, 1000, 7000);
        assertEquals(7, MusicAudioDuration.parseSeconds("mp4", mp4));
    }

    @Test
    @DisplayName("MP4 无 moov/mvhd：null")
    void mp4MissingMooV() {
        assertNull(MusicAudioDuration.parseSeconds("m4a", new byte[64]));
    }

    // ---------- MP3 ----------

    @Test
    @DisplayName("MP3 Xing（MPEG1 44.1kHz 立体声）：权威帧数 → 整秒")
    void mp3XingParsed() {
        // 77 帧 × 1152 采样 / 44100 = 2.011s → 2
        byte[] mp3 = mp3Xing(true, 77, 44100, 1152);
        assertEquals(2, MusicAudioDuration.parseSeconds("mp3", mp3));
    }

    @Test
    @DisplayName("MP3 Xing（MPEG2 22.05kHz）：576 采样/帧 → 整秒")
    void mp3XingMpeg2Parsed() {
        byte[] mp3 = mp3Xing(false, 77, 22050, 576);
        assertEquals(2, MusicAudioDuration.parseSeconds("mp3", mp3));
    }

    @Test
    @DisplayName("MP3 ID3v2 前缀跳过后 Xing 仍可解析")
    void mp3Id3v2Skipped() {
        byte[] bare = mp3Xing(true, 77, 44100, 1152);
        byte[] withId3 = new byte[130 + bare.length];
        withId3[0] = 'I'; withId3[1] = 'D'; withId3[2] = '3';
        // synchsafe 120：body 120B 填充，帧头自 130 起
        withId3[6] = 0; withId3[7] = 0; withId3[8] = 0; withId3[9] = 120;
        System.arraycopy(bare, 0, withId3, 130, bare.length);
        assertEquals(2, MusicAudioDuration.parseSeconds("mp3", withId3));
    }

    @Test
    @DisplayName("MP3 无 VBR 标签：CBR 估算（128kbps，32000B → 2s）")
    void mp3CbrEstimate() {
        // 总 32000B 全为音频（无 ID3v2/ID3v1）：32000×8/128000 = 2s
        byte[] cbr = new byte[32000];
        cbr[0] = (byte) 0xFF; cbr[1] = (byte) 0xFB; cbr[2] = (byte) 0x90; cbr[3] = 0x00;
        assertEquals(2, MusicAudioDuration.parseSeconds("mp3", cbr));
    }

    @Test
    @DisplayName("MP3 无同步帧/全零：null")
    void mp3NoSync() {
        assertNull(MusicAudioDuration.parseSeconds("mp3", new byte[4096]));
    }

    // ---------- 通用 ----------

    @Test
    @DisplayName("空/超短数据与不支持格式：null（禁猜）")
    void unsupportedAndEmpty() {
        assertNull(MusicAudioDuration.parseSeconds("wav", null));
        assertNull(MusicAudioDuration.parseSeconds("wav", new byte[8]));
        assertNull(MusicAudioDuration.parseSeconds(null, new byte[64]));
        assertNull(MusicAudioDuration.parseSeconds("wma", new byte[64]));
        assertNull(MusicAudioDuration.parseSeconds("ogg", new byte[64]));
        assertNull(MusicAudioDuration.parseSeconds("opus", new byte[64]));
        assertNull(MusicAudioDuration.parseSeconds("ape", new byte[64]));
    }

    // ---------- 合成样本构造 ----------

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

    /** ftyp + moov(mvhd v0/v1) + mdat；timescale/duration 可注。 */
    static byte[] mp4(boolean version1, int timescale, long duration) {
        int mvhdBody = version1 ? 4 + 8 + 8 + 4 + 8 + 80 : 4 + 4 + 4 + 4 + 4 + 80;
        int mvhdSize = 8 + mvhdBody;
        int moovSize = 8 + mvhdSize;
        byte[] d = new byte[16 + moovSize + 12];
        ascii(d, 0, "ftyp"); putU32BE(d, 0, 16); ascii(d, 4, "ftyp");
        ascii(d, 8, "isom");
        int moov = 16;
        ascii(d, moov + 4, "moov"); putU32BE(d, moov, moovSize);
        int mvhd = moov + 8;
        ascii(d, mvhd + 4, "mvhd"); putU32BE(d, mvhd, mvhdSize);
        int body = mvhd + 8;
        d[body] = (byte) (version1 ? 1 : 0);
        if (version1) {
            putU32BE(d, body + 20, timescale);
            putU64BE(d, body + 24, duration);
        } else {
            putU32BE(d, body + 12, timescale);
            putU32BE(d, body + 16, duration);
        }
        int mdat = moov + moovSize;
        ascii(d, mdat + 4, "mdat"); putU32BE(d, mdat, 12);
        return d;
    }

    /** MPEG1/2 LayerIII 首帧 + side info + Xing(flags=帧数) + frames。 */
    static byte[] mp3Xing(boolean mpeg1, int frames, int sampleRate, int samplesPerFrame) {
        int sideInfo = mpeg1 ? 32 : 17; // 立体声
        int total = 4 + sideInfo + 4 + 4 + 4 + 64;
        byte[] d = new byte[total];
        // 帧头：sync + version + LayerIII + 无 CRC + 128kbps + 采样率索引 + 立体声
        if (mpeg1) {
            d[0] = (byte) 0xFF; d[1] = (byte) 0xFB;
            d[2] = (byte) 0x90; // 128kbps(9) + 44100(0)
            d[3] = 0x00;        // stereo
        } else {
            d[0] = (byte) 0xFF; d[1] = (byte) 0xF3;
            d[2] = (byte) 0x80; // 80kbps(8, MPEG2 表) + 22050(0)
            d[3] = 0x00;
        }
        int tag = 4 + sideInfo;
        ascii(d, tag, "Xing");
        putU32BE(d, tag + 4, 0x1); // flags：帧数字段存在
        putU32BE(d, tag + 8, frames);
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
        d[off] = (byte) v; d[off + 1] = (byte) (v >>> 8);
        d[off + 2] = (byte) (v >>> 16); d[off + 3] = (byte) (v >>> 24);
    }

    static void putU32BE(byte[] d, int off, long v) {
        d[off] = (byte) (v >>> 24); d[off + 1] = (byte) (v >>> 16);
        d[off + 2] = (byte) (v >>> 8); d[off + 3] = (byte) v;
    }

    static void putU64BE(byte[] d, int off, long v) {
        putU32BE(d, off, v >>> 32);
        putU32BE(d, off + 4, v);
    }
}
