package com.bb_docs.hermitix.console;

import java.io.IOException;
import java.io.InputStream;
import java.util.Set;

import com.bb_docs.hermitix.server.api.http.ApiException;

/**
 * 控制台静态资源（CP-10 FP-C104 资源挂载规范）：jar 内 classpath 单文件 SPA（web/index.html）。
 * 资源随插件 jar 分发；路由层把 /console/ 与 /console/{path}（SPA 回退）都指向 index()，
 * 白名单内的脚本资产（marked.min.js/epub.min.js）经 asset() 按 MIME text/javascript 直出。
 */
public final class ConsoleResources {

    /**
     * 可直出的静态脚本资产白名单（均随 jar 内 /web/ 分发；不在白名单的路径一律走 SPA 回退）。
     * app.js=控制台主脚本（第 155 轮从 index.html 内联外置：CSP script-src self 会阻断内联
     * <script>，整页 JS 不执行=页面死壳；外置后同源外链脚本合规）。
     */
    public static final Set<String> ASSETS = Set.of("app.js", "epub.min.js", "i18n.js", "jszip.min.js");

    private static final byte[] INDEX = load("/web/index.html");

    private ConsoleResources() {
    }

    /** 控制台首页 HTML；资源缺失返回 null（路由层 404）。 */
    public static byte[] index() {
        return INDEX;
    }

    /** 白名单脚本资产字节；路径不在白名单或资源缺失返回 null（调用方回退 index）。 */
    public static byte[] asset(String path) {
        if (path == null || !ASSETS.contains(path)) {
            return null;
        }
        return load("/web/" + path);
    }

    private static byte[] load(String resource) {
        try (InputStream in = ConsoleResources.class.getResourceAsStream(resource)) {
            if (in == null) {
                return null;
            }
            // P1-4：有界读替代 readAllBytes——jar 内资源超 128MB 上限=打包配置错误，
            // 按既有「资源缺失」语义回落 null（路由层 404/SPA 回退），不把类初始化炸穿
            return com.bb_docs.hermitix.server.api.http.BodyReads.readAllBytes(in);
        } catch (IOException | ApiException failure) {
            return null;
        }
    }
}
