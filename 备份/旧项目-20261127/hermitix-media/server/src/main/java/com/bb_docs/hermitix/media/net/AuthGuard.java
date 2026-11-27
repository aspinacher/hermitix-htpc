package com.bb_docs.hermitix.media.net;

import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * 访问控制规则：哪些路径免鉴权、如何从请求中取出 access_token。
 *
 * <p>纯函数实现，便于单元测试；实际校验由 {@code TokenService} 完成。
 */
public final class AuthGuard {

    private AuthGuard() {
    }

    /**
     * 免鉴权路径：
     * <ul>
     *   <li>{@code GET /api/discover}、{@code GET /api/health} —— 探活与客户端发现</li>
     *   <li>{@code /api/auth/pair*} —— 扫码登录握手本身（手机端尚未持有 token）</li>
     * </ul>
     * 非 {@code /api} 路径放行，交给路由返回 404。
     */
    public static boolean isPublic(String[] segs) {
        if (segs == null || segs.length < 2 || !"api".equals(segs[0])) {
            return true;
        }
        String group = segs[1];
        return "discover".equals(group) || "health".equals(group) || "auth".equals(group);
    }

    /**
     * 取请求中的 token：优先 {@code Authorization: Bearer <token>}（或裸 token），
     * 兼容 {@code ?token=} 查询参数（播放器直接打开 /stream 时无法带请求头）。
     */
    public static String tokenOf(Map<String, List<String>> headers, Map<String, String> query) {
        String header = headers == null ? null : first(headers, "authorization");
        if (header != null && !header.isBlank()) {
            String v = header.trim();
            // "Bearer"/"bearer" 前缀可省略；只剩前缀（无 token）时视为未提供，继续看查询参数
            if (v.regionMatches(true, 0, "Bearer", 0, 6)) {
                v = v.substring(6).trim();
            }
            if (!v.isEmpty()) {
                return v;
            }
        }
        String q = query == null ? null : query.get("token");
        return q == null || q.isBlank() ? null : q.trim();
    }

    private static String first(Map<String, List<String>> headers, String name) {
        List<String> v = headers.get(name.toLowerCase(Locale.ROOT));
        return v == null || v.isEmpty() ? null : v.get(0);
    }
}
