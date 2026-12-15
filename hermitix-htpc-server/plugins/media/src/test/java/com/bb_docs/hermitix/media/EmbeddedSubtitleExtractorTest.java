package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.service.EmbeddedSubtitleExtractor;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * MED-13：内嵌字幕提取的 ffmpeg 命令构造（纯函数）。
 * 真实提取（ffmpeg 进程 + 含内嵌字幕 mkv）= **待验证**，需 dev01 环境，单测不覆盖。
 */
class EmbeddedSubtitleExtractorTest {

    @Test
    @DisplayName("命令构造：读直链 + -map 0:s:N + -f srt + stdout")
    void buildCommandSrt() {
        List<String> cmd = EmbeddedSubtitleExtractor.buildCommand("ffmpeg", "http://s3/videos/a.mkv?sig=x", 2, "srt");
        assertEquals("ffmpeg", cmd.get(0));
        assertTrue(cmd.contains("-v") && cmd.contains("error"), "-v error");
        assertTrue(cmd.contains("-i") && cmd.contains("http://s3/videos/a.mkv?sig=x"), "输入=预签名直链");
        int mapIndex = cmd.indexOf("-map");
        assertEquals("0:s:2", cmd.get(mapIndex + 1), "字幕轨选择");
        assertEquals("srt", cmd.get(cmd.indexOf("-f") + 1), "默认 srt muxer");
        assertEquals("-", cmd.get(cmd.size() - 1), "输出走 stdout（无临时文件）");
    }

    @Test
    @DisplayName("命令构造：format=vtt → -f webvtt")
    void buildCommandVtt() {
        List<String> cmd = EmbeddedSubtitleExtractor.buildCommand("ffmpeg", "http://x", 0, "vtt");
        assertEquals("webvtt", cmd.get(cmd.indexOf("-f") + 1));
    }

    @Test
    @DisplayName("命令构造：负 track_index → 显式错误")
    void buildCommandRejectsNegativeIndex() {
        assertThrows(IllegalArgumentException.class,
                () -> EmbeddedSubtitleExtractor.buildCommand("ffmpeg", "http://x", -1, "srt"));
    }
}