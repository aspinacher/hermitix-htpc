package com.bb_docs.hermitix.server.host.http;

import com.bb_docs.hermitix.server.api.http.WsHandler;
import com.bb_docs.hermitix.server.api.http.WsSession;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.SimpleChannelInboundHandler;
import io.netty.handler.codec.http.websocketx.TextWebSocketFrame;
import io.netty.handler.codec.http.websocketx.WebSocketServerProtocolHandler;

import java.util.UUID;

/**
 * WS 路由适配器：把 Netty WS 事件翻译成 api 的 WsHandler/WsSession。
 * 握手成功后 onOpen；文本帧 onMessage；断开 onClose。鉴权由插件在 onOpen 内经 ctx 完成（P1-05 接 auth guard）。
 */
public final class WsRouteAdapter extends SimpleChannelInboundHandler<TextWebSocketFrame> {

    private final WsHandler handler;
    private final WsSessionImpl session = new WsSessionImpl(UUID.randomUUID().toString());

    public WsRouteAdapter(WsHandler handler) {
        this.handler = handler;
    }

    @Override
    public void userEventTriggered(ChannelHandlerContext ctx, Object evt) {
        if (evt instanceof WebSocketServerProtocolHandler.HandshakeComplete complete) {
            session.bind(ctx);
            String token = complete.requestUri().contains("token=")
                    ? complete.requestUri().substring(complete.requestUri().indexOf("token=") + 6).split("&")[0]
                    : null;
            // token 交给插件自行鉴权（L-11）；userId 由插件鉴权后回填（bindAuth 语义）
            session.bindAuth(token, null);
            handler.onOpen(session);
        }
    }

    @Override
    protected void channelRead0(ChannelHandlerContext ctx, TextWebSocketFrame frame) {
        handler.onMessage(session, frame.text());
    }

    @Override
    public void channelInactive(ChannelHandlerContext ctx) {
        handler.onClose(session);
    }
}
