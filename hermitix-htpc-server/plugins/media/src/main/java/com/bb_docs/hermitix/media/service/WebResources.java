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

    /** 第248轮·CSP 修复：播放器页内联脚本外置为 web/player.js（内联脚本被 script-src 'self' 全拦） */
    private static final byte[] PLAYER = loadResource("web/player.js");

    /** fe-batches·video-player：播放器增强特性外置（player.js 800 行铁律拆分；经 /static/player-features.js 路由服务） */
    private static final byte[] PLAYER_FEATURES = loadResource("web/player-features.js");

    /** 路径A（音轨派生）：派生控件外置（player-features.js 800 行铁律拆分；经 /static/player-audio-derive.js 路由服务） */
    private static final byte[] PLAYER_AUDIO_DERIVE = loadResource("web/player-audio-derive.js");

    /** 第304轮·QQ影音风格：自绘右键菜单+悬浮控制+自动隐藏外置（经 /static/player-menu.js 路由服务；加载序在 player-features.js 之后） */
    private static final byte[] PLAYER_MENU = loadResource("web/player-menu.js");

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

    /** 第248轮：播放器页逻辑（原为内联脚本，被 CSP script-src 'self' 拦截，整页不工作） */
    public static byte[] player() {
        return PLAYER;
    }

    /** fe-batches·video-player：播放器增强特性 JS（index.html 中加载序在 player.js 之后） */
    public static byte[] playerFeatures() {
        return PLAYER_FEATURES;
    }

    /** 路径A（音轨派生）：播放器音轨派生 JS（index.html 中加载序在 player-features.js 之后） */
    public static byte[] playerAudioDerive() {
        return PLAYER_AUDIO_DERIVE;
    }

    /** 第304轮·QQ影音风格：菜单/悬浮控制 JS（index.html 中加载序在 player-features.js 之后） */
    public static byte[] playerMenu() {
        return PLAYER_MENU;
    }

    /**
     * 存在 hls.js 时向页面注入离线地址（第248轮改为 meta 标签）。
     *
     * <p>旧实现注入的是 <script>window.__HERMITIX_HLS_URL__=...</script>，而本插件 CSP 为
     * script-src 'self'（无 unsafe-inline），该内联脚本被浏览器直接拦下——这也是播放器页
     * 三段内联脚本全部失效、health 恒显「未连接」的根因之一。meta 标签不受 CSP 限制，
     * 由 player.js 读取（见 web/player.js 顶部）。
     */
    private static byte[] withHlsHint(byte[] html) {
        if (HLS == null) {
            return html;
        }
        String s = new String(html, StandardCharsets.UTF_8);
        int at = s.indexOf("</head>");
        if (at < 0) {
            at = s.indexOf("<script");
        }
        if (at < 0) {
            return html;
        }
        String hint = "<meta name=\"x-hermitix-hls\" content=\"/static/hls.min.js\">";
        String merged = s.substring(0, at) + hint + s.substring(at);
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
                return "<h1>Hermitix HTPC</h1><p>web/index.html 缺失（打包配置错误）</p>"
                        .getBytes(StandardCharsets.UTF_8);
            }
            return com.bb_docs.hermitix.server.api.http.BodyReads.readAllBytes(in);
        } catch (IOException | ApiException e) {
            return ("<h1>Hermitix HTPC</h1><p>播放页加载失败：" + e + "</p>")
                    .getBytes(StandardCharsets.UTF_8);
        }
    }
}
