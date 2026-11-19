package com.bb_docs.hermitix.media.net;

/**
 * HTTP Range 解析（bytes=start-end / bytes=start- / bytes=-suffix）。
 * 视频播放器与拖拽 seek 依赖此能力实现秒开与断点续传。
 * 冻结语义（04 §2.1）：200 全量 / 206 部分 / 416 越界 / HEAD 探测大小。
 */
public final class RangeSpec {

    private final long start;
    private final long end;   // 含端点

    private RangeSpec(long start, long end) {
        this.start = start;
        this.end = end;
    }

    public static RangeSpec parse(String header, long fileSize) {
        if (header == null || header.isBlank()) {
            return null;
        }
        String v = header.trim();
        if (!v.regionMatches(true, 0, "bytes=", 0, 6)) {
            return null;
        }
        // 多段 Range 只处理第一段（播放器极少使用多段）
        String spec = v.substring(6).split(",")[0].trim();
        if (spec.isEmpty()) {
            return null;
        }
        try {
            if (spec.startsWith("-")) {
                long suffix = Long.parseLong(spec.substring(1).trim());
                if (suffix <= 0 || fileSize <= 0) {
                    return null;
                }
                long start = Math.max(0, fileSize - suffix);
                return new RangeSpec(start, fileSize - 1);
            }
            int dash = spec.indexOf('-');
            if (dash < 0) {
                return null;
            }
            long start = Long.parseLong(spec.substring(0, dash).trim());
            String tail = spec.substring(dash + 1).trim();
            long end = tail.isEmpty() ? fileSize - 1 : Long.parseLong(tail);
            if (fileSize <= 0 || start < 0 || start >= fileSize || end < start) {
                return null;
            }
            if (end > fileSize - 1) {
                end = fileSize - 1;
            }
            return new RangeSpec(start, end);
        } catch (NumberFormatException e) {
            return null;
        }
    }

    public long start() { return start; }
    public long end() { return end; }

    public long length() { return end - start + 1; }

    public String s3Header() { return "bytes=" + start + "-" + end; }

    public String contentRange(long total) {
        return "bytes " + start + "-" + end + "/" + total;
    }
}
