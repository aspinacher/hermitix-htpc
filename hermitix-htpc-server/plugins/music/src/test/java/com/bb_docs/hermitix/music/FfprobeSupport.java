package com.bb_docs.hermitix.music;

import org.junit.jupiter.api.Assumptions;

import java.util.concurrent.TimeUnit;

/**
 * 测试辅助：ffprobe 二进制可用性（BE-02 后时长解析依赖真实 ffprobe；缺失时跳过相关测试而非失败）。
 */
final class FfprobeSupport {

    private static Boolean cached;

    private FfprobeSupport() {
    }

    static synchronized boolean available() {
        if (cached == null) {
            try {
                Process process = new ProcessBuilder("ffprobe", "-version").redirectErrorStream(true).start();
                process.getInputStream().readAllBytes();
                cached = process.waitFor(10, TimeUnit.SECONDS) && process.exitValue() == 0;
            } catch (java.io.IOException missing) {
                cached = false;
            } catch (InterruptedException interrupted) {
                Thread.currentThread().interrupt();
                cached = false;
            }
        }
        return cached;
    }

    static void assumeAvailable() {
        Assumptions.assumeTrue(available(), "ffprobe 不在 PATH——跳过时长解析测试");
    }
}