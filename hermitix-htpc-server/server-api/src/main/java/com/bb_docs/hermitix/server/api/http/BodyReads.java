package com.bb_docs.hermitix.server.api.http;

import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;

/**
 * 读取体尺寸守卫（07-内存治理方案 §3.4 P1-4「加尺寸上限」半边）：
 * 服务端原先 {@code readAllBytes} / 大 ByteArrayOutputStream 全量读出点无上限，
 * 损坏/越界对象会把整个 JVM 堆吃穿（OOM 不可恢复）。本类把上限收敛到单一常量：
 * 流式读取按块倍增、超限立即失败，堆占用封顶「上限 + 一块」；
 * 文件路径先查 {@link Files#size} 预检再读，杜绝先读后判。
 *
 * <p>上限取值 128MB 复用 D38 已裁决策（Netty {@code HttpObjectAggregator} 同值：
 * book 上传声明 100MB + 协议余量；vision/docs=50MB；media 大文件走 presign 直传 S3
 * 不经此链）。威胁模型=家庭内网（mDNS+PIN 配对），128MB/连接聚合适度。
 * 完整流式化（不经 byte[] 中转）需扩 raw 响应 API，属 D38 挂起的架构债，本轮不触。
 */
public final class BodyReads {

    /** 单次 raw 响应/对象读取的堆上限：128MB（D38 口径，与 Netty 聚合器同源）。 */
    public static final long MAX_RAW_BYTES = 128L * 1024 * 1024;

    /** 增长读的初始块；内部实现细节，非业务阈值。 */
    private static final int INITIAL_BUFFER_BYTES = 8 * 1024;

    private BodyReads() {
    }

    /**
     * 有界读流：超过 {@link #MAX_RAW_BYTES} 立即抛 {@link PayloadTooLargeException}，
     * 堆峰值封顶「上限 + 一块」，不会像 {@link InputStream#readAllBytes()} 一样无界倍增。
     */
    public static byte[] readAllBytes(InputStream in) throws IOException {
        if (in == null) {
            throw new IOException("输入流为空");
        }
        byte[] data = new byte[INITIAL_BUFFER_BYTES];
        int filled = 0;
        while (true) {
            if (filled == data.length) {
                if (data.length > MAX_RAW_BYTES) {
                    throw new PayloadTooLargeException(tooLargeMessage());
                }
                data = Arrays.copyOf(data, (int) Math.min(data.length * 2L, MAX_RAW_BYTES + 1));
            }
            int n = in.read(data, filled, data.length - filled);
            if (n < 0) {
                break;
            }
            filled += n;
        }
        return filled == data.length ? data : Arrays.copyOf(data, filled);
    }

    /**
     * 有界读文件：先查大小预检（不读即拒），再委托 {@link Files#readAllBytes}。
     * 读后仍有 raw 出口兜底复核（HttpResponseImpl），防读前后文件增长竞态。
     */
    public static byte[] readAllBytes(Path path) throws IOException {
        long size = Files.size(path);
        if (size > MAX_RAW_BYTES) {
            throw new PayloadTooLargeException(tooLargeMessage() + ": " + path);
        }
        return Files.readAllBytes(path);
    }

    private static String tooLargeMessage() {
        return "内容超过大小上限（" + MAX_RAW_BYTES + " 字节）";
    }
}