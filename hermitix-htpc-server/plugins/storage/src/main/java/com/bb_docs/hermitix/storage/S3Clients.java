package com.bb_docs.hermitix.storage;

import software.amazon.awssdk.auth.credentials.AwsBasicCredentials;
import software.amazon.awssdk.auth.credentials.StaticCredentialsProvider;
import software.amazon.awssdk.regions.Region;
import software.amazon.awssdk.services.s3.S3Client;
import software.amazon.awssdk.services.s3.S3Configuration;

import java.net.URI;

/** 按 StorageProfile 构建 S3Client（第232轮）。内部/预签名客户端构造规则与 media StorageService 对齐。 */
final class S3Clients {

    private S3Clients() {
    }

    static S3Client internal(StorageProfile p) {
        return build(p.getEndpoint(), p);
    }

    /** 预签名器用 public 端点（客户端可达地址）；端点不可达时预签名直链仍带签名但地址错，属配置问题。 */
    static String publicEndpoint(StorageProfile p) {
        return p.effectivePublicEndpoint();
    }

    private static S3Client build(String endpoint, StorageProfile p) {
        var b = S3Client.builder()
                .endpointOverride(URI.create(endpoint))
                .region(Region.of(p.getRegion() == null || p.getRegion().isBlank() ? "us-east-1" : p.getRegion()))
                .serviceConfiguration(S3Configuration.builder().pathStyleAccessEnabled(p.isPathStyle()).build());
        if (p.getAccessKey() != null && !p.getAccessKey().isBlank()) {
            b.credentialsProvider(StaticCredentialsProvider.create(
                    AwsBasicCredentials.create(p.getAccessKey(), p.getSecretKey() == null ? "" : p.getSecretKey())));
        }
        return b.build();
    }
}
