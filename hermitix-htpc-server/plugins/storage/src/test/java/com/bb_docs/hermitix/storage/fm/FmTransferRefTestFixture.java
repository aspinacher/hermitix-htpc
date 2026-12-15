package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.storage.StorageProfile;
import com.bb_docs.hermitix.storage.StorageProfiles;
import com.bb_docs.hermitix.storage.mapper.StorageProfileMapper;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.time.LocalDateTime;
import java.util.List;
import java.util.UUID;

/**
 * Storage-domain batch test fixture (FM-07 transfer credentials + FM-19 refs): H2 with the real
 * V1+V2+V3 migrations, seeded global storage profile, in-memory S3 store, and the full /api/file
 * surface wired over FmTestRouter — fm-console batch routes first (registration order preserved,
 * guards against shadowing in both directions). Reuses the fm-console batch test infrastructure
 * read-only; this file is additive (new file, none of theirs modified).
 */
final class FmTransferRefTestFixture implements AutoCloseable {

    static final String BUCKET = "family";
    static final String PUBLIC_ENDPOINT = "http://10.110.120.10:19000";

    final FmH2DataAccess data;
    final FmTestAuthService auth;
    final FmTestContext ctx;
    final StorageProfiles profiles;
    final InMemoryFmStore store;
    final FmService fm;
    final FmUsageService usage;
    final FmRefService refs;
    final FmTransferService transfer;
    final FmTestRouter router;
    final String profileId;

    private static final ObjectMapper JSON = new ObjectMapper();

    private FmTransferRefTestFixture(FmH2DataAccess data, FmTestAuthService auth, FmTestContext ctx,
                                     StorageProfiles profiles, InMemoryFmStore store, String profileId) {
        this.data = data;
        this.auth = auth;
        this.ctx = ctx;
        this.profiles = profiles;
        this.store = store;
        this.profileId = profileId;
        this.fm = new FmService(profiles, data, pid -> store);
        this.usage = new FmUsageService(fm);
        this.refs = new FmRefService(data, profiles);
        this.fm.attachRefService(this.refs);
        this.transfer = new FmTransferService(profiles, ctx);
        this.router = new FmTestRouter();
        FmEndpoints.register(router, ctx, fm, usage);
        FmTransferEndpoints.register(router, ctx, transfer);
        FmRefEndpoints.register(router, ctx, refs);
    }

    static FmTransferRefTestFixture start() {
        FmH2DataAccess data = FmH2DataAccess.start();
        data.migrate(List.of(FmH2DataAccess.MIGRATION_LOCATION), FmH2DataAccess.HISTORY_TABLE);
        data.registerMappers(List.of(StorageProfileMapper.class,
                com.bb_docs.hermitix.storage.fm.mapper.FmRecycleMapper.class,
                com.bb_docs.hermitix.storage.fm.mapper.FmRefMapper.class));
        data.assertMappersRegistered(List.of(StorageProfileMapper.class,
                com.bb_docs.hermitix.storage.fm.mapper.FmRecycleMapper.class,
                com.bb_docs.hermitix.storage.fm.mapper.FmRefMapper.class));
        FmTestAuthService auth = new FmTestAuthService();
        auth.withPrincipal(FmTestAuthService.admin("root"));
        FmTestContext ctx = new FmTestContext(auth);
        StorageProfiles profiles = new StorageProfiles(data, ctx);
        StorageProfile p = new StorageProfile();
        p.setId(UUID.randomUUID().toString());
        p.setName("rustfs-test");
        p.setScope(StorageProfile.SCOPE_GLOBAL);
        p.setEndpoint("http://rustfs:9000");
        p.setPublicEndpoint(PUBLIC_ENDPOINT);
        p.setBucket(BUCKET);
        p.setAccessKey("ak");
        p.setSecretKey("sk");
        p.setPathStyle(true);
        p.setEnabled(true);
        p.setCreatedBy("tester");
        p.setCreatedAt(LocalDateTime.now());
        p.setUpdatedAt(LocalDateTime.now());
        data.mapper(StorageProfileMapper.class).insert(p);
        InMemoryFmStore store = new InMemoryFmStore();
        return new FmTransferRefTestFixture(data, auth, ctx, profiles, store, p.getId());
    }

    /** Dispatch a request; ApiException is captured into the result instead of thrown. */
    Result call(String method, String path, String query, String bodyJson) throws Exception {
        FmTestExchange exchange = new FmTestExchange(method, path, query, bodyJson);
        try {
            router.dispatch(exchange);
            return new Result(exchange.captured().status(), null, exchange);
        } catch (ApiException failure) {
            return new Result(failure.httpStatus(), failure, exchange);
        }
    }

    JsonNode json(Result result) throws Exception {
        String text = result.exchange.captured().bodyText();
        return text == null ? JSON.nullNode() : JSON.readTree(text);
    }

    record Result(int status, ApiException error, FmTestExchange exchange) {
    }

    @Override
    public void close() {
        data.close();
    }
}
