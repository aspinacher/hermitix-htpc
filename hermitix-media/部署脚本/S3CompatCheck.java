import software.amazon.awssdk.auth.credentials.AwsBasicCredentials;
import software.amazon.awssdk.auth.credentials.StaticCredentialsProvider;
import software.amazon.awssdk.core.ResponseInputStream;
import software.amazon.awssdk.core.sync.RequestBody;
import software.amazon.awssdk.regions.Region;
import software.amazon.awssdk.services.s3.S3Client;
import software.amazon.awssdk.services.s3.S3Configuration;
import software.amazon.awssdk.services.s3.model.CreateBucketRequest;
import software.amazon.awssdk.services.s3.model.GetObjectRequest;
import software.amazon.awssdk.services.s3.model.GetObjectResponse;
import software.amazon.awssdk.services.s3.model.HeadBucketRequest;
import software.amazon.awssdk.services.s3.model.HeadObjectRequest;
import software.amazon.awssdk.services.s3.model.HeadObjectResponse;
import software.amazon.awssdk.services.s3.model.PutObjectRequest;
import software.amazon.awssdk.services.s3.model.S3Object;
import software.amazon.awssdk.services.s3.presigner.S3Presigner;
import software.amazon.awssdk.services.s3.presigner.model.GetObjectPresignRequest;

import java.io.IOException;
import java.io.InputStream;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.List;

/**
 * S3 兼容校验：确认对象存储（rustfs / MinIO / COS / OSS）支持服务端依赖的全部能力。
 *
 * <p>校验项：建桶、上传、Head 取大小、按前缀列举、Range 读取、
 * 预签名 URL（最终由外部 HTTP 客户端实际拉取验证）。
 *
 * <p>用法：
 * <pre>
 * java -cp server/target/hermitix-media-server.jar 部署脚本/S3CompatCheck.java \
 *      http://127.0.0.1:19000 minioadmin minioadmin hermitix-media videos/check.mp4 2MB
 * </pre>
 */
public class S3CompatCheck {

    private static int pass;
    private static int fail;

    public static void main(String[] args) throws Exception {
        String endpoint = arg(args, 0, "http://127.0.0.1:9000");
        String accessKey = arg(args, 1, "minioadmin");
        String secretKey = arg(args, 2, "minioadmin");
        String bucket = arg(args, 3, "hermitix-media");
        String key = arg(args, 4, "videos/s3-compat-check.mp4");
        long size = args.length > 5 ? parseSize(args[5]) : 2 * 1024 * 1024;

        System.out.println("目标端点: " + endpoint);
        System.out.println("桶/键   : " + bucket + " / " + key);

        Thread.setDefaultUncaughtExceptionHandler((t, e) -> {
            System.err.println("未捕获异常 @ " + t.getName() + ": " + e);
            e.printStackTrace(System.err);
            System.err.flush();
        });

        try (S3Client s3 = client(endpoint, accessKey, secretKey);
             S3Presigner presigner = presigner(endpoint, accessKey, secretKey)) {

            check("建桶（幂等）", () -> {
                try {
                    s3.headBucket(HeadBucketRequest.builder().bucket(bucket).build());
                    return "已存在";
                } catch (Exception notThere) {
                    s3.createBucket(CreateBucketRequest.builder().bucket(bucket).build());
                    return "已创建";
                }
            });

            Path file = writeProbeFile(size);
            check("上传对象", () -> {
                s3.putObject(PutObjectRequest.builder().bucket(bucket).key(key).build(),
                        RequestBody.fromFile(file));
                return "OK " + size + " 字节";
            });

            HeadObjectResponse head = null;
            check("Head 取大小", () -> {
                HeadObjectResponse h = s3.headObject(
                        HeadObjectRequest.builder().bucket(bucket).key(key).build());
                if (h.contentLength() != size) {
                    throw new IllegalStateException("大小不一致: " + h.contentLength());
                }
                return size + " 字节";
            });
            head = s3.headObject(HeadObjectRequest.builder().bucket(bucket).key(key).build());

            check("按前缀列举", () -> {
                List<S3Object> list = s3.listObjectsV2(b -> b.bucket(bucket).prefix(prefix(key)).maxKeys(100))
                        .contents();
                boolean found = list.stream().anyMatch(o -> o.key().equals(key));
                if (!found) {
                    throw new IllegalStateException("列举结果中未找到 " + key);
                }
                return list.size() + " 个对象";
            });

            check("Range 读取", () -> {
                try (ResponseInputStream<GetObjectResponse> in = s3.getObject(
                        GetObjectRequest.builder().bucket(bucket).key(key)
                                .range("bytes=1024-2047").build())) {
                    long len = in.response().contentLength();
                    byte[] buf = in.readAllBytes();
                    if (len != 1024 || buf.length != 1024) {
                        throw new IllegalStateException("长度异常: " + len + "/" + buf.length);
                    }
                    return "1024 字节, contentRange=" + in.response().contentRange();
                }
            });

            String url = presign(presigner, bucket, key, Duration.ofMinutes(5));
            check("预签名 URL", () -> {
                if (url == null || !url.contains("http")) {
                    throw new IllegalStateException("URL 异常");
                }
                return url.length() + " 字符";
            });

            check("预签名 URL 外部可拉取且字节数正确", () -> {
                HttpClient http = HttpClient.newHttpClient();
                HttpRequest req = HttpRequest.newBuilder(URI.create(url)).GET().build();
                HttpResponse<byte[]> resp = http.send(req, HttpResponse.BodyHandlers.ofByteArray());
                if (resp.statusCode() != 200) {
                    throw new IllegalStateException("HTTP " + resp.statusCode());
                }
                if (resp.body().length != size) {
                    throw new IllegalStateException(
                            "拉取字节数 " + resp.body().length + " != " + size);
                }
                return resp.body().length + " 字节";
            });

            check("预签名 + Range 拉取", () -> {
                HttpClient http = HttpClient.newHttpClient();
                HttpRequest req = HttpRequest.newBuilder(URI.create(url))
                        .header("Range", "bytes=4096-8191")
                        .GET()
                        .build();
                HttpResponse<byte[]> resp = http.send(req, HttpResponse.BodyHandlers.ofByteArray());
                if (resp.statusCode() != 206) {
                    throw new IllegalStateException("期望 206，实际 " + resp.statusCode());
                }
                if (resp.body().length != 4096) {
                    throw new IllegalStateException("期望 4096 字节，实际 " + resp.body().length);
                }
                return "206 / 4096 字节";
            });

            System.out.println();
            System.out.println("通过 " + pass + " 项 / 失败 " + fail + " 项");
            Files.deleteIfExists(file);
            if (fail > 0) {
                System.exit(1);
            }
        }
    }

    private static String presign(S3Presigner presigner, String bucket, String key, Duration ttl) {
        return presigner.presignGetObject(GetObjectPresignRequest.builder()
                        .signatureDuration(ttl)
                        .getObjectRequest(GetObjectRequest.builder().bucket(bucket).key(key).build())
                        .build())
                .url()
                .toString();
    }

    private static Path writeProbeFile(long size) throws IOException {
        Path file = Files.createTempFile("s3-compat-check", ".bin");
        byte[] pattern = "HERMITIX-S3-COMPAT-CHECK-0123456789-".getBytes();
        byte[] buf = new byte[(int) Math.min(size, 1 << 22)];
        long written = 0;
        try (var out = Files.newOutputStream(file)) {
            while (written < size) {
                int n = (int) Math.min(buf.length, size - written);
                for (int i = 0; i < n; i++) {
                    buf[i] = pattern[(int) ((written + i) % pattern.length)];
                }
                out.write(buf, 0, n);
                written += n;
            }
        }
        return file;
    }

    private static String prefix(String key) {
        int slash = key.lastIndexOf('/');
        return slash < 0 ? "" : key.substring(0, slash + 1);
    }

    private static S3Client client(String endpoint, String accessKey, String secretKey) {
        return S3Client.builder()
                .endpointOverride(URI.create(endpoint))
                .region(Region.of("us-east-1"))
                .credentialsProvider(StaticCredentialsProvider.create(
                        AwsBasicCredentials.create(accessKey, secretKey)))
                .serviceConfiguration(S3Configuration.builder().pathStyleAccessEnabled(true).build())
                .build();
    }

    private static S3Presigner presigner(String endpoint, String accessKey, String secretKey) {
        return S3Presigner.builder()
                .endpointOverride(URI.create(endpoint))
                .region(Region.of("us-east-1"))
                .credentialsProvider(StaticCredentialsProvider.create(
                        AwsBasicCredentials.create(accessKey, secretKey)))
                .serviceConfiguration(S3Configuration.builder().pathStyleAccessEnabled(true).build())
                .build();
    }

    private static long parseSize(String s) {
        String v = s.trim().toUpperCase();
        long mult = 1;
        if (v.endsWith("KB")) { mult = 1024; v = v.substring(0, v.length() - 2); }
        else if (v.endsWith("MB")) { mult = 1024 * 1024; v = v.substring(0, v.length() - 2); }
        else if (v.endsWith("B")) { v = v.substring(0, v.length() - 1); }
        return Long.parseLong(v) * mult;
    }

    private static void check(String name, Check body) {
        try {
            String detail = body.run();
            pass++;
            System.out.println("  OK " + name + (detail == null ? "" : " | " + detail));
        } catch (Throwable e) {
            fail++;
            System.out.println("  XX " + name + " | " + e);
            StackTraceElement[] st = e.getStackTrace();
            for (int i = 0; i < Math.min(4, st.length); i++) {
                System.out.println("        " + st[i]);
            }
        }
        System.out.flush();
        System.err.flush();
    }

    private interface Check {
        String run() throws Exception;
    }

    private static String arg(String[] args, int index, String def) {
        return args.length > index && !args[index].isBlank() ? args[index] : def;
    }
}