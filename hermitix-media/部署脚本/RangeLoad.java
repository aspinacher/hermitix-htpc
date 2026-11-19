import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import java.util.Arrays;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executors;
import java.util.concurrent.Semaphore;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.stream.Collectors;

/**
 * Range 代理并发压测：用 JDK 25 虚拟线程模拟多播放器同时拖动进度条的场景。
 *
 * <p>每个请求带不同偏移的 {@code Range: bytes=start-end}（长度 1KB），
 * 统计 206 成功率与延迟分位数（avg / p50 / p95 / max）与吞吐（req/s、MB/s）。
 * 所有请求必须 206 才算通过（exit 0），否则 exit 1。
 *
 * <p>用法：
 * <pre>
 * java -cp server/target/hermitix-media-server.jar 部署脚本/RangeLoad.java \
 *      http://127.0.0.1:8080 &lt;access_token&gt; [mediaId] [并发数=16] [请求数=200]
 * </pre>
 * mediaId 缺省时自动取媒体列表第一条。
 */
public class RangeLoad {

    private static final ObjectMapper MAPPER = new ObjectMapper();
    private static final int CHUNK = 1024;

    private record Result(int status, long bytes, long millis, String error) {
    }

    public static void main(String[] args) throws Exception {
        String base = args.length > 0 ? args[0] : "http://127.0.0.1:8080";
        String token = args.length > 1 ? args[1] : "";
        String mediaId = args.length > 2 && !args[2].isBlank() ? args[2] : null;
        int concurrency = args.length > 3 ? Integer.parseInt(args[3]) : 16;
        int requests = args.length > 4 ? Integer.parseInt(args[4]) : 200;

        if (token.isBlank()) {
            System.err.println("缺少 access_token（先调 POST /api/auth/pair + bind）");
            System.exit(2);
        }
        if (mediaId == null) {
            mediaId = firstMediaId(base, token);
            if (mediaId == null) {
                System.err.println("媒体库为空：先登记/扫描媒体");
                System.exit(2);
            }
        }
        // lambda 捕获要求 effectively final
        final String targetId = mediaId;
        long fileSize = mediaSize(base, token, targetId);
        if (fileSize <= CHUNK) {
            System.err.println("媒体大小异常: " + fileSize);
            System.exit(2);
        }

        System.out.printf("目标 %s  media=%s  size=%d  并发=%d  请求数=%d  每次 %d 字节%n",
                base, mediaId, fileSize, concurrency, requests, CHUNK);

        HttpClient http = HttpClient.newBuilder()
                .connectTimeout(Duration.ofSeconds(10))
                .build();
        Semaphore permits = new Semaphore(concurrency);
        CountDownLatch done = new CountDownLatch(requests);
        List<Result> results = Arrays.asList(new Result[requests]);
        AtomicInteger errors = new AtomicInteger();

        long t0 = System.nanoTime();
        var pool = Executors.newVirtualThreadPerTaskExecutor();
        for (int i = 0; i < requests; i++) {
            final int idx = i;
            pool.submit(() -> {
                try {
                    permits.acquire();
                    try {
                        long start = (idx * 1_000_003L) % (fileSize - CHUNK);
                        HttpRequest req = HttpRequest.newBuilder(
                                        URI.create(base + "/api/media/" + targetId + "/stream"))
                                .timeout(Duration.ofSeconds(30))
                                .header("Authorization", "Bearer " + token)
                                .header("Range", "bytes=" + start + "-" + (start + CHUNK - 1))
                                .GET()
                                .build();
                        long begin = System.nanoTime();
                        HttpResponse<byte[]> resp = http.send(req, HttpResponse.BodyHandlers.ofByteArray());
                        long cost = (System.nanoTime() - begin) / 1_000_000;
                        if (resp.statusCode() == 206) {
                            results.set(idx, new Result(206, resp.body().length, cost, null));
                        } else {
                            errors.incrementAndGet();
                            results.set(idx, new Result(resp.statusCode(), 0, cost, "HTTP " + resp.statusCode()));
                        }
                    } finally {
                        permits.release();
                    }
                } catch (Exception e) {
                    errors.incrementAndGet();
                    results.set(idx, new Result(-1, 0, 0, e.toString()));
                } finally {
                    done.countDown();
                }
            });
        }
        done.await();
        pool.shutdown();
        long wallMillis = (System.nanoTime() - t0) / 1_000_000;

        report(results, requests, concurrency, wallMillis);
        if (errors.get() > 0 || count206(results) != requests) {
            System.exit(1);
        }
    }

    private static void report(List<Result> results, int requests, int concurrency, long wallMillis) {
        List<Long> ok = results.stream()
                .filter(r -> r != null && r.status() == 206)
                .map(Result::millis)
                .sorted()
                .collect(Collectors.toList());
        long totalBytes = results.stream()
                .filter(r -> r != null && r.status() == 206)
                .mapToLong(Result::bytes)
                .sum();

        System.out.println();
        System.out.println("成功 206 : " + ok.size() + " / " + requests);
        System.out.println("失败     : " + (requests - ok.size()));
        if (!ok.isEmpty()) {
            System.out.printf("延迟 avg : %d ms%n", ok.stream().mapToLong(Long::longValue).sum() / ok.size());
            System.out.printf("延迟 p50 : %d ms%n", percent(ok, 50));
            System.out.printf("延迟 p95 : %d ms%n", percent(ok, 95));
            System.out.printf("延迟 max : %d ms%n", ok.get(ok.size() - 1));
        }
        System.out.printf("吞吐     : %.1f req/s（并发 %d，耗时 %d ms）%n",
                requests * 1000.0 / Math.max(1, wallMillis), concurrency, wallMillis);
        System.out.printf("流量     : %.2f MB（%.2f MB/s）%n",
                totalBytes / 1048576.0, totalBytes / 1048576.0 / Math.max(0.001, wallMillis / 1000.0));

        List<String> sample = results.stream()
                .filter(r -> r != null && r.status() != 206)
                .map(Result::error)
                .distinct()
                .limit(5)
                .collect(Collectors.toList());
        if (!sample.isEmpty()) {
            System.out.println("错误样例 : " + sample);
        }
    }

    private static long percent(List<Long> sorted, int p) {
        if (sorted.isEmpty()) {
            return -1;
        }
        int idx = (int) Math.ceil(sorted.size() * p / 100.0) - 1;
        return sorted.get(Math.max(0, Math.min(sorted.size() - 1, idx)));
    }

    private static int count206(List<Result> results) {
        return (int) results.stream().filter(r -> r != null && r.status() == 206).count();
    }

    private static String firstMediaId(String base, String token) throws Exception {
        HttpRequest req = HttpRequest.newBuilder(URI.create(base + "/api/media?page=1&size=1"))
                .header("Authorization", "Bearer " + token)
                .GET().build();
        HttpResponse<String> resp = HttpClient.newHttpClient()
                .send(req, HttpResponse.BodyHandlers.ofString());
        if (resp.statusCode() != 200) {
            throw new IllegalStateException("列表请求失败 HTTP " + resp.statusCode());
        }
        JsonNode items = MAPPER.readTree(resp.body()).path("items");
        return items.isArray() && !items.isEmpty() ? items.get(0).path("id").asText(null) : null;
    }

    private static long mediaSize(String base, String token, String mediaId) throws Exception {
        HttpRequest req = HttpRequest.newBuilder(URI.create(base + "/api/media/" + mediaId))
                .header("Authorization", "Bearer " + token)
                .GET().build();
        HttpResponse<String> resp = HttpClient.newHttpClient()
                .send(req, HttpResponse.BodyHandlers.ofString());
        if (resp.statusCode() != 200) {
            throw new IllegalStateException("条目请求失败 HTTP " + resp.statusCode());
        }
        JsonNode size = MAPPER.readTree(resp.body()).path("fileSize");
        return size.isNumber() ? size.asLong() : -1;
    }

    private RangeLoad() {
    }
}