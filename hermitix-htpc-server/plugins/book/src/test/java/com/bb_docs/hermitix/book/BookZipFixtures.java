package com.bb_docs.hermitix.book;

/**
 * 测试共享：内存 zip 构造（BOO-11 CBZ/EPUB 合成样本）。
 */
final class BookZipFixtures {

    private BookZipFixtures() {
    }

    /**
     * 按插入序构造 zip（LinkedHashMap 保序）；目录条目以尾部斜杠名给出。
     * STORED 模式 + 显式 size/CRC：真实 zip 工具对 STORED 条目在本地头写入实际 size，
     * ZipInputStream 方可回读（DEFLATED 流式条目本地头 size=-1）。
     */
    static byte[] zip(java.util.Map<String, byte[]> entries) throws java.io.IOException {
        java.io.ByteArrayOutputStream buf = new java.io.ByteArrayOutputStream();
        try (java.util.zip.ZipOutputStream zos = new java.util.zip.ZipOutputStream(buf)) {
            for (java.util.Map.Entry<String, byte[]> entry : entries.entrySet()) {
                boolean directory = entry.getKey().endsWith("/");
                byte[] data = directory ? new byte[0] : entry.getValue();
                java.util.zip.CRC32 crc = new java.util.zip.CRC32();
                crc.update(data);
                java.util.zip.ZipEntry ze = new java.util.zip.ZipEntry(entry.getKey());
                ze.setMethod(java.util.zip.ZipEntry.STORED);
                ze.setSize(data.length);
                ze.setCompressedSize(data.length);
                ze.setCrc(crc.getValue());
                zos.putNextEntry(ze);
                if (!directory) {
                    zos.write(data);
                }
                zos.closeEntry();
            }
        }
        return buf.toByteArray();
    }

    /** EPUB 形态合成样本：首条目 mimetype=application/epub+zip（嗅探判定依据）。 */
    static byte[] epubZip() throws java.io.IOException {
        java.util.Map<String, byte[]> entries = new java.util.LinkedHashMap<>();
        entries.put("mimetype", "application/epub+zip".getBytes(java.nio.charset.StandardCharsets.US_ASCII));
        return zip(entries);
    }
}
