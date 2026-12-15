package com.bb_docs.hermitix.server.host.http;

import com.bb_docs.hermitix.server.api.http.RoutePath;
import com.bb_docs.hermitix.server.api.http.WsHandler;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.SimpleChannelInboundHandler;
import io.netty.handler.codec.http.websocketx.TextWebSocketFrame;
import io.netty.handler.codec.http.websocketx.WebSocketServerProtocolHandler;

import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;

/**
 * WS 单入口分派器（宿主）。整条 pipeline 只挂一个 WebSocketServerProtocolHandler
 * （全部 WS 路由的公共前缀 + checkStartsWith，前缀边界校验天然兼容 ?query 握手）；
 * 握手完成后由本器按请求 URI 路径在已登记 WS 路由中精确匹配，把连接分派给对应 WsHandler。
 *
 * <p>背景（轮 263/264 实证）：旧实现按路由逐个追加 WebSocketServerProtocolHandler，有两处缺陷——
 * ① 精确路径匹配不认 query：/ws/sync?token=x 与模板 equals 失败，落到 HTTP 路由得 405；
 * ② Netty 的 WebSocketServerProtocolHandler.handlerAdded 仅在
 *    pipeline.get(HandshakeHandler.class)==null 时安装握手器，多路由只有第一条的握手器生效，
 *    后续路由（/ws/room）永远无法握手 → 405。
 *
 * <p>现改为「单一升级 handler + 本表分派」：升级与路由解耦，多 WS 路由并存、?query 握手与
 * token 透传均可用。鉴权仍由插件负责：宿主把握手 query 的 token 放入 WsSession.authToken()
 * （L-11 契约不变），插件在 onOpen 自行校验。
 */
public final class WsDispatcher extends SimpleChannelInboundHandler<TextWebSocketFrame> {

    private final RouterImpl router;

    /** 握手完成后绑定：本连接的会话与命中的路由 handler。 */
    private WsSessionImpl session;
    private WsHandler handler;

    public WsDispatcher(RouterImpl router) {
        this.router = router;
    }

    @Override
    public void userEventTriggered(ChannelHandlerContext ctx, Object evt) throws Exception {
        if (evt instanceof WebSocketServerProtocolHandler.HandshakeComplete complete) {
            onHandshake(ctx, complete.requestUri());
        } else {
            super.userEventTriggered(ctx, evt);
        }
    }

    private void onHandshake(ChannelHandlerContext ctx, String requestUri) {
        String path = requestUri;
        int q = requestUri.indexOf('?');
        if (q >= 0) {
            path = requestUri.substring(0, q);
        }
        WsHandler matched = matchHandler(path);
        if (matched == null) {
            // 前缀命中但无精确路由（如 /ws/unknown）：不留半开连接，直接关闭。
            ctx.close();
            return;
        }
        session = new WsSessionImpl(UUID.randomUUID().toString());
        session.bind(ctx);
        // token 交给插件自行鉴权（L-11）；userId 由插件鉴权后回填（bindAuth 语义）
        session.bindAuth(extractToken(requestUri), null);
        handler = matched;
        handler.onOpen(session);
    }

    @Override
    protected void channelRead0(ChannelHandlerContext ctx, TextWebSocketFrame frame) {
        if (handler != null && session != null) {
            handler.onMessage(session, frame.text());
        }
    }

    @Override
    public void channelInactive(ChannelHandlerContext ctx) throws Exception {
        if (handler != null && session != null) {
            handler.onClose(session);
        }
        super.channelInactive(ctx);
    }

    /** 按请求路径在已登记 WS 路由中精确匹配（支持 {var} 模板）；未命中返回 null。 */
    private WsHandler matchHandler(String path) {
        List<RouterImpl.Route> wsRoutes = router.wsRoutes();
        for (RouterImpl.Route route : wsRoutes) {
            Optional<Map<String, String>> vars = RoutePath.match(route.template(), path);
            if (vars.isPresent()) {
                return route.wsHandler();
            }
        }
        return null;
    }

    /** 从握手 URI 的 query 中取 token 参数（?token=...），与 WsSession.authToken 契约一致。 */
    static String extractToken(String requestUri) {
        int q = requestUri.indexOf('?');
        if (q < 0) {
            return null;
        }
        String query = requestUri.substring(q + 1);
        for (String pair : query.split("&")) {
            int eq = pair.indexOf('=');
            if (eq > 0 && "token".equals(pair.substring(0, eq))) {
                String value = pair.substring(eq + 1);
                return value.isEmpty() ? null : value;
            }
        }
        return null;
    }
}
