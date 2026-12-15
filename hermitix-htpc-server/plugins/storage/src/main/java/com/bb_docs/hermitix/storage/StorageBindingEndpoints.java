/**
 * StorageBindingEndpoints — COM-03（IA §9.6「域绑定」分区）数据面：
 * GET /api/storage/profiles/bindings（admin-only）。
 *
 * <p>返回各域当前生效的存储配置（§9.2 归属规则：域级优先于全局；域无启用配置时 global 兜底）。
 * 「当前生效」语义与 {@link StorageProfiles#resolve(String)} 完全一致：启用的 domain:&lt;pluginId&gt; 配置优先
 * （同域多条启用时按 mapper 既有 ORDER BY scope,name 取首条）→ 启用的 global 兜底 → 都没有则行内字段为 null
 * （调用方回落各自 env 配置）。密钥绝不回显：行内只有 domain/profileId/profileName/scope/isDefault 五个字段。
 *
 * <p>域清单依据（COM-03，按代码实况）：
 * <ul>
 *   <li>media/music/vision/book/docs/learn-plugin —— plugin.properties 声明 Plugin-Dependencies 含
 *       storage-plugin，且各 Plugin.start() 经 ctx.service(StorageProfiles.class) 取 SPI（现状为空间级
 *       find(profileId) 选存储；域绑定分区为 §9.6 预留的反查数据面）；</li>
 *   <li>storage-plugin —— 本插件 FM 域（FmService.FM_DOMAIN="storage-plugin"），当前唯一 resolve(domain)
 *       调用方（fm-console 批 FM-01）。</li>
 * </ul>
 * lobby-plugin 不在清单：其 Plugin-Dependencies 无 storage-plugin，LobbyRomStorage 按 env 自建 S3 客户端
 * （不经本 SPI），渲染其「当前生效配置」会误导用户，故排除（后续若 lobby 接入 SPI，向 BOUND_DOMAINS 追加一项即可）。
 */
package com.bb_docs.hermitix.storage;

import com.bb_docs.hermitix.server.api.http.ApiException;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.http.Middleware;
import com.bb_docs.hermitix.server.api.http.Router;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;
import com.bb_docs.hermitix.server.api.security.Principal;
import com.bb_docs.hermitix.server.api.spi.AuthService;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

public final class StorageBindingEndpoints {

    /** 域清单（契约稳定，顺序即响应顺序；fe-batches 域绑定分区按此渲染，测试钉死防漂移）。 */
    static final List<String> BOUND_DOMAINS = List.of(
            "media-plugin", "music-plugin", "vision-plugin", "book-plugin",
            "docs-plugin", "learn-plugin", "storage-plugin");

    private final StorageProfiles profiles;

    private StorageBindingEndpoints(StorageProfiles profiles) {
        this.profiles = profiles;
    }

    /** 追加式注册入口：与 StorageEndpoints 的 profiles 管理 API 共存；guard 同款先例（惰性 AuthService，401/403）。 */
    public static void register(Router router, PluginContext ctx, StorageProfiles profiles) {
        StorageBindingEndpoints ep = new StorageBindingEndpoints(profiles);
        Middleware admin = (exchange, chain) -> {
            AuthService auth = ctx.service(AuthService.class);
            if (auth == null) {
                throw ApiException.internal("auth-plugin not ready");
            }
            auth.guard().handle(exchange, authenticated -> {
                Principal p = auth.current();
                if (p == null || !p.hasRole("admin")) {
                    throw ApiException.forbidden("admin role required");
                }
                chain.proceed(authenticated);
            });
        };
        router.get("/api/storage/profiles/bindings", admin, ep::bindings);
    }

    private void bindings(HttpExchange e) {
        List<Map<String, Object>> rows = computeBindings(profiles);
        Map<String, Object> body = new LinkedHashMap<>();
        body.put("bindings", rows);
        body.put("count", rows.size());
        e.response().json(200, body);
    }

    /** 每域当前生效配置；行形状即 fe-batches 渲染契约（见类注释与契约摘要）。 */
    static List<Map<String, Object>> computeBindings(StorageProfiles profiles) {
        List<Map<String, Object>> out = new ArrayList<>();
        for (String domain : BOUND_DOMAINS) {
            Map<String, Object> row = new LinkedHashMap<>();
            row.put("domain", domain);
            Optional<StorageProfile> effective = profiles.resolve(domain);
            if (effective.isPresent()) {
                StorageProfile p = effective.get();
                String scope = p.getScope() != null && p.getScope().startsWith("domain:") ? "domain" : "global";
                row.put("profileId", p.getId());
                row.put("profileName", p.getName());
                row.put("scope", scope);
                row.put("isDefault", "global".equals(scope));
            } else {
                row.put("profileId", null);
                row.put("profileName", null);
                row.put("scope", null);
                row.put("isDefault", false);
            }
            out.add(row);
        }
        return out;
    }
}