package com.bb_docs.hermitix.storage.fm;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.storage.fm.FmStore.FmListEntry;
import com.bb_docs.hermitix.storage.fm.FmStore.FmListPage;

import java.time.Duration;
import java.time.Instant;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * FM-16 capacity statistics: bucket/prefix aggregation over a bounded flat scan
 * (S3 has no native aggregate API; home-scale buckets stay within {@link FmService#SCAN_LIMIT}).
 *
 * <p>Performance strategy (reported): lazy aggregation with a 5-minute TTL cache per
 * (profile, bucket, prefix) — matches the FM doc "统计延迟 <=5min" acceptance and the
 * client usage_view_cache TTL 5min. 30-day trend and quota-based "remaining" are deferred
 * (they need a snapshot table / quota config the P1 batch does not own).
 */
public final class FmUsageService {

    /** Cache TTL: 5 minutes (FM doc SC-FM-06 statistics latency acceptance). */
    public static final int CACHE_TTL_SECONDS = 300;

    private static final int TOP_N = 10;
    private static final DateTimeFormatter ISO = DateTimeFormatter.ISO_INSTANT;

    private final FmService fm;
    private final Map<String, Cached> cache = new ConcurrentHashMap<>();

    public FmUsageService(FmService fm) {
        this.fm = fm;
    }

    private record Cached(Instant computedAt, Map<String, Object> view) {
    }

    public Map<String, Object> usage(String profileId, String bucketRaw, String rawPrefix, boolean refresh) {
        FmService.Scope scope = fm.scope(profileId, bucketRaw);
        String prefix = FmKeys.requirePrefix(rawPrefix, "prefix");
        String cacheKey = scope.profile().getId() + "|" + scope.bucket() + "|" + prefix;
        Cached cached = cache.get(cacheKey);
        if (!refresh && cached != null
                && Duration.between(cached.computedAt(), Instant.now()).getSeconds() < CACHE_TTL_SECONDS) {
            Map<String, Object> out = new LinkedHashMap<>(cached.view());
            out.put("cached", true);
            return out;
        }
        Map<String, Object> view = compute(scope, prefix);
        cache.put(cacheKey, new Cached(Instant.now(), view));
        Map<String, Object> out = new LinkedHashMap<>(view);
        out.put("cached", false);
        return out;
    }

    private Map<String, Object> compute(FmService.Scope scope, String prefix) {
        FmStore store = fm.storeFor(scope);
        long totalBytes = 0;
        long objectCount = 0;
        int scanned = 0;
        boolean scanCapped = false;
        String marker = null;
        Map<String, long[]> byPrefix = new LinkedHashMap<>();   // first-level prefix -> [bytes, count]
        Map<String, long[]> byType = new LinkedHashMap<>();     // extension -> [bytes, count]
        List<FmListEntry> all = new ArrayList<>();
        outer:
        while (true) {
            int pageKeys = Math.min(1000, FmService.SCAN_LIMIT - scanned);
            if (pageKeys <= 0) {
                scanCapped = true;
                break;
            }
            FmListPage page = store.list(scope.bucket(), prefix, null, marker, pageKeys);
            for (FmListEntry e : page.contents()) {
                if (FmKeys.isTrashKey(e.key())) {
                    continue;
                }
                scanned++;
                all.add(e);
                totalBytes += e.size();
                objectCount++;
                String rel = e.key().startsWith(prefix) ? e.key().substring(prefix.length()) : e.key();
                int slash = rel.indexOf('/');
                String firstLevel = slash < 0 ? "(root)" : rel.substring(0, slash + 1);
                byPrefix.computeIfAbsent(firstLevel, k -> new long[2])[0] += e.size();
                byPrefix.get(firstLevel)[1]++;
                String ext = FmKeys.extension(e.key());
                String typeKey = ext.isEmpty() ? "(none)" : ext;
                byType.computeIfAbsent(typeKey, k -> new long[2])[0] += e.size();
                byType.get(typeKey)[1]++;
                if (scanned >= FmService.SCAN_LIMIT) {
                    scanCapped = true;
                    break outer;
                }
            }
            if (!page.truncated() || page.nextContinuationToken() == null || page.nextContinuationToken().isEmpty()) {
                break;
            }
            marker = page.nextContinuationToken();
        }
        List<Map<String, Object>> topPrefixes = byPrefix.entrySet().stream()
                .sorted(Comparator.comparingLong((Map.Entry<String, long[]> en) -> en.getValue()[0]).reversed())
                .limit(TOP_N)
                .map(en -> {
                    Map<String, Object> m = new LinkedHashMap<>();
                    m.put("prefix", en.getKey());
                    m.put("bytes", en.getValue()[0]);
                    m.put("count", en.getValue()[1]);
                    return m;
                })
                .toList();
        List<Map<String, Object>> largest = all.stream()
                .sorted(Comparator.comparingLong(FmListEntry::size).reversed())
                .limit(TOP_N)
                .map(e -> {
                    Map<String, Object> m = new LinkedHashMap<>();
                    m.put("key", e.key());
                    m.put("size", e.size());
                    return m;
                })
                .toList();
        List<Map<String, Object>> typeDistribution = byType.entrySet().stream()
                .sorted(Comparator.comparingLong((Map.Entry<String, long[]> en) -> en.getValue()[0]).reversed())
                .limit(TOP_N)
                .map(en -> {
                    Map<String, Object> m = new LinkedHashMap<>();
                    m.put("type", en.getKey());
                    m.put("bytes", en.getValue()[0]);
                    m.put("count", en.getValue()[1]);
                    return m;
                })
                .toList();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("bucket", scope.bucket());
        out.put("prefix", prefix);
        out.put("totalBytes", totalBytes);
        out.put("objectCount", objectCount);
        out.put("computedAt", ISO.format(Instant.now()));
        out.put("cacheTtlSeconds", CACHE_TTL_SECONDS);
        out.put("scanLimit", FmService.SCAN_LIMIT);
        out.put("scanCapped", scanCapped);
        out.put("topPrefixes", topPrefixes);
        out.put("largest", largest);
        out.put("typeDistribution", typeDistribution);
        return out;
    }
}
