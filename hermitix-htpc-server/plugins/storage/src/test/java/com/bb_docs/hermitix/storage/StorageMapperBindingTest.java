package com.bb_docs.hermitix.storage;

import com.bb_docs.hermitix.storage.mapper.StorageProfileMapper;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.time.LocalDateTime;
import java.util.List;
import java.util.Optional;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 第232轮：H2 真迁移 + 生产 mapper XML 绑定回归。
 * 防「addMapper 不自动加载 XML -> Invalid bound statement」复发（mapper 接口必须与 XML 同包同名）。
 */
class StorageMapperBindingTest {

    private StorageH2DataAccess data;
    private StorageProfileMapper mapper;

    @BeforeEach
    void setUp() {
        data = StorageH2DataAccess.start();
        data.migrate(List.of(StorageH2DataAccess.MIGRATION_LOCATION), StorageH2DataAccess.HISTORY_TABLE);
        data.registerMappers(List.of(StorageProfileMapper.class));
        mapper = data.mapper(StorageProfileMapper.class);
    }

    private StorageProfile profile(String name, String scope) {
        StorageProfile p = new StorageProfile();
        p.setId(UUID.randomUUID().toString());
        p.setName(name);
        p.setScope(scope);
        p.setEndpoint("http://rustfs:9000");
        p.setPublicEndpoint("http://10.110.120.10:19000");
        p.setBucket("hermitix-media");
        p.setAccessKey("ak");
        p.setSecretKey("sk");
        p.setPathStyle(true);
        p.setEnabled(true);
        p.setCreatedBy("tester");
        p.setCreatedAt(LocalDateTime.now());
        p.setUpdatedAt(LocalDateTime.now());
        return p;
    }

    @Test
    void insertAndFindBindsXml() {
        StorageProfile p = profile("local", StorageProfile.SCOPE_GLOBAL);
        assertEquals(1, mapper.insert(p));
        Optional<StorageProfile> found = mapper.findById(p.getId());
        assertTrue(found.isPresent(), "findById must bind (regression: Invalid bound statement)");
        assertEquals("local", found.get().getName());
        assertEquals("http://rustfs:9000", found.get().getEndpoint());
    }

    @Test
    void findAllAndFindByScopesWork() {
        mapper.insert(profile("g", StorageProfile.SCOPE_GLOBAL));
        mapper.insert(profile("v", "domain:vision"));
        assertEquals(2, mapper.findAll().size());
        assertEquals(1, mapper.findByScopes(List.of("domain:vision")).size());
        assertEquals(1, mapper.findByScopes(List.of(StorageProfile.SCOPE_GLOBAL)).size());
    }

    @Test
    void updateAndDeleteWork() {
        StorageProfile p = profile("edit-me", StorageProfile.SCOPE_GLOBAL);
        mapper.insert(p);
        p.setBucket("other-bucket");
        p.setUpdatedAt(LocalDateTime.now());
        assertEquals(1, mapper.update(p));
        assertEquals("other-bucket", mapper.findById(p.getId()).orElseThrow().getBucket());
        assertEquals(1, mapper.deleteById(p.getId()));
        assertTrue(mapper.findById(p.getId()).isEmpty());
    }
}
