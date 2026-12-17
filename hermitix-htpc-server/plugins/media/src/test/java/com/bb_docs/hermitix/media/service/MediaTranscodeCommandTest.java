package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.model.TranscodeProfile;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.nio.file.Path;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 媒体域声道切换·路径A（转码派生）：ffmpeg 命令组装 + 产物存储前缀 纯单测（不连库/不连 S3/不起进程）。
 *
 * <p>正例：带音轨序号 → -map 0:v:0 -map 0:a:<n> 插入位置正确（-i 之后、profile 参数之前）。
 * <p>负例：序号 null（普通转码，命令与既有形态逐字一致、无 -map）/ 负数（防御不映射，端点层已先拦 400）。
 * <p>前缀口径：transcodeStoragePrefix 是 worker 上传与 stream/play 读取的唯一事实源，派生产物独立前缀防覆盖。
 */
class MediaTranscodeCommandTest {

    private static TranscodeProfile hlsProfile() {
        TranscodeProfile p = new TranscodeProfile();
        p.setId("hls_720");
        p.setName("hls_720");
        p.setType("hls");
        p.setArgs("-vf scale=-2:720 -c:v libx264 -c:a aac");
        p.setContainerArgs("-f hls -hls_time 6 -hls_playlist_type vod -hls_segment_filename seg_%03d.ts");
        p.setOutputPath("index.m3u8");
        return p;
    }

    @Test
    @DisplayName("序号 null：命令与既有形态逐字一致（无 -map，profile 参数紧随 -i 输入）")
    void withoutAudioIndexCommandUnchanged() {
        List<String> cmd = MediaTranscodeService.buildFfmpegCommand(
                "http://s3/in.mp4", hlsProfile(), Path.of("/tmp/out"), null);
        assertEquals("ffmpeg", cmd.get(0));
        assertEquals("-y", cmd.get(1));
        assertEquals("-i", cmd.get(2));
        assertEquals("http://s3/in.mp4", cmd.get(3));
        assertFalse(cmd.contains("-map"), "普通转码不得带 -map（既有行为不变）");
        assertEquals("-vf", cmd.get(4), "profile 参数必须紧随输入（无 -map 插入）");
        String out = cmd.get(cmd.size() - 1).replace('\\', '/');
        assertTrue(out.endsWith("master.m3u8"), "hls 产物名仍为 master.m3u8: " + out);
    }

    @Test
    @DisplayName("序号 1：-map 0:v:0 + -map 0:a:1 插在 -i 之后、profile 参数之前")
    void withAudioIndexMapsVideoAndSelectedAudio() {
        List<String> cmd = MediaTranscodeService.buildFfmpegCommand(
                "http://s3/in.mkv", hlsProfile(), Path.of("/tmp/out"), 1);
        int iAt = cmd.indexOf("-i");
        assertEquals(2, iAt, "命令形态固定：[ffmpeg, -y, -i, <input>, ...]");
        assertEquals(List.of("-map", "0:v:0", "-map", "0:a:1"), cmd.subList(iAt + 2, iAt + 6),
                "显式 -map 后 ffmpeg 自动选流失效，视频必须显式映射，否则产物只剩音轨");
        assertEquals("-vf", cmd.get(iAt + 6), "profile 参数必须在 -map 之后");
    }

    @Test
    @DisplayName("序号 0 合法（-map 0:a:0）")
    void zeroIndexIsLegal() {
        List<String> cmd = MediaTranscodeService.buildFfmpegCommand(
                "http://s3/in.mkv", hlsProfile(), Path.of("/tmp/out"), 0);
        assertTrue(cmd.contains("0:a:0"), "音轨 0 是合法序号: " + cmd);
    }

    @Test
    @DisplayName("负数序号：防御性不映射（端点层 submit 已先拦 400/IAE，此处为最后一道防线）")
    void negativeIndexDefendsWithoutMap() {
        List<String> cmd = MediaTranscodeService.buildFfmpegCommand(
                "http://s3/in.mkv", hlsProfile(), Path.of("/tmp/out"), -1);
        assertFalse(cmd.contains("-map"), "负序号不得生成 -map 0:a:-1 这类非法命令");
    }

    @Test
    @DisplayName("产物前缀唯一事实源：普通与派生分前缀（同 profile 多音轨互不覆盖）")
    void storagePrefixSeparatesDerivedArtifacts() {
        assertEquals("transcode/item-1/hls_720/",
                MediaTranscodeService.transcodeStoragePrefix("item-1", "hls_720", null));
        assertEquals("transcode/item-1/hls_720@a1/",
                MediaTranscodeService.transcodeStoragePrefix("item-1", "hls_720", 1));
        assertEquals("transcode/item-1/hls_720@a0/",
                MediaTranscodeService.transcodeStoragePrefix("item-1", "hls_720", 0));
    }
}
