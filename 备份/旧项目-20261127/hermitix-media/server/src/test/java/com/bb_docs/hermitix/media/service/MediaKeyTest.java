package com.bb_docs.hermitix.media.service;

import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/** 对象键识别与标题清洗测试（库扫描与元数据搜索都依赖它） */
class MediaKeyTest {

    @Test
    @DisplayName("识别常见视频后缀")
    void videoExtensions() {
        assertTrue(MediaKey.isVideo("videos/a.mp4"));
        assertTrue(MediaKey.isVideo("videos/a.MKV"));
        assertTrue(MediaKey.isVideo("电影/流浪地球.mov"));
        assertTrue(MediaKey.isVideo("a/b/c.webm"));
    }

    @Test
    @DisplayName("忽略非视频、目录、转码产物与临时目录")
    void nonVideo() {
        assertFalse(MediaKey.isVideo("videos/a.jpg"));
        assertFalse(MediaKey.isVideo("videos/a.srt"));
        assertFalse(MediaKey.isVideo("videos/"));
        assertFalse(MediaKey.isVideo(null));
        assertFalse(MediaKey.isVideo(""));
        assertFalse(MediaKey.isVideo("transcode/1/faststart/output.mp4"));
        assertFalse(MediaKey.isVideo("videos/transcode/a.mp4"));
        assertFalse(MediaKey.isVideo("videos/thumbs/0001.jpg"));
        assertFalse(MediaKey.isVideo("tmp/a.mp4"));
    }

    @Test
    @DisplayName("文件名与词干提取")
    void stem() {
        assertEquals("a.mp4", MediaKey.fileName("videos/sub/a.mp4"));
        assertEquals("a.mp4", MediaKey.fileName("a.mp4"));
        assertEquals("流浪地球", MediaKey.stem("电影/流浪地球.mp4"));
        assertEquals("noext", MediaKey.stem("noext"));
        assertEquals("", MediaKey.extension("noext"));
        assertEquals("mp4", MediaKey.extension("A.MP4"));
    }

    @Test
    @DisplayName("标题清洗：去掉发布组、分辨率、编码等噪点")
    void titleCleanup() {
        assertEquals("流浪地球", MediaKey.titleFrom("流浪地球.2019.1080p.BluRay.x265.mkv"));
        assertEquals("Interstellar", MediaKey.titleFrom("[GROUP] Interstellar (2014) [1080p][x264][AAC].mp4"));
        assertTrue(MediaKey.titleFrom("").isEmpty());
        assertEquals("简简单单", MediaKey.titleFrom("简简单单.mp4"));
    }
}
