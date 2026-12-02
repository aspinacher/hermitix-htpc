package com.bb_docs.hermitix.server.api.http;

import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.RandomAccessFile;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Random;

import static org.junit.jupiter.api.Assertions.*;

/** BodyReads 有界读回归（P1-4）：小流精确读、超限即拒、路径预检拒大文件。 */
class BodyReadsTest {

    /** 跨初始块/倍增边界的混合内容（远超 8KB 初始块，触发两次增长）。 */
    @Test
    void streamUnderLimitReadsExactBytes() throws IOException {
        byte[] payload = new byte[8192 * 3 + 5];
        new Random(42).nextBytes(payload);
        byte[] out = BodyReads.readAllBytes(new ByteArrayInputStream(payload));
        assertArrayEquals(payload, out);
    }

    @Test
    void emptyStreamReturnsEmptyArray() throws IOException {
        assertArrayEquals(new byte[0], BodyReads.readAllBytes(new ByteArrayInputStream(new byte[0])));
    }

    /** 上限边界：恰达 128MB 放行（流生成式，测试侧不持有整块内存）。 */
    @Test
    void streamExactlyAtLimitPasses() throws IOException {
        byte[] out = BodyReads.readAllBytes(new BoundedInputStream(BodyReads.MAX_RAW_BYTES));
        assertEquals(BodyReads.MAX_RAW_BYTES, out.length);
    }

    /** 超 1 字节即拒——堆峰值封顶，杜绝无界倍增。 */
    @Test
    void streamOverLimitThrowsPayloadTooLarge() {
        PayloadTooLargeException ex = assertThrows(PayloadTooLargeException.class,
                () -> BodyReads.readAllBytes(new BoundedInputStream(BodyReads.MAX_RAW_BYTES + 1)));
        assertEquals(413, ex.httpStatus());
        assertEquals(ErrorCode.PAYLOAD_TOO_LARGE, ex.code());
    }

    /** 文件路径预检：稀疏大文件（不落真实块）也要先拒后读。 */
    @Test
    void pathOverLimitRejectsBeforeReading(@TempDir(factory = WorkspaceTempDir.class) Path dir) throws IOException {
        Path big = dir.resolve("sparse.bin");
        try (RandomAccessFile raf = new RandomAccessFile(big.toFile(), "rw")) {
            raf.setLength(BodyReads.MAX_RAW_BYTES + 1);
        }
        assertTrue(Files.size(big) > BodyReads.MAX_RAW_BYTES);
        PayloadTooLargeException ex = assertThrows(PayloadTooLargeException.class,
                () -> BodyReads.readAllBytes(big));
        assertEquals(413, ex.httpStatus());
    }

    /** 文件路径正常路径：内容原样返回。 */
    @Test
    void pathUnderLimitReadsFile(@TempDir(factory = WorkspaceTempDir.class) Path dir) throws IOException {
        Path file = dir.resolve("cover.png");
        byte[] png = new byte[]{(byte) 0x89, 'P', 'N', 'G', 0x0D, 0x0A, 0x1A, 0x0A};
        Files.write(file, png);
        assertArrayEquals(png, BodyReads.readAllBytes(file));
    }

    @Test
    void utf8TextRoundTripsThroughStreamRead() throws IOException {
        String text = "封面/photo 测试 ✓";
        byte[] out = BodyReads.readAllBytes(
                new ByteArrayInputStream(text.getBytes(StandardCharsets.UTF_8)));
        assertEquals(text, new String(out, StandardCharsets.UTF_8));
    }

    /** 按固定长度吐字节的流：不持有 payload 本体，避免测试堆常驻 128MB。 */
    private static final class BoundedInputStream extends InputStream {

        private final long total;
        private long served;

        private BoundedInputStream(long total) {
            this.total = total;
        }

        @Override
        public int read() {
            return served < total ? (int) (served++ & 0xFF) : -1;
        }

        @Override
        public int read(byte[] b, int off, int len) {
            if (served >= total) {
                return -1;
            }
            int n = (int) Math.min(len, total - served);
            for (int i = 0; i < n; i++) {
                b[off + i] = (byte) (served++ & 0xFF);
            }
            return n;
        }
    }
}