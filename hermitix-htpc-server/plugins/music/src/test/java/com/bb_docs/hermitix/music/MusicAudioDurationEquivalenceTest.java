package com.bb_docs.hermitix.music;

import com.bb_docs.hermitix.music.service.MusicAudioDuration;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

/**
 * 第279轮·BE-02 等价性回归：旧手搓容器头解析器（测试树参考实现 {@link LegacyMusicAudioDuration}，
 * git HEAD 逐字副本）vs 新 ffprobe 路线（{@link MusicAudioDuration}）——同一输入、新旧结果比对。
 *
 * <p>fixture = ffmpeg 生成的 2 秒正弦真实样本（src/test/resources/audio 提交）。等价性契约以真实媒体
 * 数据为准：ffprobe 路线要求真实媒体帧，纯头部合成样本（无音频数据）不在契约内。
 *
 * <p>已证实的差异（记录在案，非回归）：
 * <ul>
 *   <li>flac：旧解析器 STREAMINFO 总采样数字节窗错位（取自载荷第 12~16 字节，规范为第 13~17 字节）——
 *       实测本 2 秒真实样本旧实现读出 91304 秒（约 25 小时，严重错误）；ffprobe 路线返回正确的 2。
 *       旧合成样本因构造器以同一错位布局写入而自洽掩盖了该 bug。</li>
 *   <li>ogg/opus：旧实现显式 unsupported → null；ffprobe 路线补齐（验收口径②）。</li>
 * </ul>
 *
 * <p>需要 ffprobe 二进制（缺失时整类跳过）。
 */
class MusicAudioDurationEquivalenceTest {

    @BeforeEach
    void requireFfprobe() {
        FfprobeSupport.assumeAvailable();
    }

    @Test
    @DisplayName("wav：新旧一致（2s 真实样本，ffprobe 2.000000 → 2）")
    void wavEquivalence() {
        byte[] bytes = AudioFixtures.load("real-2s.wav");
        Integer oldSeconds = LegacyMusicAudioDuration.parseSeconds("wav", bytes);
        Integer newSeconds = MusicAudioDuration.parseSeconds("wav", bytes);
        assertEquals(2, oldSeconds);
        assertEquals(oldSeconds, newSeconds, "wav 新旧结果必须一致");
    }

    @Test
    @DisplayName("m4a：新旧一致（2s 真实样本，mvhd timescale 口径）")
    void m4aEquivalence() {
        byte[] bytes = AudioFixtures.load("real-2s.m4a");
        Integer oldSeconds = LegacyMusicAudioDuration.parseSeconds("m4a", bytes);
        Integer newSeconds = MusicAudioDuration.parseSeconds("m4a", bytes);
        assertEquals(2, oldSeconds);
        assertEquals(oldSeconds, newSeconds, "m4a 新旧结果必须一致");
    }

    @Test
    @DisplayName("mp3：新旧一致（2s 真实样本，Xing 帧数口径）")
    void mp3Equivalence() {
        byte[] bytes = AudioFixtures.load("real-2s.mp3");
        Integer oldSeconds = LegacyMusicAudioDuration.parseSeconds("mp3", bytes);
        Integer newSeconds = MusicAudioDuration.parseSeconds("mp3", bytes);
        assertEquals(2, oldSeconds);
        assertEquals(oldSeconds, newSeconds, "mp3 新旧结果必须一致");
    }

    @Test
    @DisplayName("flac：ffprobe 路线修正旧解析器 STREAMINFO 字节窗错位（旧 91304 vs 新 2）")
    void flacFixesLegacyByteWindowBug() {
        byte[] bytes = AudioFixtures.load("real-2s.flac");
        Integer oldSeconds = LegacyMusicAudioDuration.parseSeconds("flac", bytes);
        Integer newSeconds = MusicAudioDuration.parseSeconds("flac", bytes);
        assertEquals(91304, oldSeconds, "旧解析器字节窗错位实测值（2 秒真实文件读出约 25 小时）");
        assertEquals(2, newSeconds, "ffprobe 路线返回正确时长");
    }

    @Test
    @DisplayName("ogg/opus：旧实现 unsupported，ffprobe 路线补齐（验收口径②）")
    void oggAndOpusGapFilled() {
        assertNull(LegacyMusicAudioDuration.parseSeconds("ogg", AudioFixtures.load("real-2s.ogg")),
                "旧实现不支持 ogg");
        assertEquals(2, MusicAudioDuration.parseSeconds("ogg", AudioFixtures.load("real-2s.ogg")),
                "ffprobe 路线 ogg 出时长");
        assertNull(LegacyMusicAudioDuration.parseSeconds("opus", AudioFixtures.load("real-2s.opus")),
                "旧实现不支持 opus");
        assertEquals(2, MusicAudioDuration.parseSeconds("opus", AudioFixtures.load("real-2s.opus")),
                "ffprobe 路线 opus 出时长（2.0065s 截断为 2）");
    }

    @Test
    @DisplayName("合成流式 WAV（data 块大小 0）：新旧仍一致（按剩余字节，1s）")
    void streamingWaveStillEquivalent() {
        byte[] wav = MusicAudioDurationTest.wav(16000, 16000);
        MusicAudioDurationTest.putU32LE(wav, 40, 0);
        assertEquals(1, LegacyMusicAudioDuration.parseSeconds("wav", wav));
        assertEquals(1, MusicAudioDuration.parseSeconds("wav", wav),
                "ffprobe 对 data 块大小 0 的流式形态同样按剩余字节出 1s");
    }

    @Test
    @DisplayName("format 标签仅作扩展名提示：错误/空标签仍按内容探测出时长")
    void formatLabelNoLongerGates() {
        assertEquals(2, MusicAudioDuration.parseSeconds("bogus", AudioFixtures.load("real-2s.ogg")),
                "ffprobe 按内容探测，不受扩展名标签限制");
        assertEquals(2, MusicAudioDuration.parseSeconds(null, AudioFixtures.load("real-2s.wav")),
                "空标签同样可探测");
    }
}