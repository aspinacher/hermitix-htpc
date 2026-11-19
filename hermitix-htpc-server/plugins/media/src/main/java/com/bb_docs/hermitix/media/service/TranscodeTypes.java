package com.bb_docs.hermitix.media.service;

import com.bb_docs.hermitix.media.model.TranscodeProfile;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * 转码输出类型 + 内置 profile 唯一代码事实源（M-5 修复）。
 *
 * <p>三处合一：本类 BUILTINS == V4 迁移种子（db/migration/V4__transcode_profile.sql）==
 * 启动 ensureBuiltins 写入 DB 的行。旧死代码 TranscodeProfiles.load/defaults（5 个默认、
 * 与 V4/Service 不一致）已删除；一致性由 ProfileConsistencyTest 对三者逐字段断言。
 */
public final class TranscodeTypes {

    /** 输出形态：决定输出路径模板与容器默认参数 */
    public enum Type {
        /** 单文件封装（如 mp4/mkv），默认输出 output.mp4 */
        MP4("mp4", List.of(), "output.mp4"),
        /** HLS 分片，默认输出 index.m3u8 + seg_%03d.ts */
        HLS("hls",
                List.of("-f", "hls", "-hls_time", "6", "-hls_playlist_type", "vod",
                        "-hls_segment_filename", "seg_%03d.ts"),
                "index.m3u8"),
        /** 帧序列（缩略图/截图），默认输出 frames/%04d.jpg */
        FRAMES("frames", List.of(), "frames/%04d.jpg");

        private final String key;
        private final List<String> containerArgs;
        private final String defaultOutput;

        Type(String key, List<String> containerArgs, String defaultOutput) {
            this.key = key;
            this.containerArgs = containerArgs;
            this.defaultOutput = defaultOutput;
        }

        public String key() { return key; }
        public List<String> containerArgs() { return containerArgs; }
        public String defaultOutput() { return defaultOutput; }

        public static Type parse(String s) {
            String v = s == null ? "" : s.trim().toLowerCase(Locale.ROOT);
            for (Type t : values()) {
                if (t.key.equals(v)) return t;
            }
            throw new IllegalArgumentException("未知转码类型: " + s + "（可用: mp4|hls|frames）");
        }
    }

    private TranscodeTypes() {
    }

    /** 内置 profile（顺序即 API 列表默认顺序；字段与 V4 种子逐字一致） */
    public static Map<String, TranscodeProfile> builtins() {
        Map<String, TranscodeProfile> m = new LinkedHashMap<>();
        m.put("faststart", profile("faststart", "mp4", "-c copy -movflags +faststart", null, "output.mp4", null));
        m.put("hls_1080", profile("hls_1080", "hls", "-vf scale=-2:1080 -c:v libx264 -b:v 4M -c:a aac -b:a 128k", null, "index.m3u8", null));
        m.put("hls_720", profile("hls_720", "hls", "-vf scale=-2:720 -c:v libx264 -b:v 2M -c:a aac -b:a 128k", null, "index.m3u8", null));
        m.put("hls_480", profile("hls_480", "hls", "-vf scale=-2:480 -c:v libx264 -b:v 1M -c:a aac -b:a 96k", null, "index.m3u8", null));
        m.put("hls_360", profile("hls_360", "hls", "-vf scale=-2:360 -c:v libx264 -b:v 800k -c:a aac -b:a 64k", null, "index.m3u8", null));
        m.put("hls_240", profile("hls_240", "hls", "-vf scale=-2:240 -c:v libx264 -b:v 400k -c:a aac -b:a 64k", null, "index.m3u8", null));
        m.put("thumb", profile("thumb", "frames",
                "-vf select='not(mod(n,300))',scale=320:-1 -vsync vfr", null, "frames/%04d.jpg", null));
        m.put("adaptive", profile("adaptive", "hls", null, null, "master.m3u8", "hls_480,hls_360,hls_240"));
        return m;
    }

    private static TranscodeProfile profile(String id, String type, String args,
                                            String containerArgs, String output, String variants) {
        TranscodeProfile p = new TranscodeProfile();
        p.setId(id);
        p.setName(id);
        p.setType(type);
        p.setArgs(args);
        p.setContainerArgs(containerArgs);
        p.setOutputPath(output);
        p.setVariants(variants);
        p.setBuiltin(true);
        return p;
    }
}
