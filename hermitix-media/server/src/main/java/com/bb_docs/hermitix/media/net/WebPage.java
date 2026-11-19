package com.bb_docs.hermitix.media.net;

import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

/**
 * 内置 Web 播放页：classpath 下的单文件 SPA（web/index.html）。
 *
 * <p>浏览器直接访问 {@code http://<server>:<port>/} 即可用：扫码/粘贴 token 登录、
 * 分类筛选、预签名直链播放（回落 Range 代理）、转码触发与进度、续播上报。
 * 页面在类加载时读入并缓存，运行期零磁盘访问。
 */
public final class WebPage {

    /** classpath 下可选的 hls.js（离线托管）。缺失为 null，页面自动回落 CDN */
    private static final byte[] HLS = loadResource("web/hls.min.js");

    private static final byte[] INDEX = withHlsHint(load());

    public static Reply index() {
        return Reply.html(INDEX);
    }

    /** 内置 hls.js；未放置时 404（页面据此回落 CDN） */
    public static Reply hls() {
        return HLS == null ? Reply.notFound() : Reply.js(HLS);
    }

    /** 存在 hls.js 时向页面注入离线地址；不存在则原样返回（页面走 CDN） */
    private static byte[] withHlsHint(byte[] html) {
        if (HLS == null) {
            return html;
        }
        String s = new String(html, StandardCharsets.UTF_8);
        int at = s.indexOf("<script>");
        if (at < 0) {
            return html;
        }
        String hint = "<script>window.__HERMITIX_HLS_URL__=\"/static/hls.min.js\";</script>\n";
        return (s.substring(0, at) + hint + s.substring(at)).getBytes(StandardCharsets.UTF_8);
    }

    /** 从 classpath 读取可选资源；缺失返回 null（不抛错） */
    private static byte[] loadResource(String path) {
        try (InputStream in = WebPage.class.getClassLoader().getResourceAsStream(path)) {
            return in == null ? null : in.readAllBytes();
        } catch (IOException e) {
            return null;
        }
    }

    private static byte[] load() {
        try (InputStream in = WebPage.class.getClassLoader().getResourceAsStream("web/index.html")) {
            if (in == null) {
                return "<h1>Hermit Media</h1><p>web/index.html 缺失（打包配置错误）</p>"
                        .getBytes(StandardCharsets.UTF_8);
            }
            return in.readAllBytes();
        } catch (IOException e) {
            return ("<h1>Hermit Media</h1><p>播放页加载失败：" + e + "</p>")
                    .getBytes(StandardCharsets.UTF_8);
        }
    }

    private WebPage() {
    }
}