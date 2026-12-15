package com.bb_docs.hermitix.console;

import com.bb_docs.hermitix.server.api.health.HealthCheck;
import com.bb_docs.hermitix.server.api.health.HealthResult;
import com.bb_docs.hermitix.server.api.health.State;
import com.bb_docs.hermitix.server.api.http.HttpExchange;
import com.bb_docs.hermitix.server.api.plugin.Plugin;
import com.bb_docs.hermitix.server.api.plugin.PluginContext;

import java.util.Map;

/**
 * CP-10 web-console-plugin（P2-05）：平台控制台（纯静态单文件 SPA）。
 *
 * <p>路由：GET /console → 等价出页面（HttpResponse SPI 无 headers()，302 Location 不可表达）；
 * GET /console/ 与 GET /console/{path}：命中 {@link ConsoleResources#ASSETS} 白名单的脚本资产
 * 按 text/javascript 直出，其余一律回 index.html（SPA 回退，FP-C104——前端 hash 路由无需服务端路径感知）。
 * GET /console/js/{file}：2026-12-16 批1 拆分子目录模块——RoutePath 的 {path} 为单段匹配（[^/]+），
 * js/ 前缀需独立路由承接（白名单校验仍走 {@link ConsoleResources#asset}，路径穿越/白名单外一律 SPA 回退）。
 * 会话保持走 localStorage + Bearer（FP-C101），页面内直连既有 /api/*。
 */
public final class ConsolePlugin implements Plugin {

    @Override
    public void start(PluginContext ctx) {
        byte[] index = ConsoleResources.index();
        ctx.registerHealth(new HealthCheck() {
            @Override
            public String name() {
                return "console";
            }

            @Override
            public HealthResult check() {
                Map<String, Object> metrics = Map.of("indexBytes", index == null ? -1 : index.length);
                if (index == null) {
                    return new HealthResult(State.DOWN, "web/index.html 资源缺失", metrics);
                }
                return new HealthResult(State.UP, "console assets ok", metrics);
            }
        });
        if (index == null) {
            System.getLogger("web-console").log(System.Logger.Level.ERROR, "web/index.html 缺失，控制台不可用");
            return;
        }

        ctx.router().get("/console", exchange -> serveIndex(exchange, index));
        ctx.router().get("/console/", exchange -> serveIndex(exchange, index));
        ctx.router().get("/console/{path}", exchange -> {
            byte[] asset = ConsoleResources.asset(exchange.request().pathVar("path"));
            if (asset != null) {
                exchange.response().raw(200, "text/javascript; charset=utf-8", asset);
                return;
            }
            serveIndex(exchange, index);
        });
        // 2026-12-16 批1：js/ 子目录拆分模块（RoutePath 单段 {path} 不跨 /，需独立路由）
        ctx.router().get("/console/js/{file}", exchange -> {
            byte[] asset = ConsoleResources.asset("js/" + exchange.request().pathVar("file"));
            if (asset != null) {
                exchange.response().raw(200, "text/javascript; charset=utf-8", asset);
                return;
            }
            serveIndex(exchange, index);
        });
    }

    /** SPA 回退：白名单外任意 /console/{path} 统一回 index.html（FP-C104）。 */
    private static void serveIndex(HttpExchange exchange, byte[] index) {
        exchange.response().raw(200, "text/html; charset=utf-8", index);
    }

    @Override
    public void stop() {
        // 静态路由随插件停机由宿主统一收口，无额外资源
    }
}
