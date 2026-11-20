package com.bb_docs.hermitix.media;

import com.bb_docs.hermitix.media.mapper.MediaMappers;
import com.bb_docs.hermitix.media.model.TranscodeProfile;
import com.bb_docs.hermitix.media.service.TranscodeProfileService;
import com.bb_docs.hermitix.media.service.TranscodeTypes;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.stream.Collectors;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 内置转码 profile 唯一来源：代码 TranscodeTypes、V4 迁移种子、DB 行三者必须一致，且不得重复。
 */
class TranscodeProfileServiceTest {

    private static final Set<String> BUILTIN_IDS = Set.of(
            "adaptive", "faststart", "hls_1080", "hls_240", "hls_360", "hls_480", "hls_720", "thumb");

    private MediaH2DataAccess data;

    @BeforeEach
    void setUp() {
        data = MediaH2DataAccess.start();
        data.registerMappers(MediaMappers.all());
        data.assertMappersRegistered(MediaMappers.all());
        data.migrate(List.of(MediaH2DataAccess.MIGRATION_LOCATION), MediaH2DataAccess.HISTORY_TABLE);
    }

    @AfterEach
    void tearDown() {
        if (data != null) {
            data.close();
        }
    }

    @Test
    void codeDefinesExactlyEightBuiltins() {
        Map<String, TranscodeProfile> builtins = TranscodeTypes.builtins();
        assertEquals(8, builtins.size(), "内置 profile 必须恰好 8 个");
        assertEquals(BUILTIN_IDS, builtins.keySet());
        builtins.forEach((id, profile) -> {
            assertEquals(id, profile.getId());
            assertEquals(id, profile.getName());
            assertTrue(profile.isBuiltin(), id + " 必须是内置 profile");
        });
    }

    @Test
    void databaseContainsOnlyOneCopyOfTheBuiltins() {
        TranscodeProfileService service = new TranscodeProfileService(data);
        List<TranscodeProfile> profiles = service.list();

        assertEquals(8, profiles.size(), "DB 只应存在一份内置 profile 集合");
        assertEquals(BUILTIN_IDS, profiles.stream().map(TranscodeProfile::getId).collect(Collectors.toSet()));
        assertEquals(8, profiles.stream().filter(TranscodeProfile::isBuiltin).count());

        Map<String, TranscodeProfile> byId = profiles.stream()
                .collect(Collectors.toMap(TranscodeProfile::getId, p -> p));
        TranscodeTypes.builtins().forEach((id, expected) -> {
            TranscodeProfile actual = byId.get(id);
            assertNotNull(actual, "DB 缺少内置 profile: " + id);
            assertEquals(expected.getType(), actual.getType());
            assertEquals(expected.getArgs(), actual.getArgs());
            assertEquals(expected.getContainerArgs(), actual.getContainerArgs());
            assertEquals(expected.getOutputPath(), actual.getOutputPath());
            assertEquals(expected.getVariants(), actual.getVariants());
        });

        // 再次构造服务（ensureBuiltins 兜底）不得产生重复默认集
        new TranscodeProfileService(data);
        assertEquals(8, service.list().size(), "重复初始化不得插入重复 profile");
    }

    @Test
    void resolvesByIdAndName() {
        TranscodeProfileService service = new TranscodeProfileService(data);
        assertNotNull(service.resolve("hls_720"));
        assertNotNull(service.resolve("adaptive"));
        assertNull(service.resolve("not-exist"));
        assertNull(service.resolve("  "));
        assertNull(service.resolve(null));
    }

    @Test
    void customProfileLifecycleAndBuiltinProtection() {
        TranscodeProfileService service = new TranscodeProfileService(data);

        TranscodeProfile created = service.create("custom_hd", "hls", "-c:v libx264", null, "out.m3u8");
        assertNotNull(created);
        assertEquals(9, service.list().size());
        assertEquals("custom_hd", created.getName());
        assertFalse(created.isBuiltin());

        assertTrue(service.delete(created.getId()));
        assertEquals(8, service.list().size());
        assertFalse(service.delete("adaptive"), "内置 profile 不可删除");
    }
}
