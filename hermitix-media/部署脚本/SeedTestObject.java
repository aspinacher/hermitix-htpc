import software.amazon.awssdk.auth.credentials.AwsBasicCredentials;
import software.amazon.awssdk.auth.credentials.StaticCredentialsProvider;
import software.amazon.awssdk.core.sync.RequestBody;
import software.amazon.awssdk.regions.Region;
import software.amazon.awssdk.services.s3.S3Client;
import software.amazon.awssdk.services.s3.S3Configuration;
import software.amazon.awssdk.services.s3.model.CreateBucketRequest;
import software.amazon.awssdk.services.s3.model.HeadBucketRequest;
import software.amazon.awssdk.services.s3.model.PutObjectRequest;
import software.amazon.awssdk.services.s3.model.S3Exception;

import java.net.URI;
import java.nio.file.Files;
import java.nio.file.Path;

/**
 * 端到端验证用：往 S3 兼容对象存储上传一个测试对象。
 *
 * <p>用法（需要服务端 shaded jar 提供 AWS SDK）：
 * <pre>
 * java -cp server/target/hermitix-media-server.jar 部署脚本/SeedTestObject.java \
 *      http://localhost:19000 hermitix-media videos/demo.mp4 demo.mp4
 * </pre>
 */
public class SeedTestObject {

    public static void main(String[] args) throws Exception {
        String endpoint = arg(args, 0, "http://localhost:9000");
        String bucket = arg(args, 1, "hermitix-media");
        String key = arg(args, 2, "videos/demo.mp4");
        Path file = Path.of(arg(args, 3, "demo.mp4"));

        if (!Files.isRegularFile(file)) {
            System.err.println("测试文件不存在: " + file.toAbsolutePath());
            System.exit(2);
        }

        String accessKey = env("S3_ACCESS_KEY", "minioadmin");
        String secretKey = env("S3_SECRET_KEY", "minioadmin");

        try (S3Client s3 = S3Client.builder()
                .endpointOverride(URI.create(endpoint))
                .region(Region.of(env("S3_REGION", "us-east-1")))
                .credentialsProvider(StaticCredentialsProvider.create(
                        AwsBasicCredentials.create(accessKey, secretKey)))
                .serviceConfiguration(S3Configuration.builder().pathStyleAccessEnabled(true).build())
                .build()) {

            try {
                s3.headBucket(HeadBucketRequest.builder().bucket(bucket).build());
            } catch (S3Exception e) {
                s3.createBucket(CreateBucketRequest.builder().bucket(bucket).build());
            }
            s3.putObject(PutObjectRequest.builder().bucket(bucket).key(key).build(),
                    RequestBody.fromFile(file));
            System.out.println("已上传 " + file.toAbsolutePath() + " -> s3://" + bucket + "/" + key
                    + " (" + Files.size(file) + " 字节)");
        }
    }

    private static String arg(String[] args, int index, String def) {
        return args.length > index && !args[index].isBlank() ? args[index] : def;
    }

    private static String env(String name, String def) {
        String v = System.getenv(name);
        return v == null || v.isBlank() ? def : v;
    }
}
