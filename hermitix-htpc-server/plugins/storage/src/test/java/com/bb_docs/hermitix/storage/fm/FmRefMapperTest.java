package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.storage.fm.mapper.FmRefMapper;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * V3 migration + FmRefMapper binding regression (H2 real migrations, same convention as
 * FmRecycleMapperTest): insert/findByLocator/listByKey/listByEntity/delete/count all bind to the
 * XML, and the unique locator index rejects a duplicate (uk_fm_ref_locator).
 */
class FmRefMapperTest {

    private FmH2DataAccess data;
    private FmRefMapper mapper;

    @BeforeEach
    void setUp() {
        data = FmH2DataAccess.start();
        data.migrate(List.of(FmH2DataAccess.MIGRATION_LOCATION), FmH2DataAccess.HISTORY_TABLE);
        data.registerMappers(List.of(FmRefMapper.class));
        data.assertMappersRegistered(List.of(FmRefMapper.class));
        mapper = data.mapper(FmRefMapper.class);
    }

    private FmRefEntry ref(String bucket, String key, String domain, String entity, String role) {
        FmRefEntry e = new FmRefEntry();
        e.setId(UUID.randomUUID().toString());
        e.setProfileId("p1");
        e.setBucket(bucket);
        e.setObjectKey(key);
        e.setRefDomain(domain);
        e.setRefEntityId(entity);
        e.setRefRole(role);
        e.setCreatedBy("tester");
        e.setCreatedAt(LocalDateTime.now());
        return e;
    }

    @Test
    @DisplayName("V3 migration applied; insert + findByLocator bind to the XML")
    void insertAndFindBindsXml() {
        FmRefEntry e = ref("family", "photos/a.jpg", "media", "item-1", "source");
        assertEquals(1, mapper.insert(e));
        FmRefEntry found = mapper.findByLocator("family", "photos/a.jpg", "media", "item-1");
        assertNotNull(found, "findByLocator must bind (regression: Invalid bound statement)");
        assertEquals(e.getId(), found.getId());
        assertEquals("source", found.getRefRole());
        assertEquals("tester", found.getCreatedBy());
        assertNull(mapper.findByLocator("family", "photos/a.jpg", "music", "item-1"));
    }

    @Test
    @DisplayName("uk_fm_ref_locator rejects a duplicate locator (unique index enforced)")
    void uniqueLocatorEnforced() {
        mapper.insert(ref("family", "photos/a.jpg", "media", "item-1", "source"));
        assertThrows(RuntimeException.class,
                () -> mapper.insert(ref("family", "photos/a.jpg", "media", "item-1", "output")),
                "duplicate locator must violate uk_fm_ref_locator");
        // same entity, different domain is a distinct locator (allowed)
        assertEquals(1, mapper.insert(ref("family", "photos/a.jpg", "vision", "item-1", "source")));
    }

    @Test
    @DisplayName("listByKey / listByEntity / countByKey scopes")
    void listScopes() {
        mapper.insert(ref("family", "photos/a.jpg", "media", "item-1", "source"));
        mapper.insert(ref("family", "photos/a.jpg", "vision", "item-2", "derived"));
        mapper.insert(ref("family", "photos/b.jpg", "media", "item-1", "output"));
        assertEquals(2, mapper.listByKey("family", "photos/a.jpg").size());
        assertEquals(1, mapper.listByKey("family", "photos/b.jpg").size());
        assertEquals(2, mapper.listByEntity("media", "item-1").size());
        assertEquals(1, mapper.listByEntity("vision", "item-2").size());
        assertEquals(2, mapper.countByKey("family", "photos/a.jpg"));
        assertEquals(0, mapper.countByKey("family", "missing.jpg"));
        assertTrue(mapper.listByEntity("music", "nope").isEmpty());
    }

    @Test
    @DisplayName("deleteByLocator removes exactly one locator row")
    void deleteByLocator() {
        mapper.insert(ref("family", "photos/a.jpg", "media", "item-1", "source"));
        mapper.insert(ref("family", "photos/a.jpg", "vision", "item-2", "source"));
        assertEquals(1, mapper.deleteByLocator("family", "photos/a.jpg", "media", "item-1"));
        assertEquals(0, mapper.deleteByLocator("family", "photos/a.jpg", "media", "item-1"));
        assertEquals(1, mapper.countByKey("family", "photos/a.jpg"));
    }
}
