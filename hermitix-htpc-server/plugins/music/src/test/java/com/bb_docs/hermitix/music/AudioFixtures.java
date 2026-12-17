package com.bb_docs.hermitix.music;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;

import static org.junit.jupiter.api.Assertions.assertNotNull;

/**
 * 测试辅助：读取 src/test/resources/audio 下提交的 ffmpeg 生成的真实音频样本（2 秒正弦）。
 */
final class AudioFixtures {

    private AudioFixtures() {
    }

    static byte[] load(String name) {
        try (InputStream stream = AudioFixtures.class.getResourceAsStream("/audio/" + name)) {
            assertNotNull(stream, "fixture 必须存在: /audio/" + name);
            ByteArrayOutputStream sink = new ByteArrayOutputStream();
            stream.transferTo(sink);
            return sink.toByteArray();
        } catch (IOException error) {
            throw new IllegalStateException("cannot read fixture /audio/" + name, error);
        }
    }
}