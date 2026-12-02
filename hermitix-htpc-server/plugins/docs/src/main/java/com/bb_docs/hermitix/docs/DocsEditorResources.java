package com.bb_docs.hermitix.docs;

import java.io.IOException;
import java.io.InputStream;

import com.bb_docs.hermitix.server.api.http.ApiException;

/** V-D1：块式编辑器静态资源（classpath /web/；镜像 web-console ConsoleResources 模式 + assets 子路径）。 */
public final class DocsEditorResources {

    private static final byte[] INDEX = load("/web/index.html");

    private DocsEditorResources() {
    }

    /** 编辑器首页 HTML。 */
    public static byte[] index() {
        return INDEX;
    }

    /** 静态资产（assets/<path>；路径遍历防护：拒绝 .. 与绝对路径）。 */
    public static byte[] asset(String path) {
        if (path == null || path.isBlank() || path.contains("..") || path.startsWith("/")) {
            return null;
        }
        if (!path.startsWith("assets/")) {
            return null;
        }
        return load("/web/" + path);
    }

    private static byte[] load(String resource) {
        try (InputStream in = DocsEditorResources.class.getResourceAsStream(resource)) {
            if (in == null) {
                return null;
            }
            // P1-4：有界读替代 readAllBytes——jar 内资源超 128MB 上限=打包配置错误，
            // 按既有「资源缺失」语义回落 null，不把类初始化炸穿
            return com.bb_docs.hermitix.server.api.http.BodyReads.readAllBytes(in);
        } catch (IOException | ApiException failure) {
            return null;
        }
    }
}
