import software.amazon.awssdk.auth.credentials.AwsBasicCredentials;
import software.amazon.awssdk.auth.credentials.StaticCredentialsProvider;
import software.amazon.awssdk.core.sync.RequestBody;
import software.amazon.awssdk.regions.Region;
import software.amazon.awssdk.services.s3.S3Client;
import software.amazon.awssdk.services.s3.S3Configuration;

import java.net.URI;
import java.time.Duration;
import java.util.Arrays;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executors;
import java.util.concurrent.Semaphore;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * 批量灌数：往 S3 兼容对象存储并发上传大量小对象，用于库扫描 / 分页查询的容量压测。
 *
 * <p>JDK 25 虚拟线程 + Semaphore 限流（默认 64 并发）。
 *
 * <p>用法：
 * <pre>
 * java -cp server/target/hermitix-media-server.jar 部署脚本/BulkSeed.java \
 *      http://127.0.0.1:9000 minioadmin minioadmin hermitix-media videos/bulk/ 10000 [sizeKB=1]
 * </pre>
 * 对象名：{prefix}bulk-{序号}.mp4，内容为可重复的占位字节。
 */
public class BulkSeed {

    public static void main(String[] args) throws Exception {
        String endpoint = arg(args, 0, "http://127.0.0.1:9000");
        String accessKey = arg(args, 1, "minioadmin");
        String secretKey = arg(args, 2, "minioadmin");
        String bucket = arg(args, 3, "hermitix-media");
        String prefix = arg(args, 4, "videos/bulk/");
        int count = args.length > 5 ? Integer.parseInt(args[5]) : 10_000;
        int sizeKb = args.length > 6 ? Integer.parseInt(args[6]) : 1;
        int concurrency = args.length > 7 ? Integer.parseInt(args[7]) : 64;

        if (!prefix.endsWith("/")) {
            prefix += "/";
        }

        try (S3Client s3 = S3Client.builder()
                .endpointOverride(URI.create(endpoint))
                .region(Region.of("us-east-1"))
                .credentialsProvider(StaticCredentialsProvider.create(
                        AwsBasicCredentials.create(accessKey, secretKey)))
                .serviceConfiguration(S3Configuration.builder().pathStyleAccessEnabled(true).build())
                .build()) {

            byte[] body = new byte[sizeKb * 1024];
            Arrays.fill(body, (byte) 'H');

            Semaphore permits = new Semaphore(concurrency);
            CountDownLatch done = new CountDownLatch(count);
            AtomicInteger ok = new AtomicInteger();
            AtomicInteger failed = new AtomicInteger();
            long t0 = System.nanoTime();

            var pool = Executors.newVirtualThreadPerTaskExecutor();
            for (int i = 0; i < count; i++) {
                final int idx = i;
                final String key = prefix + String.format("bulk-%06d.mp4", idx);
                pool.submit(() -> {
                    try {
                        permits.acquire();
                        try {
                            s3.putObject(b -> b.bucket(bucket).key(key),
                                    RequestBody.fromBytes(body));
                            int n = ok.incrementAndGet();
                            if (n % 1000 == 0) {
                                System.out.printf("  已上传 %d/%d（%ds）%n",
                                        n, count, (System.nanoTime() - t0) / 1_000_000_000);
                                System.out.flush();
                            }
                        } finally {
                            permits.release();
                        }
                    } catch (Exception e) {
                        failed.incrementAndGet();
                        if (failed.get() <= 5) {
                            System.out.println("  失败 " + key + " : " + e);
                        }
                    } finally {
                        done.countDown();
                    }
                });
            }
            done.await();
            pool.shutdown();
            long wall = (System.nanoTime() - t0) / 1_000_000;

            System.out.printf("完成：成功 %d / 失败 %d，耗时 %d ms（%.0f obj/s）%n",
                    ok.get(), failed.get(), wall, count * 1000.0 / Math.max(1, wall));
            if (failed.get() > 0) {
                System.exit(1);
            }
        }
    }

    private static String arg(String[] a, int i, String def) {
        return a.length > i && !a[i].isBlank() ? a[i] : def;
    }

    private BulkSeed() {
    }
}