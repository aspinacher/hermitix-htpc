package com.bb_docs.hermitix.docs;

import java.io.IOException;
import java.io.InputStream;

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
            return in.readAllBytes();
        } catch (IOException failure) {
            return null;
        }
    }
}
