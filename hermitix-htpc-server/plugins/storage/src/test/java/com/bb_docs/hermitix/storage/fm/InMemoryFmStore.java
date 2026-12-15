package com.bb_docs.hermitix.storage.fm;

import java.time.Instant;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;

/**
 * In-memory FmStore fake (no S3/RustFS): object map per bucket with S3-like list semantics
 * (prefix/delimiter/common-prefix/marker/maxKeys/truncated) plus fault injection for the
 * copy+delete intermediate-state tests. Mirrors the media InMemoryMediaStorage convention.
 */
final class InMemoryFmStore implements FmStore {

    record Obj(byte[] data, String contentType, Instant lastModified, String etag,
               Map<String, String> metadata) {
    }

    private final Map<String, Map<String, Obj>> buckets = new ConcurrentHashMap<>();
    private final AtomicLong etagCounter = new AtomicLong();
    /** Keys whose delete() throws (persistent until cleared) — intermediate-state tests. */
    final Map<String, Boolean> deleteFails = new ConcurrentHashMap<>();
    /** Keys whose copy() throws when used as source (persistent until cleared). */
    final Map<String, Boolean> copyFails = new ConcurrentHashMap<>();

    void seed(String bucket, String key, byte[] data, String contentType) {
        Obj obj = new Obj(data, contentType, Instant.now(), "etag-" + etagCounter.incrementAndGet(), Map.of());
        buckets.computeIfAbsent(bucket, k -> new ConcurrentHashMap<>()).put(key, obj);
    }

    void seed(String bucket, String key, int size, String contentType) {
        seed(bucket, key, new byte[size], contentType);
    }

    boolean has(String bucket, String key) {
        Map<String, Obj> b = buckets.get(bucket);
        return b != null && b.containsKey(key);
    }

    byte[] data(String bucket, String key) {
        Map<String, Obj> b = buckets.get(bucket);
        Obj o = b == null ? null : b.get(key);
        return o == null ? null : o.data();
    }

    int objectCount(String bucket) {
        Map<String, Obj> b = buckets.get(bucket);
        return b == null ? 0 : b.size();
    }

    @Override
    public FmListPage list(String bucket, String prefix, String delimiter, String continuationToken, int maxKeys) {
        Map<String, Obj> b = buckets.getOrDefault(bucket, Map.of());
        String p = prefix == null ? "" : prefix;
        List<String> keys = b.keySet().stream().filter(k -> k.startsWith(p)).sorted().toList();
        // Merge contents and common prefixes into one sorted stream (S3 caps the merged stream by maxKeys).
        List<String> merged = new ArrayList<>();
        Map<String, String> prefixOf = new LinkedHashMap<>(); // merged entry -> common prefix marker
        TreeMap<String, Boolean> seenPrefixes = new TreeMap<>();
        for (String key : keys) {
            String rest = key.substring(p.length());
            int idx = delimiter == null || delimiter.isEmpty() ? -1 : rest.indexOf(delimiter);
            if (idx >= 0) {
                String common = p + rest.substring(0, idx + delimiter.length());
                if (seenPrefixes.put(common, Boolean.TRUE) == null) {
                    merged.add(common);
                    prefixOf.put(common, common);
                }
            } else {
                merged.add(key);
            }
        }
        merged.sort(String::compareTo);
        int start = 0;
        if (continuationToken != null && !continuationToken.isEmpty()) {
            for (int i = 0; i < merged.size(); i++) {
                if (merged.get(i).compareTo(continuationToken) > 0) {
                    start = i;
                    break;
                }
                start = merged.size();
            }
        }
        List<String> page = merged.subList(start, Math.min(merged.size(), start + maxKeys));
        boolean truncated = start + maxKeys < merged.size();
        String next = page.isEmpty() ? null : page.get(page.size() - 1);
        List<FmListEntry> contents = new ArrayList<>();
        List<String> commonPrefixes = new ArrayList<>();
        for (String entry : page) {
            if (prefixOf.containsKey(entry)) {
                commonPrefixes.add(entry);
            } else {
                Obj o = b.get(entry);
                contents.add(new FmListEntry(entry, o == null ? 0 : o.data().length,
                        o == null ? null : o.lastModified(), o == null ? null : o.etag(), "Standard"));
            }
        }
        return new FmListPage(contents, commonPrefixes, next, truncated);
    }

    @Override
    public FmHead head(String bucket, String key) {
        Obj o = buckets.getOrDefault(bucket, Map.of()).get(key);
        if (o == null) {
            return null;
        }
        return new FmHead(key, o.data().length, o.contentType(), o.lastModified(), o.etag(), "Standard", o.metadata());
    }

    @Override
    public boolean exists(String bucket, String key) {
        return has(bucket, key);
    }

    @Override
    public void copy(String bucket, String sourceKey, String destinationKey) {
        if (copyFails.containsKey(sourceKey)) {
            throw new IllegalStateException("injected copy failure for " + sourceKey);
        }
        Obj o = buckets.getOrDefault(bucket, Map.of()).get(sourceKey);
        if (o == null) {
            throw new IllegalStateException("injected: source missing for copy " + sourceKey);
        }
        buckets.computeIfAbsent(bucket, k -> new ConcurrentHashMap<>()).put(destinationKey,
                new Obj(o.data(), o.contentType(), Instant.now(), o.etag(), o.metadata()));
    }

    @Override
    public void delete(String bucket, String key) {
        if (deleteFails.containsKey(key)) {
            throw new IllegalStateException("injected delete failure for " + key);
        }
        Map<String, Obj> b = buckets.get(bucket);
        if (b != null) {
            b.remove(key);
        }
    }

    @Override
    public void put(String bucket, String key, byte[] content, String contentType) {
        Obj obj = new Obj(content, contentType, Instant.now(), "etag-" + etagCounter.incrementAndGet(), Map.of());
        buckets.computeIfAbsent(bucket, k -> new ConcurrentHashMap<>()).put(key, obj);
    }
}
