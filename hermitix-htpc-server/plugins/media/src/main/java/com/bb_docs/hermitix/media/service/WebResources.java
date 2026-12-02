package com.bb_docs.hermitix.media.service;

import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

import com.bb_docs.hermitix.server.api.http.ApiException;

/**
 * 内置 Web 播放页：classpath 下的单文件 SPA（web/index.html）+ 离线 hls.js（web/hls.min.js）。
 *
 * <p>浏览器直接访问 {@code http://<server>:<port>/} 即可用：扫码/粘贴 token 登录、分类筛选、
 * 预签名直链播放（回落 Range 代理）、转码触发与进度、续播上报。
 * 资源在 jar 内随插件分发，宿主静态服务统一为 P2，本期用资源路由保契约（04 §2.1）。
 */
public final class WebResources {

    /** classpath 下可选的 hls.js（离线托管）。缺失为 null，页面自动回落 CDN */
    private static final byte[] HLS = loadResource("web/hls.min.js");

    private static final byte[] INDEX = withHlsHint(load());

    private WebResources() {
    }

    /** 首页 HTML（含 hls 离线地址注入） */
    public static byte[] index() {
        return INDEX;
    }

    /** 内置 hls.js；未放置时返回 null（路由层据此回落 404） */
    public static byte[] hls() {
        return HLS;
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
        String hint = "<script>window.__HERMITIX_HLS_URL__='/static/hls.min.js';</script>";
        String lineSeparator = System.lineSeparator();
        String merged = s.substring(0, at) + hint + lineSeparator + s.substring(at);
        return merged.getBytes(StandardCharsets.UTF_8);
    }

    /** 从 classpath 读取可选资源；缺失返回 null（不抛错） */
    private static byte[] loadResource(String path) {
        try (InputStream in = WebResources.class.getClassLoader().getResourceAsStream(path)) {
            return in == null ? null : com.bb_docs.hermitix.server.api.http.BodyReads.readAllBytes(in);
        } catch (IOException | ApiException e) {
            // P1-4：超 128MB 上限的打包资源=构建配置错误，按「资源缺失」语义回落 CDN/默认页
            return null;
        }
    }

    private static byte[] load() {
        try (InputStream in = WebResources.class.getClassLoader().getResourceAsStream("web/index.html")) {
            if (in == null) {
                return "<h1>Hermit Media</h1><p>web/index.html 缺失（打包配置错误）</p>"
                        .getBytes(StandardCharsets.UTF_8);
            }
            return com.bb_docs.hermitix.server.api.http.BodyReads.readAllBytes(in);
        } catch (IOException | ApiException e) {
            return ("<h1>Hermit Media</h1><p>播放页加载失败：" + e + "</p>")
                    .getBytes(StandardCharsets.UTF_8);
        }
    }
}
