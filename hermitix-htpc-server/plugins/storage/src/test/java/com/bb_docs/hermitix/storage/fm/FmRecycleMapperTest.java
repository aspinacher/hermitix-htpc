package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.storage.fm.mapper.FmRecycleMapper;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * V2 migration + FmRecycleMapper binding regression (H2 real migrations, same convention as
 * StorageMapperBindingTest): insert/find/list/restore/purge/expiry all bind to the XML.
 */
class FmRecycleMapperTest {

    private FmH2DataAccess data;
    private FmRecycleMapper mapper;

    @BeforeEach
    void setUp() {
        data = FmH2DataAccess.start();
        data.migrate(List.of(FmH2DataAccess.MIGRATION_LOCATION), FmH2DataAccess.HISTORY_TABLE);
        data.registerMappers(List.of(FmRecycleMapper.class));
        data.assertMappersRegistered(List.of(FmRecycleMapper.class));
        mapper = data.mapper(FmRecycleMapper.class);
    }

    private FmRecycleEntry entry(String profileId, String key, LocalDateTime deletedAt, LocalDateTime purgeAfter) {
        FmRecycleEntry e = new FmRecycleEntry();
        e.setId(UUID.randomUUID().toString());
        e.setProfileId(profileId);
        e.setBucket("family");
        e.setObjectKey(key);
        e.setTrashKey(FmKeys.trashKey(e.getId(), key));
        e.setSizeBytes(1024);
        e.setContentType("image/jpeg");
        e.setEtag("etag-1");
        e.setDeletedBy("tester");
        e.setDeletedAt(deletedAt);
        e.setPurgeAfter(purgeAfter);
        return e;
    }

    @Test
    @DisplayName("V2 migration applied; insert + findActiveById bind")
    void insertAndFindBindsXml() {
        FmRecycleEntry e = entry("p1", "photos/a.jpg", LocalDateTime.now(), LocalDateTime.now().plusDays(30));
        assertEquals(1, mapper.insert(e));
        var found = mapper.findActiveById(e.getId());
        assertTrue(found.isPresent(), "findActiveById must bind (regression: Invalid bound statement)");
        assertEquals("photos/a.jpg", found.get().getObjectKey());
        assertEquals("family", found.get().getBucket());
        assertEquals(1024, found.get().getSizeBytes());
    }

    @Test
    @DisplayName("listActive + keyPrefix filter + countActive")
    void listActiveWithPrefixFilter() {
        LocalDateTime now = LocalDateTime.now();
        mapper.insert(entry("p1", "photos/a.jpg", now, now.plusDays(30)));
        mapper.insert(entry("p1", "photos/sub/b.jpg", now, now.plusDays(30)));
        mapper.insert(entry("p1", "docs/c.pdf", now, now.plusDays(30)));
        mapper.insert(entry("p2", "photos/a.jpg", now, now.plusDays(30)));
        assertEquals(3, mapper.listActive("p1", "family", "", 50, 0).size());
        assertEquals(2, mapper.listActive("p1", "family", "photos/", 50, 0).size());
        assertEquals(1, mapper.listActive("p1", "family", "photos/sub/", 50, 0).size());
        assertEquals(3, mapper.countActive("p1", "family", ""));
        // paging
        assertEquals(1, mapper.listActive("p1", "family", "", 1, 1).size());
    }

    @Test
    @DisplayName("markRestored / markPurged remove row from active views")
    void restoreAndPurgeMarks() {
        LocalDateTime now = LocalDateTime.now();
        FmRecycleEntry e = entry("p1", "x.jpg", now, now.plusDays(30));
        mapper.insert(e);
        assertEquals(1, mapper.markRestored(e.getId(), now, "x.jpg"));
        assertTrue(mapper.findActiveById(e.getId()).isEmpty(), "restored row must leave active view");
        FmRecycleEntry e2 = entry("p1", "y.jpg", now, now.plusDays(30));
        mapper.insert(e2);
        assertEquals(1, mapper.markPurged(e2.getId(), now));
        assertTrue(mapper.findActiveById(e2.getId()).isEmpty(), "purged row must leave active view");
        // restored/purged rows leave the active view (rows themselves kept as audit trail)
        assertTrue(mapper.listActiveAll("p1", "family").isEmpty());
    }

    @Test
    @DisplayName("findExpired returns only past-due active rows")
    void findExpiredScope() {
        LocalDateTime now = LocalDateTime.now();
        FmRecycleEntry expired = entry("p1", "old.jpg", now.minusDays(31), now.minusDays(1));
        mapper.insert(expired);
        FmRecycleEntry fresh = entry("p1", "new.jpg", now, now.plusDays(30));
        mapper.insert(fresh);
        FmRecycleEntry restoredOld = entry("p1", "restored.jpg", now.minusDays(40), now.minusDays(10));
        mapper.insert(restoredOld);
        mapper.markRestored(restoredOld.getId(), now.minusDays(35), "restored.jpg");
        List<FmRecycleEntry> expiredRows = mapper.findExpired(now, 500);
        assertEquals(1, expiredRows.size());
        assertEquals("old.jpg", expiredRows.get(0).getObjectKey());
    }
}
