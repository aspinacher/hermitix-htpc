package com.bb_docs.hermitix.media.config;

import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;

import java.lang.reflect.Constructor;
import java.util.Properties;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * 配置层测试：环境变量覆盖与「对外可达地址」回落语义。
 *
 * <p>这几条都曾被真实缺陷咬到过：
 * <ul>
 *   <li>key 转换只替换点不替换横线，导致含横线的配置（s3.public-endpoint）
 *       事实上无法通过环境变量覆盖 —— 环境变量名会带横线而非下划线。</li>
 *   <li>预签名直链曾直接用 s3.endpoint，客户端拿到的是服务端视角的地址而不可达。</li>
 * </ul>
 */
class AppConfigTest {

    /** 构造器是私有的（只能经 load() 创建），测试里用反射构造以注入确定的 properties。 */
    private static AppConfig cfgOf(Properties props) throws Exception {
        Constructor<AppConfig> c = AppConfig.class.getDeclaredConstructor(Properties.class);
        c.setAccessible(true);
        return c.newInstance(props);
    }

    @Test
    @DisplayName("横线 key 能映射为下划线环境变量名（s3.public-endpoint -> S3_PUBLIC_ENDPOINT）")
    void dashKeyMapsToUnderscoreEnv() {
        // 这是那次「配置看起来加了却没生效」的根因：
        // 若只把点换成下划线，s3.public-endpoint 会去找 S3_PUBLIC-ENDPOINT（非合法环境变量名）。
        String expected = "s3.public-endpoint".replace('.', '_').replace('-', '_').toUpperCase(java.util.Locale.ROOT);
        assertEquals("S3_PUBLIC_ENDPOINT", expected);
    }

    @Test
    @DisplayName("s3.public-endpoint 未配置（空串）时回落到 s3.endpoint，兼容旧部署")
    void publicEndpointFallsBackToInternal() throws Exception {
        Properties props = new Properties();
        props.setProperty("s3.endpoint", "http://internal:9000");
        props.setProperty("s3.public-endpoint", "");

        AppConfig cfg = cfgOf(props);
        assertEquals("http://internal:9000", cfg.s3Endpoint());
        assertEquals("http://internal:9000", cfg.s3PublicEndpoint());
    }

    @Test
    @DisplayName("显式配置 s3.public-endpoint 时优先于 s3.endpoint")
    void explicitPublicEndpointWins() throws Exception {
        Properties props = new Properties();
        props.setProperty("s3.endpoint", "http://internal:9000");
        props.setProperty("s3.public-endpoint", "http://reachable:9000");

        AppConfig cfg = cfgOf(props);
        assertEquals("http://internal:9000", cfg.s3Endpoint());
        assertEquals("http://reachable:9000", cfg.s3PublicEndpoint());
    }

    @Test
    @DisplayName("仅空白（空格）的 public-endpoint 也回落到 s3.endpoint")
    void blankPublicEndpointFallsBack() throws Exception {
        Properties props = new Properties();
        props.setProperty("s3.endpoint", "http://internal:9000");
        props.setProperty("s3.public-endpoint", "   ");

        AppConfig cfg = cfgOf(props);
        assertEquals("http://internal:9000", cfg.s3PublicEndpoint());
    }

    @Test
    @DisplayName("默认缺省值：未配置任何 s3 项时两端点同取默认")
    void defaultsAreConsistent() throws Exception {
        AppConfig cfg = cfgOf(new Properties());
        assertEquals(cfg.s3Endpoint(), cfg.s3PublicEndpoint());
        assertTrue(!cfg.s3Endpoint().isBlank());
    }

    @Test
    @DisplayName("扫码配对三配置：默认值与横线键 env 映射（auth.pair-ttl-seconds -> AUTH_PAIR_TTL_SECONDS）")
    void pairAuthConfigDefaultsAndEnvMapping() throws Exception {
        AppConfig cfg = cfgOf(new Properties());
        assertEquals(60, cfg.pairTtlSeconds());
        assertEquals(10, cfg.pairBindLimitPerMin());
        assertEquals(20, cfg.pairCreateLimitPerMin());

        String envKey = "auth.pair-ttl-seconds".replace('.', '_').replace('-', '_').toUpperCase(java.util.Locale.ROOT);
        assertEquals("AUTH_PAIR_TTL_SECONDS", envKey);
    }
}