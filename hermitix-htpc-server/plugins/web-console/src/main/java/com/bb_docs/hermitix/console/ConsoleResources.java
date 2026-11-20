package com.bb_docs.hermitix.console;

import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

/**
 * 控制台静态资源（CP-10 FP-C104 资源挂载规范）：jar 内 classpath 单文件 SPA（web/index.html）。
 * 资源随插件 jar 分发；路由层把 /console/ 与 /console/{path}（SPA 回退）都指向 index()。
 */
public final class ConsoleResources {

    private static final byte[] INDEX = load();

    private ConsoleResources() {
    }

    /** 控制台首页 HTML；资源缺失返回 null（路由层 404）。 */
    public static byte[] index() {
        return INDEX;
    }

    private static byte[] load() {
        try (InputStream in = ConsoleResources.class.getResourceAsStream("/web/index.html")) {
            if (in == null) {
                return null;
            }
            return in.readAllBytes();
        } catch (IOException failure) {
            return null;
        }
    }
}
