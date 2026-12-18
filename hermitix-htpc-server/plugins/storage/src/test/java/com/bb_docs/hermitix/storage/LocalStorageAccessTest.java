package com.bb_docs.hermitix.storage;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.ErrorCode;
import org.junit.jupiter.api.Assumptions;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 第292轮：LocalStorageAccess 回环——put/get/delete/list/exists（临时目录夹具）、
 * 读回校验（外部改动→哈希拒读）、对象键白名单（.. / 反斜杠 / 绝对路径 / 控制字符）、
 * 符号链接逃逸 403（平台不支持符号链接时 skip）、presign 形态。
 */
class LocalStorageAccessTest {

    @TempDir
    Path root;

    private StorageProfile profile;
    private LocalStorageAccess access;

    @BeforeEach
    void setUp() {
        profile = new StorageProfile();
        profile.setId("local-test-1");
        profile.setName("disk");
        profile.setScope(StorageProfile.SCOPE_GLOBAL);
        profile.setType(StorageProfile.TYPE_LOCAL);
        profile.setLocalPath(root.toString());
        access = new LocalStorageAccess(profile, "http://localhost:8080", null);
    }

    private static StorageProfile profileAt(Path dir) {
        StorageProfile p = new StorageProfile();
        p.setId("p");
        p.setName("disk");
        p.setScope(StorageProfile.SCOPE_GLOBAL);
        p.setType(StorageProfile.TYPE_LOCAL);
        p.setLocalPath(dir.toString());
        return p;
    }

    // ---------------------------------------------------------------- round-trip

    @Test
    @DisplayName("put→get 回环：字节一致、文件落 local_path/<key>、sidecar 落 .storage-meta/")
    void putGetRoundTrip() throws Exception {
        byte[] content = "hello local storage".getBytes(StandardCharsets.UTF_8);
        access.put("album/a1/photo.jpg", content, "image/jpeg");
        assertTrue(Files.isRegularFile(root.resolve("album/a1/photo.jpg")), "文件按 键=前缀+对象键 落盘");
        assertTrue(Files.isRegularFile(root.resolve(".storage-meta/album/a1/photo.jpg.sha256")), "sidecar 就位");
        assertArrayEquals(content, access.get("album/a1/photo.jpg"));
    }

    @Test
    @DisplayName("读回校验：外部改动文件后 get 拒读（哈希不一致）")
    void tamperedFileRejected() throws Exception {
        access.put("a.bin", "original".getBytes(StandardCharsets.UTF_8), null);
        Files.writeString(root.resolve("a.bin"), "tampered!".repeat(100));
        ApiException failure = assertThrows(ApiException.class, () -> access.get("a.bin"));
        assertEquals(ErrorCode.INTERNAL, failure.code());
        assertTrue(failure.getMessage().contains("校验失败"), failure.getMessage());
    }

    @Test
    @DisplayName("get 不存在对象 → 404；exists 一致")
    void missingObjectNotFound() {
        assertFalse(access.exists("nope.bin"));
        ApiException failure = assertThrows(ApiException.class, () -> access.get("nope.bin"));
        assertEquals(ErrorCode.NOT_FOUND, failure.code());
    }

    @Test
    @DisplayName("delete：文件+sidecar 移除；重复删除幂等（S3 语义）")
    void deleteRemovesAndIsIdempotent() throws Exception {
        access.put("gone.bin", "x".getBytes(StandardCharsets.UTF_8), null);
        assertTrue(access.exists("gone.bin"));
        access.delete("gone.bin");
        assertFalse(Files.exists(root.resolve("gone.bin")));
        assertFalse(Files.exists(root.resolve(".storage-meta/gone.bin.sha256")));
        access.delete("gone.bin");
        assertFalse(access.exists("gone.bin"));
    }

    @Test
    @DisplayName("list：前缀过滤、键含前缀、字典序、.storage-meta/ 不返回")
    void listFiltersAndSorts() {
        access.put("photos/b.jpg", new byte[]{2}, null);
        access.put("photos/a.jpg", new byte[]{1}, null);
        access.put("docs/c.txt", new byte[]{3}, null);
        List<LocalStorageAccess.LocalObject> all = access.list("", 10);
        assertEquals(List.of("docs/c.txt", "photos/a.jpg", "photos/b.jpg"),
                all.stream().map(LocalStorageAccess.LocalObject::key).toList());
        List<LocalStorageAccess.LocalObject> photos = access.list("photos/", 10);
        assertEquals(List.of("photos/a.jpg", "photos/b.jpg"),
                photos.stream().map(LocalStorageAccess.LocalObject::key).toList());
        assertTrue(all.stream().noneMatch(o -> o.key().startsWith(".storage-meta/")), "sidecar 不暴露");
        assertEquals(1, photos.get(0).size(), "photos/a.jpg = 1 字节");
    }

    @Test
    @DisplayName("list maxKeys 截断生效")
    void listRespectsLimit() {
        access.put("m1.bin", new byte[]{1}, null);
        access.put("m2.bin", new byte[]{2}, null);
        access.put("m3.bin", new byte[]{3}, null);
        assertEquals(2, access.list("", 2).size());
    }

    // ---------------------------------------------------------------- traversal defense

    @Test
    @DisplayName("对象键白名单：.. / 反斜杠 / 绝对路径 / 控制字符 / 保留前缀一律 422")
    void keyWhitelistRejects() {
        for (String bad : List.of("../evil", "a/../../evil", "a\\b", "/etc/passwd",
                "bad\u0000key", ".storage-meta/x", "C:\\windows")) {
            ApiException failure = assertThrows(ApiException.class, () -> access.get(bad),
                    "must reject: " + bad);
            assertEquals(ErrorCode.VALIDATION, failure.code(), "must reject: " + bad);
            assertThrows(ApiException.class, () -> access.put(bad, new byte[]{1}, null),
                    "put must reject too: " + bad);
            assertThrows(ApiException.class, () -> access.delete(bad), "delete must reject: " + bad);
            assertThrows(ApiException.class, () -> access.exists(bad), "exists must reject: " + bad);
        }
    }

    @Test
    @DisplayName("符号链接逃逸：根内 symlink 指向根外 → 403（平台不支持符号链接则 skip）")
    void symlinkEscapeForbidden() throws Exception {
        Path outside = Files.createTempDirectory("local-storage-outside");
        Path inside = root.resolve("linked");
        try {
            Files.createSymbolicLink(inside, outside);
        } catch (Exception unsupported) {
            Assumptions.assumeTrue(false, "平台不支持符号链接，skip: " + unsupported.getMessage());
        }
        try {
            ApiException failure = assertThrows(ApiException.class,
                    () -> access.get("linked/secret.txt"));
            assertEquals(ErrorCode.FORBIDDEN, failure.code(), failure.getMessage());
            // put 同拒（写路径与读路径同口径）
            ApiException putFailure = assertThrows(ApiException.class,
                    () -> access.put("linked/new.txt", new byte[]{1}, null));
            assertEquals(ErrorCode.FORBIDDEN, putFailure.code());
        } finally {
            Files.deleteIfExists(inside);
        }
    }

    // ---------------------------------------------------------------- presign / meta

    @Test
    @DisplayName("presignGet=本地端点等价 URL（含 profileId 与编码键）；presignPut 不支持（422）")
    void presignShapes() {
        String url = access.presignGet("album/a1/photo.jpg", 900);
        assertTrue(url.startsWith("http://localhost:8080/api/storage/local/object?"), url);
        assertTrue(url.contains("profileId=local-test-1"), url);
        assertTrue(url.contains("key=album%2Fa1%2Fphoto.jpg"), url);
        ApiException failure = assertThrows(ApiException.class, () -> access.presignPut("k", 60));
        assertEquals(ErrorCode.VALIDATION, failure.code());
    }

    @Test
    @DisplayName("bucket()=null（LOCAL 无桶）；publicEndpoint()=端点基址（尾斜杠归一）")
    void bucketAndPublicEndpoint() {
        assertNull(access.bucket());
        assertEquals("http://localhost:8080", access.publicEndpoint());
        LocalStorageAccess trailing = new LocalStorageAccess(profileAt(root), "http://h:1/", null);
        assertEquals("http://h:1", trailing.publicEndpoint());
    }
}