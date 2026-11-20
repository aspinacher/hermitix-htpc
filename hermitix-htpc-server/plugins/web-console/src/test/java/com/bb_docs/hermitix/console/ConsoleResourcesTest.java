package com.bb_docs.hermitix.console;

import org.junit.jupiter.api.Test;

import java.nio.charset.StandardCharsets;

import static org.junit.jupiter.api.Assertions.*;

/** CP-10 验收前置：SPA 资源在 jar/classpath 内完整可达。 */
class ConsoleResourcesTest {

    @Test
    void indexIsCompleteHtml() {
        byte[] html = ConsoleResources.index();
        assertNotNull(html, "web/index.html 应在 classpath 内");
        String s = new String(html, StandardCharsets.UTF_8);
        assertTrue(s.contains("Hermitix 控制台"), "标题存在");
        assertTrue(s.contains("api/auth/login"), "登录调用存在（FP-C101）");
        assertTrue(s.contains("/health"), "健康拉取存在（FP-C102）");
        assertTrue(s.contains("/api/audit/events"), "审计查询存在");
        assertTrue(s.contains("localStorage"), "会话保持（FP-C101）");
    }
}
